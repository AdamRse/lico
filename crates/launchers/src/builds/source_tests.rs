//! Tests of `GitHub`: reading the API's answers, and downloading with the real `curl` from a
//! tiny local server.

use std::io::{BufRead, BufReader};
use std::net::TcpListener;

use serde_json::json;

use super::*;

fn asset(name: &str) -> Value {
    json!({"name": name, "size": 10, "browser_download_url": format!("https://x/{name}")})
}

#[test]
fn reads_releases_of_both_naming_styles() {
    let new = json!({
        "tag_name": "GE-Proton11-18", "published_at": "2026-12-12T10:00:00Z",
        "draft": false, "prerelease": false,
        "body": "BUG: missing patches in this version. Do not use.",
        "assets": [
            asset("GE-Proton11-18-aarch64.tar.gz"), asset("GE-Proton11-18-aarch64.sha512sum"),
            asset("GE-Proton11-18-x86_64.tar.gz"), asset("GE-Proton11-18-x86_64.sha512sum"),
        ],
    });
    let release = read_release(&new).unwrap();
    assert!(release.stable && release.withdrawn);
    assert_eq!(
        release.asset.unwrap().url,
        "https://x/GE-Proton11-18-x86_64.tar.gz"
    );

    let old = json!({
        "tag_name": "GE-Proton10-34", "published_at": "2026-03-23T10:00:00Z", "prerelease": true,
        "body": null,
        "assets": [asset("GE-Proton10-34.tar.gz"), asset("GE-Proton10-34.sha512sum")],
    });
    let release = read_release(&old).unwrap();
    assert!(!release.stable && !release.withdrawn);
    assert_eq!(
        release.asset.unwrap().checksum_url,
        "https://x/GE-Proton10-34.sha512sum"
    );

    let mut odd = old.clone();
    odd["assets"] = json!([asset("GE-Proton10-34.tar.gz")]);
    assert_eq!(read_release(&odd).unwrap().asset, None, "no checksum");
    odd["tag_name"] = json!("../../etc");
    assert_eq!(read_release(&odd), None);
}

/// Serves `body` to each request, honouring `Range: bytes=N-`; returns the address.
fn serve(body: &'static [u8], requests: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/file", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().take(requests) {
            let mut stream = stream.unwrap();
            let mut from = None;
            for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                let line = line.unwrap().to_lowercase();
                if let Some(range) = line.strip_prefix("range: bytes=") {
                    from = range.trim_end_matches('-').parse::<usize>().ok();
                }
                if line.is_empty() {
                    break;
                }
            }
            let part = &body[from.unwrap_or(0)..];
            let status = match from {
                Some(n) => format!(
                    "206 Partial Content\r\nContent-Range: bytes {n}-{}/{}",
                    body.len() - 1,
                    body.len()
                ),
                None => "200 OK".into(),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                part.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(part);
        }
    });
    url
}

#[test]
fn downloads_and_goes_on_after_a_stop() {
    let source = GitHub { url: String::new() };
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("build.tar.gz");
    let url = serve(b"0123456789", 2);
    let asset = Asset {
        url: url.clone(),
        checksum_url: String::new(),
        size: 10,
    };
    let stopped = Stop::default();
    stopped.set_game(true);
    assert_eq!(
        source.download(&asset, &file, &stopped, &mut |_| {}),
        Err(Failure::Stopped)
    );
    // Only the missing end is asked for.
    std::fs::write(&file, "0123").unwrap();
    let mut seen = 0;
    source
        .download(&asset, &file, &Stop::default(), &mut |n| seen = n)
        .unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"0123456789");
    assert_eq!(seen, 10);
    // Complete: the server (gone) is not asked again.
    source
        .download(&asset, &file, &Stop::default(), &mut |_| {})
        .unwrap();

    let gone = Asset {
        url: "http://127.0.0.1:1/x".into(),
        size: 20,
        ..asset
    };
    let failed = source.download(&gone, &file, &Stop::default(), &mut |_| {});
    assert!(matches!(failed, Err(Failure::Failed(why)) if why.contains("10 of 20")));
    assert!(source.text("http://127.0.0.1:1/x").is_err());
}
