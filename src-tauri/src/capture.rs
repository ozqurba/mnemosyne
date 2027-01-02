//! Web capture: open a page in its own window, then keep what it shows as evidence.
//!
//! The page loads in a separate, private window (no cookies kept, no access to the
//! app's commands). The user can scroll, close a cookie banner or log in, then press
//! Capture: the whole page as PNG, the HTML as the browser built it, the final URL,
//! title and UTC time, each with SHA-256, go into the case.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

pub const LABEL: &str = "capture";

#[derive(Serialize, Clone)]
pub struct CaptureState {
    /// "loading", "loaded" or "closed".
    pub state: String,
    pub url: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Page {
    pub url: String,
    pub title: String,
    pub png: Vec<u8>,
    pub html: String,
    /// The visible part only: the whole page was too large for one picture.
    pub partial: bool,
}

/// What a typed value means as a web address.
pub fn url_for(kind: &str, value: &str) -> Result<String, String> {
    let v = value.trim();
    let u = match kind {
        "URL" => {
            let low = v.to_lowercase();
            // "file:", "javascript:", "ftp://"… are refused; "example.org:8080/x" is a host with a port.
            let scheme = low.split_once(':').map(|(s, _)| s).filter(|s| !s.is_empty() && !s.contains('.') && !s.contains('/'));
            match scheme {
                Some("http" | "https") => v.to_string(),
                Some(s) if !low[s.len() + 1..].chars().next().is_some_and(|c| c.is_ascii_digit()) => {
                    return Err(format!("Only http and https pages can be captured, not {s}:"))
                }
                _ => format!("https://{v}"),
            }
        }
        "Domain" | "Host" => format!("https://{}/", v.trim_end_matches('.')),
        _ => return Err(format!("A {kind} node has no web page")),
    };
    let parsed = tauri::Url::parse(&u).map_err(|e| format!("Not a web address: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().unwrap_or("").is_empty() {
        return Err("Only http and https pages can be captured".into());
    }
    Ok(parsed.to_string())
}

pub fn open(app: &AppHandle, url: &str) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.destroy();
    }
    let parsed = tauri::Url::parse(url).map_err(|e| e.to_string())?;
    let a = app.clone();
    let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(parsed))
        .title(format!("Capture: {url}"))
        .inner_size(1280.0, 900.0)
        .incognito(true)
        .on_page_load(move |_, p| {
            let state = match p.event() {
                tauri::webview::PageLoadEvent::Started => "loading",
                tauri::webview::PageLoadEvent::Finished => "loaded",
            };
            let _ = a.emit("capture-state", CaptureState { state: state.into(), url: p.url().to_string() });
        })
        .build()
        .map_err(|e| format!("Could not open the page: {e}"))?;
    let a = app.clone();
    w.on_window_event(move |e| {
        if let tauri::WindowEvent::Destroyed = e {
            let _ = a.emit("capture-state", CaptureState { state: "closed".into(), url: String::new() });
        }
    });
    Ok(())
}

pub fn close(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.destroy();
    }
}

/// Picture, HTML, URL and title of what the capture window shows now.
pub async fn grab(app: &AppHandle) -> Result<Page, String> {
    let w = app.get_webview_window(LABEL).ok_or("The capture window is closed")?;
    let (tx, rx) = std::sync::mpsc::channel::<Result<Page, String>>();
    w.with_webview(move |pv| {
        #[cfg(target_os = "linux")]
        {
            use javascriptcore::ValueExt;
            use webkit2gtk::{gio, SnapshotOptions, SnapshotRegion, WebViewExt};
            let v = pv.inner();
            let mut page = Page {
                url: v.uri().map(|u| u.to_string()).unwrap_or_default(),
                title: v.title().map(|t| t.to_string()).unwrap_or_default(),
                ..Default::default()
            };
            let view = v.clone();
            v.evaluate_javascript(
                "document.documentElement.outerHTML",
                None,
                None,
                None::<&gio::Cancellable>,
                move |r| {
                    page.html = r.map(|val| val.to_str().to_string()).unwrap_or_default();
                    let to_png = |s: Result<cairo::Surface, webkit2gtk::Error>| -> Result<Vec<u8>, String> {
                        let img = cairo::ImageSurface::try_from(s.map_err(|e| e.to_string())?).map_err(|_| "Not an image".to_string())?;
                        let mut buf = Vec::new();
                        img.write_to_png(&mut buf).map_err(|e| e.to_string())?;
                        Ok(buf)
                    };
                    let again = view.clone();
                    view.snapshot(SnapshotRegion::FullDocument, SnapshotOptions::NONE, None::<&gio::Cancellable>, move |s| {
                        match to_png(s) {
                            Ok(png) => {
                                page.png = png;
                                let _ = tx.send(Ok(page));
                            }
                            // Very long pages are larger than one picture can be: keep what is on screen.
                            Err(_) => again.snapshot(SnapshotRegion::Visible, SnapshotOptions::NONE, None::<&gio::Cancellable>, move |s| {
                                let _ = tx.send(to_png(s).map(|png| Page { png, partial: true, ..page }));
                            }),
                        }
                    });
                },
            );
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = pv;
            let _ = tx.send(Err("Page capture works on Linux only for now".into()));
        }
    })
    .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(60)).map_err(|_| "The page did not answer within 60 seconds".to_string())?)
        .await
        .map_err(|e| e.to_string())?
}

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// The newest archive.org copy of `url`, if any (one request to archive.org).
pub fn archive_lookup(url: &str) -> Option<String> {
    let api = format!("https://archive.org/wayback/available?url={}", encode(url));
    let out = crate::platform::quiet("curl").args(["-s", "--max-time", "30", &api]).output().ok()?;
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    j.pointer("/archived_snapshots/closest/url").and_then(|v| v.as_str()).map(String::from)
}

/// Ask archive.org to save `url` now. Public: anyone can then see the copy, and when it was made.
pub fn archive_save(url: &str) -> Option<String> {
    let out = crate::platform::quiet("curl")
        .args(["-s", "-o", if cfg!(windows) { "NUL" } else { "/dev/null" }, "-D", "-", "--max-time", "120", &format!("https://web.archive.org/save/{url}")])
        .output()
        .ok()?;
    let head = String::from_utf8_lossy(&out.stdout);
    head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        let k = k.trim().to_lowercase();
        let v = v.trim();
        if (k == "content-location" || k == "location") && v.contains("/web/") {
            Some(if v.starts_with('/') { format!("https://web.archive.org{v}") } else { v.to_string() })
        } else {
            None
        }
    })
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The capture's own folder: page.html and capture.json next to each other.
pub fn write_folder(dir: &Path, page: &Page, png_rel: &str, archive: &str, utc: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("page.html"), &page.html).map_err(|e| e.to_string())?;
    let meta = serde_json::json!({
        "url": page.url,
        "title": page.title,
        "captured_utc": utc,
        "screenshot": png_rel,
        "screenshot_sha256": sha256(&page.png),
        "screenshot_partial": page.partial,
        "html": "page.html",
        "html_sha256": sha256(page.html.as_bytes()),
        "archive_url": archive,
        "captured_by": format!("Mnemosyne {} (WebKitGTK, private window)", env!("CARGO_PKG_VERSION")),
    });
    std::fs::write(dir.join("capture.json"), serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_from_nodes() {
        assert_eq!(url_for("Domain", "example.org").unwrap(), "https://example.org/");
        assert_eq!(url_for("URL", "example.org/a?b=1").unwrap(), "https://example.org/a?b=1");
        assert_eq!(url_for("URL", "HTTP://example.org/x").unwrap(), "http://example.org/x");
        assert!(url_for("URL", "file:///etc/passwd").is_err());
        assert!(url_for("URL", "javascript:alert(1)").is_err());
        assert!(url_for("URL", "ftp://example.org/").is_err());
        assert!(url_for("IP", "192.0.2.1").is_err());
        assert_eq!(url_for("URL", "example.org:8080/x").unwrap(), "https://example.org:8080/x");
        assert_eq!(url_for("URL", "localhost:8080").unwrap(), "https://localhost:8080/");
        assert_eq!(encode("https://a.b/c?d=e"), "https%3A%2F%2Fa.b%2Fc%3Fd%3De");
    }

    #[test]
    fn folder_has_hashes() {
        let dir = std::env::temp_dir().join(format!("mnemo-cap-{}", std::process::id()));
        let page = Page { url: "https://example.org/".into(), title: "Example".into(), png: vec![1, 2, 3], html: "<html></html>".into(), partial: false };
        write_folder(&dir, &page, "shots/x.png", "", "2026-12-28T10:00:00Z").unwrap();
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("capture.json")).unwrap()).unwrap();
        assert_eq!(j["html_sha256"], sha256(b"<html></html>"));
        assert_eq!(j["screenshot_sha256"], sha256(&[1, 2, 3]));
        assert_eq!(std::fs::read_to_string(dir.join("page.html")).unwrap(), "<html></html>");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
