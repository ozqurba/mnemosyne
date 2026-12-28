//! The browser extension's way in: a native messaging host. The browser starts this program
//! (`mnemosyne` with the extension's id as argument) and talks to it over stdin/stdout, so no
//! network port is ever opened, and only the extensions named in the host manifest may connect.
//!
//! It reads a case's database read-only (to show what a node is linked to) and writes what the
//! extension found into the case's `imports/` folder, like `mnemo push`: the app shows it in the
//! review window, and the page's screenshot becomes evidence pinned to the node.

use crate::db::list_cases;
use base64::Engine;
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const HOST_NAME: &str = "io.github.ozqurba.mnemosyne";
pub const FIREFOX_ID: &str = "mnemosyne@ozqurba.github.io";
pub const CHROMIUM_ID: &str = "opnnacfikehmgiodilhohkjlefhgkfjb";

/// Started by a browser? Chromium passes `chrome-extension://<id>/`, Firefox the path of the
/// host manifest and the extension id.
pub fn is_host_call(args: &[String]) -> bool {
    args.get(1).is_some_and(|a| a.starts_with("chrome-extension://") || a == "--native-host" || (a.ends_with(".json") && args.get(2).is_some_and(|b| b.contains('@'))))
}

fn read_msg(r: &mut impl Read) -> Option<Value> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).ok()?;
    let n = u32::from_ne_bytes(len) as usize;
    if n > 64 * 1024 * 1024 {
        return None;
    }
    let mut buf = vec![0; n];
    r.read_exact(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

fn write_msg(w: &mut impl Write, v: &Value) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(v)?;
    w.write_all(&(bytes.len() as u32).to_ne_bytes())?;
    w.write_all(&bytes)?;
    w.flush()
}

/// Answer messages until the browser closes the pipe.
pub fn serve(root: &Path) -> i32 {
    let (mut i, mut o) = (std::io::stdin().lock(), std::io::stdout().lock());
    while let Some(msg) = read_msg(&mut i) {
        let reply = handle(root, &msg).unwrap_or_else(|e| json!({ "ok": false, "error": e }));
        if write_msg(&mut o, &reply).is_err() {
            break;
        }
    }
    0
}

fn case_dir(root: &Path, slug: &str) -> Result<PathBuf, String> {
    // A plain case, or a locked one open in the app now; the slug is checked, never a path.
    crate::lock::case_dir(root, slug).ok_or_else(|| {
        if crate::lock::locked_file(root, slug).exists() { format!("\"{slug}\" is locked: open it in Mnemosyne first") } else { format!("No case \"{slug}\"") }
    })
}

fn read_db(dir: &Path) -> Result<Connection, String> {
    Connection::open_with_flags(dir.join("mnemosyne.db"), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(|e| e.to_string())
}

fn s<'a>(m: &'a Value, k: &str) -> &'a str {
    m.get(k).and_then(Value::as_str).unwrap_or("")
}

pub fn handle(root: &Path, m: &Value) -> Result<Value, String> {
    match s(m, "cmd") {
        "hello" => Ok(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })),
        "cases" => {
            let current = std::fs::read_to_string(root.join(".current-case")).unwrap_or_default();
            let mut cases: Vec<Value> = list_cases(root)?.into_iter().map(|c| json!({ "slug": c.slug, "title": c.title })).collect();
            // Locked cases only while they are open in the app.
            for slug in crate::lock::list_locked(root) {
                if let Some(d) = crate::lock::case_dir(root, &slug) {
                    let title = crate::db::Case::open(&d).and_then(|c| c.info()).map(|i| i.title).unwrap_or_else(|_| slug.clone());
                    cases.push(json!({ "slug": slug, "title": format!("{title} (locked)") }));
                }
            }
            Ok(json!({ "ok": true, "cases": cases, "current": current.trim() }))
        }
        "nodes" => {
            let db = read_db(&case_dir(root, s(m, "case"))?)?;
            let q = format!("%{}%", s(m, "q").replace(['%', '_'], ""));
            let mut st = db
                .prepare("SELECT e.id, e.type, e.value, e.label, (SELECT COUNT(*) FROM link l WHERE l.src = e.id OR l.dst = e.id) AS n FROM entity e WHERE e.value LIKE ?1 OR e.label LIKE ?1 ORDER BY n DESC, e.id DESC LIMIT 30")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([&q], |r| Ok(json!({ "id": r.get::<_, i64>(0)?, "type": r.get::<_, String>(1)?, "value": r.get::<_, String>(2)?, "label": r.get::<_, String>(3)?, "links": r.get::<_, i64>(4)? })))
                .map_err(|e| e.to_string())?
                .filter_map(Result::ok)
                .collect::<Vec<_>>();
            Ok(json!({ "ok": true, "nodes": rows }))
        }
        "context" => {
            let db = read_db(&case_dir(root, s(m, "case"))?)?;
            let id = m.get("id").and_then(Value::as_i64).ok_or("id missing")?;
            let node = db
                .query_row("SELECT id, type, value, label, attrs FROM entity WHERE id = ?1", [id], |r| {
                    Ok(json!({ "id": r.get::<_, i64>(0)?, "type": r.get::<_, String>(1)?, "value": r.get::<_, String>(2)?, "label": r.get::<_, String>(3)?,
                        "attrs": serde_json::from_str::<Value>(&r.get::<_, String>(4)?).unwrap_or(json!({})) }))
                })
                .map_err(|_| "That node is gone: pick it again".to_string())?;
            let mut st = db
                .prepare(
                    "SELECT e.type, e.value, e.label, COALESCE(NULLIF(l.label, ''), l.type) FROM link l JOIN entity e ON e.id = CASE WHEN l.src = ?1 THEN l.dst ELSE l.src END WHERE l.src = ?1 OR l.dst = ?1 LIMIT 200",
                )
                .map_err(|e| e.to_string())?;
            let near = st
                .query_map([id], |r| Ok(json!({ "type": r.get::<_, String>(0)?, "value": r.get::<_, String>(1)?, "label": r.get::<_, String>(2)?, "rel": r.get::<_, String>(3)? })))
                .map_err(|e| e.to_string())?
                .filter_map(Result::ok)
                .collect::<Vec<_>>();
            Ok(json!({ "ok": true, "node": node, "near": near }))
        }
        "visits" => {
            // The visit list, read-only: the app ticks a page off when it is sent.
            let db = read_db(&case_dir(root, s(m, "case"))?)?;
            let here = crate::visits::url_key(s(m, "url"));
            let mut st = db
                .prepare("SELECT v.id, v.url, v.key, v.reason, v.state, e.id, e.type, e.value FROM visit v LEFT JOIN entity e ON e.id = v.entity_id WHERE v.state = 'todo' OR v.key = ?1 ORDER BY v.id")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([here.clone().unwrap_or_default()], |r| {
                    Ok((
                        r.get::<_, String>(2)?,
                        json!({ "id": r.get::<_, i64>(0)?, "url": r.get::<_, String>(1)?, "reason": r.get::<_, String>(3)?, "state": r.get::<_, String>(4)?,
                            "node": r.get::<_, Option<i64>>(5)?, "node_type": r.get::<_, Option<String>>(6)?, "node_value": r.get::<_, Option<String>>(7)? }),
                    ))
                })
                .map_err(|e| e.to_string())?
                .filter_map(Result::ok)
                .collect::<Vec<_>>();
            let here_v = rows.iter().find(|(k, _)| Some(k) == here.as_ref()).map(|(_, v)| v.clone());
            let todo: Vec<Value> = rows.into_iter().filter(|(_, v)| v["state"] == "todo").map(|(_, v)| v).collect();
            Ok(json!({ "ok": true, "todo": todo, "here": here_v }))
        }
        "send" => send(root, m),
        other => Err(format!("Unknown request \"{other}\"")),
    }
}

/// Write the findings (Mnemosyne JSON) and the screenshot into imports/.
fn send(root: &Path, m: &Value) -> Result<Value, String> {
    let dir = case_dir(root, s(m, "case"))?;
    let imports = dir.join("imports");
    let page = m.get("page").cloned().unwrap_or(json!({}));
    let url = s(&page, "url").to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Only web pages can be sent".into());
    }
    let nodes = m.get("nodes").and_then(Value::as_array).cloned().unwrap_or_default();
    let links = m.get("links").and_then(Value::as_array).cloned().unwrap_or_default();
    if nodes.len() > 2000 || links.len() > 4000 {
        return Err("Too much at once".into());
    }
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let host: String = url.split('/').nth(2).unwrap_or("page").chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).take(60).collect();
    let name = format!("{stamp}-browser-{host}");
    let mut doc = json!({
        "tool": "browser",
        "detail": format!("browser extension: {url}"),
        "nodes": nodes,
        "links": links,
    });
    if let Some(b64) = m.get("screenshot").and_then(Value::as_str).filter(|x| !x.is_empty()) {
        let data = b64.split_once("base64,").map(|(_, d)| d).unwrap_or(b64);
        let png = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| format!("Bad screenshot: {e}"))?;
        if !png.starts_with(b"\x89PNG") || png.len() > 40 * 1024 * 1024 {
            return Err("The screenshot is not a PNG".into());
        }
        let ev = imports.join(".evidence");
        std::fs::create_dir_all(&ev).map_err(|e| e.to_string())?;
        std::fs::write(ev.join(format!("{name}.png")), &png).map_err(|e| e.to_string())?;
        doc["evidence"] = json!({
            "file": format!("{name}.png"),
            "url": url,
            "title": s(&page, "title"),
            "captured_utc": chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            "pin": m.get("node").and_then(Value::as_i64),
        });
    }
    std::fs::create_dir_all(&imports).map_err(|e| e.to_string())?;
    // Written as .part, then renamed: the app never reads half a file.
    let part = imports.join(format!("{name}.json.part"));
    std::fs::write(&part, serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&part, imports.join(format!("{name}.json"))).map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true, "file": format!("{name}.json") }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_talks_and_writes_imports() {
        let root = tempfile::tempdir().unwrap();
        let c = crate::db::Case::create(root.path(), "Web case").unwrap();
        let slug = c.slug.clone();
        let mut b = crate::import::Batch::new("t", "");
        let u = b.ent("Username", "ozqurex");
        let a = b.ent("Account", "https://github.com/ozqurex");
        b.link(&u, &a, "Relationship", "has account");
        c.import_batch(&b).unwrap();
        drop(c);

        assert!(is_host_call(&["m".into(), "chrome-extension://abc/".into()]));
        assert!(is_host_call(&["m".into(), "/x/io.github.ozqurba.mnemosyne.json".into(), FIREFOX_ID.into()]));
        assert!(!is_host_call(&["m".into(), "--case".into(), "x".into()]));

        let r = handle(root.path(), &json!({"cmd": "cases"})).unwrap();
        assert_eq!(r["cases"][0]["slug"], slug.as_str());
        let r = handle(root.path(), &json!({"cmd": "nodes", "case": slug, "q": "ozq"})).unwrap();
        let id = r["nodes"].as_array().unwrap().iter().find(|n| n["type"] == "Username").unwrap()["id"].as_i64().unwrap();
        let r = handle(root.path(), &json!({"cmd": "context", "case": slug, "id": id})).unwrap();
        assert_eq!(r["near"][0]["value"], "https://github.com/ozqurex");
        assert_eq!(r["near"][0]["rel"], "has account");
        assert!(handle(root.path(), &json!({"cmd": "nodes", "case": "../etc", "q": ""})).is_err());

        let png = base64::engine::general_purpose::STANDARD.encode(include_bytes!("../icons/32x32.png"));
        let r = handle(
            root.path(),
            &json!({"cmd": "send", "case": slug, "node": id, "page": {"url": "https://example.org/u/ozqurex", "title": "Profile"},
                "nodes": [{"type": "Email", "value": "oz@example.org"}], "links": [{"from": "Username|ozqurex", "to": "Email|oz@example.org", "label": "found on page"}],
                "screenshot": format!("data:image/png;base64,{png}")}),
        )
        .unwrap();
        let file = root.path().join(&slug).join("imports").join(r["file"].as_str().unwrap());
        let text = std::fs::read_to_string(&file).unwrap();
        let batch = crate::inbox::parse(&file.file_name().unwrap().to_string_lossy(), &text).unwrap();
        assert!(batch.entities.iter().any(|e| e.key == "Email|oz@example.org"));
        let ev = crate::inbox::evidence_of(&text).unwrap();
        assert_eq!(ev.pin, Some(id));
        assert!(root.path().join(&slug).join("imports/.evidence").join(&ev.file).exists());
        assert!(handle(root.path(), &json!({"cmd": "send", "case": slug, "page": {"url": "file:///etc/passwd"}})).is_err());
        assert!(handle(root.path(), &json!({"cmd": "send", "case": slug, "page": {"url": "https://a.org"}, "screenshot": "aGVsbG8="})).is_err());

        // The visit list: the page open now is found however its address is written.
        {
            let c = crate::db::Case::open(&root.path().join(&slug)).unwrap();
            c.visit_add("https://github.com/ozqurex", Some(id), "never opened").unwrap();
            c.visit_add("https://gitlab.com/ozqurex", None, "").unwrap();
        }
        let r = handle(root.path(), &json!({"cmd": "visits", "case": slug, "url": "http://www.github.com/ozqurex/#x"})).unwrap();
        assert_eq!(r["todo"].as_array().unwrap().len(), 2);
        assert_eq!(r["here"]["node"], id);
        assert_eq!(r["here"]["node_value"], "ozqurex");
        let r = handle(root.path(), &json!({"cmd": "visits", "case": slug})).unwrap();
        assert!(r["here"].is_null());

        let mut buf = vec![];
        write_msg(&mut buf, &json!({"cmd": "hello"})).unwrap();
        assert_eq!(read_msg(&mut buf.as_slice()).unwrap()["cmd"], "hello");
    }
}
