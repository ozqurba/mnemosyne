//! The visit list: pages to look at by hand, in the browser the user picked (M18).
//! Nothing here opens a page by itself: the app or the extension opens the next one
//! when the user asks, and a page sent from the extension is ticked off.
//!
//! The list is a work list, not evidence: it is not in the undo history.

use crate::db::{now_utc, Case, Res};
use rusqlite::{params, OptionalExtension, Row};
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Visit {
    pub id: i64,
    pub url: String,
    pub entity_id: Option<i64>,
    pub reason: String,
    /// "todo", "done" or "skipped".
    pub state: String,
    pub added_utc: String,
    pub done_utc: String,
}

const COLS: &str = "id,url,entity_id,reason,state,added_utc,done_utc";

fn from_row(r: &Row) -> rusqlite::Result<Visit> {
    Ok(Visit { id: r.get(0)?, url: r.get(1)?, entity_id: r.get(2)?, reason: r.get(3)?, state: r.get(4)?, added_utc: r.get(5)?, done_utc: r.get(6)? })
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

/// The same page, however it was written: http or https, case of the host, a trailing
/// slash, a #fragment, a leading "www.". None for anything that is not a web page.
pub fn url_key(url: &str) -> Option<String> {
    let u = url.trim();
    let rest = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://")).or_else(|| {
        let l = u.to_ascii_lowercase();
        if l.starts_with("https://") { Some(&u[8..]) } else if l.starts_with("http://") { Some(&u[7..]) } else { None }
    })?;
    let rest = rest.split('#').next().unwrap_or("");
    let (host, path) = match rest.find(['/', '?']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).trim_end_matches('.');
    if host.is_empty() || host.contains(char::is_whitespace) {
        return None;
    }
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix("/?").map(|p| p.to_string()).unwrap_or_else(|| path.replace("/?", "?"));
    Some(format!("{host}{path}"))
}

impl Case {
    pub fn visits(&self) -> Res<Vec<Visit>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {COLS} FROM visit ORDER BY CASE state WHEN 'todo' THEN 0 ELSE 1 END, id"))
            .map_err(err)?;
        let rows = st.query_map([], from_row).map_err(err)?.collect::<Result<Vec<_>, _>>().map_err(err);
        rows
    }

    /// Add a page; one already on the list keeps its place (and goes back to "todo" if it was skipped).
    pub fn visit_add(&self, url: &str, entity_id: Option<i64>, reason: &str) -> Res<Visit> {
        let key = url_key(url).ok_or_else(|| format!("Not a web page: {url}"))?;
        let found: Option<i64> = self.conn.query_row("SELECT id FROM visit WHERE key=?1", [&key], |r| r.get(0)).optional().map_err(err)?;
        let id = match found {
            Some(id) => {
                self.conn
                    .execute(
                        "UPDATE visit SET state=CASE state WHEN 'skipped' THEN 'todo' ELSE state END,
                         entity_id=COALESCE(entity_id, ?2), reason=CASE reason WHEN '' THEN ?3 ELSE reason END WHERE id=?1",
                        params![id, entity_id, reason],
                    )
                    .map_err(err)?;
                id
            }
            None => {
                self.conn
                    .execute(
                        "INSERT INTO visit(url,key,entity_id,reason,added_utc) VALUES(?1,?2,?3,?4,?5)",
                        params![url.trim(), key, entity_id, reason, now_utc()],
                    )
                    .map_err(err)?;
                self.conn.last_insert_rowid()
            }
        };
        self.visit(id)
    }

    pub fn visit(&self, id: i64) -> Res<Visit> {
        self.conn.query_row(&format!("SELECT {COLS} FROM visit WHERE id=?1"), [id], from_row).map_err(err)
    }

    pub fn visit_set(&self, id: i64, state: &str) -> Res<Visit> {
        if !["todo", "done", "skipped"].contains(&state) {
            return Err(format!("Unknown state {state}"));
        }
        let done = if state == "todo" { String::new() } else { now_utc() };
        self.conn.execute("UPDATE visit SET state=?2, done_utc=?3 WHERE id=?1", params![id, state, done]).map_err(err)?;
        self.visit(id)
    }

    pub fn visit_delete(&self, id: i64) -> Res<()> {
        self.conn.execute("DELETE FROM visit WHERE id=?1", [id]).map_err(err)?;
        Ok(())
    }

    /// Tick off the page with this address, if it is on the list and not done yet.
    pub fn visit_done_url(&self, url: &str) -> Res<bool> {
        let Some(key) = url_key(url) else { return Ok(false) };
        let n = self
            .conn
            .execute("UPDATE visit SET state='done', done_utc=?2 WHERE key=?1 AND state<>'done'", params![key, now_utc()])
            .map_err(err)?;
        Ok(n > 0)
    }
}

/// A tool that ran on a value (from `runs/*/run.json`; older runs from the folder name).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct RunRec {
    pub tool: String,
    pub value: String,
    /// Only the folder name was there: the value lost its odd characters and is cut at 40.
    pub from_folder: bool,
}

pub fn runs_done(case_dir: &Path) -> Vec<RunRec> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(case_dir.join("runs")) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if let Some(v) = std::fs::read_to_string(p.join("run.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
            let g = |k: &str| v[k].as_str().unwrap_or("").to_string();
            out.push(RunRec { tool: g("tool"), value: g("value"), from_folder: false });
            continue;
        }
        // <yyyymmdd>-<hhmmss>-<tool name>-<value>
        let name = e.file_name().to_string_lossy().to_string();
        let mut parts = name.splitn(4, '-');
        let (Some(_), Some(_), Some(tool), Some(value)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { continue };
        out.push(RunRec { tool: tool.to_ascii_lowercase(), value: value.to_string(), from_folder: true });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_match_the_same_page() {
        let k = |u: &str| url_key(u).unwrap();
        assert_eq!(k("https://github.com/ozqurex"), "github.com/ozqurex");
        assert_eq!(k("http://WWW.GitHub.com/ozqurex/#top"), "github.com/ozqurex");
        assert_eq!(k("HTTPS://github.com/ozqurex/?tab=repos"), "github.com/ozqurex?tab=repos");
        assert_eq!(k("https://example.org"), k("https://example.org/"));
        assert_ne!(k("https://github.com/OzqureX"), k("https://github.com/ozqurex"), "paths keep their case");
        assert!(url_key("file:///etc/passwd").is_none());
        assert!(url_key("javascript:alert(1)").is_none());
        assert!(url_key("https://").is_none());
    }

    #[test]
    fn list_add_tick_skip() {
        let t = tempfile::tempdir().unwrap();
        let c = Case::create(t.path(), "v").unwrap();
        let mut b = crate::import::Batch::new("t", "");
        b.ent("Account", "https://github.com/ozqurex");
        c.import_batch(&b).unwrap();
        let acc = c.entities().unwrap()[0].id;

        let v = c.visit_add("https://github.com/ozqurex", Some(acc), "never opened").unwrap();
        assert_eq!((v.state.as_str(), v.entity_id), ("todo", Some(acc)));
        let again = c.visit_add("http://www.github.com/ozqurex/", None, "other").unwrap();
        assert_eq!(again.id, v.id);
        assert_eq!(again.reason, "never opened");
        assert!(c.visit_add("ftp://x.org", None, "").is_err());

        let w = c.visit_add("https://gitlab.com/ozqurex", None, "").unwrap();
        c.visit_set(w.id, "skipped").unwrap();
        assert_eq!(c.visit_add("https://gitlab.com/ozqurex", None, "").unwrap().state, "todo");

        assert!(c.visit_done_url("https://github.com/ozqurex#readme").unwrap());
        assert!(!c.visit_done_url("https://github.com/ozqurex").unwrap(), "already done");
        let list = c.visits().unwrap();
        assert_eq!(list[0].id, w.id, "to-do first");
        assert_eq!(list[1].state, "done");
        assert!(!list[1].done_utc.is_empty());

        c.delete_entity(acc).unwrap();
        assert_eq!(c.visit(v.id).unwrap().entity_id, None, "the page stays when its node goes");
        c.visit_delete(w.id).unwrap();
        assert_eq!(c.visits().unwrap().len(), 1);
    }

    #[test]
    fn runs_from_records_and_old_folders() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("runs");
        std::fs::create_dir_all(r.join("20261201-101010-Sherlock-ozqurex")).unwrap();
        std::fs::create_dir_all(r.join("20261202-101010-Holehe-oz_example.org")).unwrap();
        std::fs::write(r.join("20261202-101010-Holehe-oz_example.org/run.json"), r#"{"tool":"holehe","kind":"Email","value":"oz@example.org"}"#).unwrap();
        let mut runs = runs_done(t.path());
        runs.sort_by(|a, b| a.tool.cmp(&b.tool));
        assert_eq!(runs[0], RunRec { tool: "holehe".into(), value: "oz@example.org".into(), from_folder: false });
        assert_eq!(runs[1], RunRec { tool: "sherlock".into(), value: "ozqurex".into(), from_folder: true });
    }
}
