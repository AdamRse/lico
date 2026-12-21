//! `Http`: the few blocking HTTP calls online metadata sources need, behind a trait (mocked in
//! tests). `CurlHttp` runs the system `curl` (no TLS stack in lico); options, including API keys,
//! go through curl's stdin config (`--config -`), never on the command line where other
//! processes could read them.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

/// A request header (`name`, `value`).
pub type Header<'a> = (&'a str, &'a str);

/// Answer of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Response {
    /// Whether the status is 2xx.
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Failure to get any answer (no network, timeout, curl missing...).
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct HttpError(pub String);

/// Blocking HTTP client.
pub trait Http: Send + Sync {
    /// GET `url`.
    fn get(&self, url: &str, headers: &[Header]) -> Result<Response, HttpError>;
    /// POST `body` (sent as is) to `url`.
    fn post(&self, url: &str, headers: &[Header], body: &str) -> Result<Response, HttpError>;
}

/// `Http` through the `curl` program.
#[derive(Debug, Clone)]
pub struct CurlHttp {
    /// Program to run (`curl`).
    pub program: String,
    /// Whole-request time limit.
    pub timeout: Duration,
}

impl Default for CurlHttp {
    fn default() -> Self {
        Self {
            program: "curl".into(),
            timeout: Duration::from_secs(20),
        }
    }
}

impl Http for CurlHttp {
    fn get(&self, url: &str, headers: &[Header]) -> Result<Response, HttpError> {
        self.run(&config(url, headers, None, self.timeout))
    }

    fn post(&self, url: &str, headers: &[Header], body: &str) -> Result<Response, HttpError> {
        self.run(&config(url, headers, Some(body), self.timeout))
    }
}

impl CurlHttp {
    fn run(&self, config: &str) -> Result<Response, HttpError> {
        let mut child = Command::new(&self.program)
            .args(["--config", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| HttpError(format!("cannot run {}: {e}", self.program)))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(config.as_bytes())
                .map_err(|e| HttpError(format!("cannot talk to curl: {e}")))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| HttpError(format!("curl failed: {e}")))?;
        let stderr = String::from_utf8_lossy(&out.stderr);
        // `--write-out %{stderr}%{http_code}`: the status is the last 3 characters of stderr.
        let status = stderr
            .trim_end()
            .get(stderr.trim_end().len().saturating_sub(3)..)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        if !out.status.success() || status == 0 {
            let msg = stderr.trim().trim_end_matches("000").trim();
            return Err(HttpError(format!("curl: {msg}")));
        }
        Ok(Response {
            status,
            body: out.stdout,
        })
    }
}

/// curl config file text for one request.
fn config(url: &str, headers: &[Header], body: Option<&str>, timeout: Duration) -> String {
    let mut lines = vec![
        "silent".to_owned(),
        "show-error".to_owned(),
        "location".to_owned(),
        format!("max-time = {}", timeout.as_secs().max(1)),
        "write-out = \"%{stderr}%{http_code}\"".to_owned(),
        format!("url = {}", quote(url)),
    ];
    for (name, value) in headers {
        lines.push(format!("header = {}", quote(&format!("{name}: {value}"))));
    }
    if let Some(body) = body {
        lines.push(format!("data-binary = {}", quote(body)));
    }
    lines.join("\n") + "\n"
}

/// A double-quoted curl config value (`\` and `"` escaped, newlines as `\n`).
fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `text` percent-encoded for a URL path segment or query value.
pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_quotes_values_and_keeps_secrets_off_the_command_line() {
        let text = config(
            "https://x/a?b=\"c\"",
            &[("Authorization", "Bearer k\\ey")],
            Some("search \"Hades\";\nlimit 1;"),
            Duration::from_secs(5),
        );
        assert!(text.contains("url = \"https://x/a?b=\\\"c\\\"\""));
        assert!(text.contains("header = \"Authorization: Bearer k\\\\ey\""));
        assert!(text.contains("data-binary = \"search \\\"Hades\\\";\\nlimit 1;\""));
        assert!(text.contains("max-time = 5"));
    }

    #[test]
    fn encodes_path_segments() {
        assert_eq!(
            encode("Hollow Knight: Silksong"),
            "Hollow%20Knight%3A%20Silksong"
        );
        assert_eq!(encode("é"), "%C3%A9");
    }

    #[test]
    fn missing_curl_is_an_error() {
        let http = CurlHttp {
            program: "/nonexistent/curl".into(),
            ..CurlHttp::default()
        };
        assert!(http.get("https://example.org", &[]).is_err());
    }
}
