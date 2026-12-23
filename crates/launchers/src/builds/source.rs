//! Where GE-Proton builds come from: `BuildSource` (mocked in tests) and `GitHub`, the project's
//! releases read and downloaded with the system `curl` (no TLS stack in lico). Must not decide
//! which release to take: core's `model::proton` does.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use lico_core::model::date::parse_utc;
use lico_core::model::proton::{Asset, BuildVersion, Release, withdrawn};
use serde_json::Value;

use super::stop::{Failure, Stop};

/// Lists and downloads builds.
pub trait BuildSource: Send + Sync {
    /// Latest releases, any order.
    fn releases(&self) -> Result<Vec<Release>, Failure>;
    /// One release.
    fn release(&self, name: &str) -> Result<Release, Failure>;
    /// Content of a small text file.
    fn text(&self, url: &str) -> Result<String, Failure>;
    /// Downloads `asset` into `file`, going on from what it already holds. `progress` gets the
    /// bytes present so far.
    fn download(
        &self,
        asset: &Asset,
        file: &Path,
        stop: &Stop,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), Failure>;
}

/// GitHub's releases API.
pub struct GitHub {
    /// `https://api.github.com/repos/<owner>/<project>/releases`.
    pub url: String,
}

/// Kills a download nobody reads any more.
struct Reaped(Child);

impl Drop for Reaped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl GitHub {
    fn curl(url: &str) -> Command {
        let mut curl = Command::new("curl");
        // curl's own User-Agent: nothing about lico or its user is sent.
        curl.args(["--fail", "--silent", "--show-error", "--location"])
            .args(["--proto", "=http,https", "--connect-timeout", "20"])
            // Hung connection: less than 1 kB/s for a minute.
            .args(["--speed-limit", "1000", "--speed-time", "60"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        curl.arg("--url").arg(url);
        curl
    }
}

impl BuildSource for GitHub {
    fn releases(&self) -> Result<Vec<Release>, Failure> {
        let text = self.text(&format!("{}?per_page=30", self.url))?;
        let json: Value =
            serde_json::from_str(&text).map_err(|e| Failure::new("release list", e))?;
        let list = json
            .as_array()
            .ok_or_else(|| Failure::Failed("release list: not a list".into()))?;
        Ok(list.iter().filter_map(read_release).collect())
    }

    fn release(&self, name: &str) -> Result<Release, Failure> {
        let text = self.text(&format!("{}/tags/{name}", self.url))?;
        let json = serde_json::from_str(&text).map_err(|e| Failure::new(name, e))?;
        read_release(&json).ok_or_else(|| Failure::Failed(format!("{name}: unreadable release")))
    }

    fn text(&self, url: &str) -> Result<String, Failure> {
        let out = Self::curl(url)
            .args(["--max-time", "60"])
            .output()
            .map_err(|e| Failure::new("cannot run curl", e))?;
        if !out.status.success() {
            return Err(Failure::Failed(
                String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            ));
        }
        String::from_utf8(out.stdout).map_err(|e| Failure::new(url, e))
    }

    fn download(
        &self,
        asset: &Asset,
        file: &Path,
        stop: &Stop,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), Failure> {
        let io = |e| Failure::new("cannot write the download", e);
        let mut done = std::fs::metadata(file).map_or(0, |m| m.len());
        let mut out = OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)
            .map_err(io)?;
        if done > asset.size {
            out.set_len(0).map_err(io)?;
            done = 0;
        }
        if done == asset.size {
            return Ok(());
        }
        let mut child = Self::curl(&asset.url)
            // Read through a pipe: curl ends with lico, whatever happens to it.
            .args(["--continue-at", &done.to_string()])
            .spawn()
            .map(Reaped)
            .map_err(|e| Failure::new("cannot run curl", e))?;
        let mut data = child
            .0
            .stdout
            .take()
            .ok_or_else(|| Failure::Failed("curl has no output".into()))?;
        let mut block = vec![0; 256 * 1024];
        loop {
            if stop.asked() {
                return Err(Failure::Stopped);
            }
            let read = data
                .read(&mut block)
                .map_err(|e| Failure::new("download", e))?;
            if read == 0 {
                break;
            }
            out.write_all(&block[..read]).map_err(io)?;
            done += read as u64;
            if done > asset.size {
                return Err(Failure::Failed("download bigger than announced".into()));
            }
            progress(done);
        }
        let status = child.0.wait().map_err(|e| Failure::new("curl", e))?;
        if done == asset.size && status.success() {
            return Ok(());
        }
        let mut why = String::new();
        if let Some(mut stderr) = child.0.stderr.take() {
            let _ = stderr.read_to_string(&mut why);
        }
        Err(Failure::Failed(format!(
            "download ended at {done} of {} bytes: {}",
            asset.size,
            why.trim()
        )))
    }
}

/// A release of the API; `None` when its name is not one of a GE-Proton build.
fn read_release(json: &Value) -> Option<Release> {
    let name = json.get("tag_name")?.as_str()?;
    BuildVersion::parse(name)?;
    let flag = |key: &str| json.get(key).and_then(Value::as_bool).unwrap_or(false);
    let notes = json.get("body").and_then(Value::as_str).unwrap_or_default();
    Some(Release {
        name: name.to_owned(),
        published: parse_utc(json.get("published_at")?.as_str()?)?,
        stable: !flag("draft") && !flag("prerelease"),
        withdrawn: withdrawn(notes),
        asset: read_asset(name, json.get("assets")?.as_array()?),
    })
}

/// The archive for 64-bit PCs and its checksum: `<name>-x86_64.…`, without suffix before 11-4.
fn read_asset(name: &str, assets: &[Value]) -> Option<Asset> {
    let find = |file: String| {
        assets
            .iter()
            .find(|a| a.get("name").and_then(Value::as_str) == Some(&file))
    };
    let url = |asset: &Value| Some(asset.get("browser_download_url")?.as_str()?.to_owned());
    ["-x86_64", ""].iter().find_map(|arch| {
        let archive = find(format!("{name}{arch}.tar.gz"))?;
        Some(Asset {
            url: url(archive)?,
            checksum_url: url(find(format!("{name}{arch}.sha512sum"))?)?,
            size: archive.get("size")?.as_u64()?,
        })
    })
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
