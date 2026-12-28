//! Case storage: one SQLite file per case, plus the evidence files next to it.
//!
//! Layout of a case folder:
//!   <root>/<slug>/mnemosyne.db
//!   <root>/<slug>/shots/<sha256>.<ext>   originals, never changed
//!   <root>/<slug>/imports/               raw tool output (later milestones)
//!   <root>/<slug>/MANIFEST.csv           same columns as notes/EVIDENCE.md

use crate::import::{Batch, ImportResult};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub type Res<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

pub fn now_utc() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS entity (
  id INTEGER PRIMARY KEY,
  type TEXT NOT NULL,
  value TEXT NOT NULL,
  label TEXT NOT NULL DEFAULT '',
  confidence TEXT NOT NULL DEFAULT '',
  notes TEXT NOT NULL DEFAULT '',
  attrs TEXT NOT NULL DEFAULT '{}',
  x REAL, y REAL,
  created_utc TEXT NOT NULL,
  UNIQUE(type, value)
);
CREATE TABLE IF NOT EXISTS link (
  id INTEGER PRIMARY KEY,
  src INTEGER NOT NULL REFERENCES entity(id) ON DELETE CASCADE,
  dst INTEGER NOT NULL REFERENCES entity(id) ON DELETE CASCADE,
  type TEXT NOT NULL DEFAULT 'Relationship',
  label TEXT NOT NULL DEFAULT '',
  datetime_utc TEXT NOT NULL DEFAULT '',
  confidence TEXT NOT NULL DEFAULT '',
  created_utc TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS source (
  id INTEGER PRIMARY KEY,
  entity_id INTEGER REFERENCES entity(id) ON DELETE CASCADE,
  link_id INTEGER REFERENCES link(id) ON DELETE CASCADE,
  tool TEXT NOT NULL,
  detail TEXT NOT NULL DEFAULT '',
  created_utc TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS card (
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL CHECK (kind IN ('photo', 'note')),
  text TEXT NOT NULL DEFAULT '',
  sha256 TEXT NOT NULL DEFAULT '',
  file TEXT NOT NULL DEFAULT '',
  source_url TEXT NOT NULL DEFAULT '',
  captured_utc TEXT NOT NULL,
  x REAL, y REAL
);
CREATE TABLE IF NOT EXISTS card_link (
  card_id INTEGER NOT NULL REFERENCES card(id) ON DELETE CASCADE,
  entity_id INTEGER NOT NULL REFERENCES entity(id) ON DELETE CASCADE,
  PRIMARY KEY (card_id, entity_id)
);
CREATE TABLE IF NOT EXISTS visit (
  id INTEGER PRIMARY KEY,
  url TEXT NOT NULL,
  key TEXT NOT NULL UNIQUE,
  entity_id INTEGER REFERENCES entity(id) ON DELETE SET NULL,
  reason TEXT NOT NULL DEFAULT '',
  state TEXT NOT NULL DEFAULT 'todo' CHECK (state IN ('todo', 'done', 'skipped')),
  added_utc TEXT NOT NULL,
  done_utc TEXT NOT NULL DEFAULT ''
);
"#;

const MANIFEST_HEADER: &str = "file,sha256,source_url,archive_url,captured_at_utc,captured_by,note\n";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entity {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub value: String,
    pub label: String,
    pub confidence: String,
    pub notes: String,
    pub attrs: serde_json::Value,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub created_utc: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct EntityInput {
    pub id: Option<i64>,
    #[serde(rename = "type")]
    pub kind: String,
    pub value: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub confidence: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub attrs: Option<serde_json::Value>,
    pub x: Option<f64>,
    pub y: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Link {
    pub id: i64,
    pub src: i64,
    pub dst: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub label: String,
    pub datetime_utc: String,
    pub confidence: String,
    pub created_utc: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct LinkInput {
    pub id: Option<i64>,
    pub src: i64,
    pub dst: i64,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub datetime_utc: String,
    #[serde(default)]
    pub confidence: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Source {
    pub id: i64,
    pub entity_id: Option<i64>,
    pub link_id: Option<i64>,
    pub tool: String,
    pub detail: String,
    pub created_utc: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Card {
    pub id: i64,
    pub kind: String,
    pub text: String,
    pub sha256: String,
    /// Absolute path of the photo file, empty for notes.
    pub path: String,
    pub source_url: String,
    pub captured_utc: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub entities: Vec<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Graph {
    pub entities: Vec<Entity>,
    pub links: Vec<Link>,
    pub cards: Vec<Card>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct CaseInfo {
    pub slug: String,
    pub title: String,
    pub question: String,
    pub dir: String,
    /// Kept as an encrypted file (lock.rs).
    #[serde(default)]
    pub locked: bool,
    /// Something to tell when it opens ("recovered after a crash").
    #[serde(default)]
    pub note: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Position {
    pub kind: String, // "entity" or "card"
    pub id: i64,
    pub x: f64,
    pub y: f64,
}

pub struct Case {
    pub dir: PathBuf,
    pub slug: String,
    pub conn: Connection,
    /// While set, actions join the open undo step (several deletes undo as one).
    pub group: std::cell::Cell<bool>,
}

pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

/// All case folders under root (folders holding a mnemosyne.db).
pub fn list_cases(root: &Path) -> Res<Vec<CaseInfo>> {
    let mut out = vec![];
    if !root.exists() {
        return Ok(out);
    }
    for e in fs::read_dir(root).map_err(err)? {
        let p = e.map_err(err)?.path();
        if p.join("mnemosyne.db").exists() {
            if let Ok(c) = Case::open(&p) {
                out.push(c.info()?);
            }
        }
    }
    out.sort_by(|a, b| a.slug.cmp(&b.slug));
    Ok(out)
}

fn entity_from(r: &Row) -> rusqlite::Result<Entity> {
    let attrs: String = r.get(6)?;
    Ok(Entity {
        id: r.get(0)?,
        kind: r.get(1)?,
        value: r.get(2)?,
        label: r.get(3)?,
        confidence: r.get(4)?,
        notes: r.get(5)?,
        attrs: serde_json::from_str(&attrs).unwrap_or(serde_json::json!({})),
        x: r.get(7)?,
        y: r.get(8)?,
        created_utc: r.get(9)?,
    })
}
const ENTITY_COLS: &str = "id,type,value,label,confidence,notes,attrs,x,y,created_utc";

fn link_from(r: &Row) -> rusqlite::Result<Link> {
    Ok(Link {
        id: r.get(0)?,
        src: r.get(1)?,
        dst: r.get(2)?,
        kind: r.get(3)?,
        label: r.get(4)?,
        datetime_utc: r.get(5)?,
        confidence: r.get(6)?,
        created_utc: r.get(7)?,
    })
}
const LINK_COLS: &str = "id,src,dst,type,label,datetime_utc,confidence,created_utc";

impl Case {
    pub fn create(root: &Path, title: &str) -> Res<Case> {
        let slug = slugify(title);
        if slug.is_empty() {
            return Err("Enter a case name with letters or numbers".into());
        }
        let dir = root.join(&slug);
        if dir.join("mnemosyne.db").exists() {
            return Err(format!("A case named \"{slug}\" already exists"));
        }
        fs::create_dir_all(&dir).map_err(err)?;
        let case = Case::open(&dir)?;
        case.set_meta("title", title.trim())?;
        case.set_meta("created_utc", &now_utc())?;
        Ok(case)
    }

    pub fn open(dir: &Path) -> Res<Case> {
        fs::create_dir_all(dir.join("shots")).map_err(err)?;
        fs::create_dir_all(dir.join("imports")).map_err(err)?;
        let conn = Connection::open(dir.join("mnemosyne.db")).map_err(err)?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")
            .map_err(err)?;
        conn.execute_batch(SCHEMA).map_err(err)?;
        let slug = dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let case = Case { dir: dir.to_path_buf(), slug, conn, group: Default::default() };
        case.install_undo()?;
        Ok(case)
    }

    pub fn meta(&self, key: &str) -> Res<String> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key=?1", [key], |r| r.get(0))
            .optional()
            .map_err(err)?
            .unwrap_or_default())
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Res<()> {
        self.conn
            .execute(
                "INSERT INTO meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![key, value],
            )
            .map_err(err)?;
        Ok(())
    }

    pub fn info(&self) -> Res<CaseInfo> {
        let title = self.meta("title")?;
        Ok(CaseInfo {
            title: if title.is_empty() { self.slug.clone() } else { title },
            question: self.meta("question")?,
            slug: self.slug.clone(),
            dir: self.dir.to_string_lossy().to_string(),
            locked: false,
            note: String::new(),
        })
    }

    // ---------- entities ----------

    pub fn entity(&self, id: i64) -> Res<Entity> {
        self.conn
            .query_row(&format!("SELECT {ENTITY_COLS} FROM entity WHERE id=?1"), [id], entity_from)
            .map_err(err)
    }

    pub fn entities(&self) -> Res<Vec<Entity>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {ENTITY_COLS} FROM entity ORDER BY id"))
            .map_err(err)?;
        let rows = st.query_map([], entity_from).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    /// Create or update. With no id, an existing (type, value) pair is reused,
    /// so the same thing found twice becomes one node.
    pub fn upsert_entity(&self, e: &EntityInput, tool: &str) -> Res<Entity> {
        let kind = e.kind.trim();
        let value = e.value.trim();
        if kind.is_empty() || value.is_empty() {
            return Err("Type and value are required".into());
        }
        let attrs = e.attrs.clone().unwrap_or(serde_json::json!({})).to_string();
        if let Some(id) = e.id {
            self.conn
                .execute(
                    "UPDATE entity SET type=?1,value=?2,label=?3,confidence=?4,notes=?5,attrs=?6 WHERE id=?7",
                    params![kind, value, e.label, e.confidence, e.notes, attrs, id],
                )
                .map_err(|x| {
                    if x.to_string().contains("UNIQUE") {
                        format!("Another {kind} node already has the value \"{value}\". Merge them instead.")
                    } else {
                        x.to_string()
                    }
                })?;
            return self.entity(id);
        }
        let existing: Option<i64> = self
            .conn
            .query_row("SELECT id FROM entity WHERE type=?1 AND value=?2", params![kind, value], |r| r.get(0))
            .optional()
            .map_err(err)?;
        let id = match existing {
            Some(id) => id,
            None => {
                self.conn
                    .execute(
                        "INSERT INTO entity(type,value,label,confidence,notes,attrs,x,y,created_utc) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                        params![kind, value, e.label, e.confidence, e.notes, attrs, e.x, e.y, now_utc()],
                    )
                    .map_err(err)?;
                self.conn.last_insert_rowid()
            }
        };
        self.add_source(Some(id), None, tool, "")?;
        self.entity(id)
    }

    pub fn delete_entity(&self, id: i64) -> Res<()> {
        self.conn.execute("DELETE FROM entity WHERE id=?1", [id]).map_err(err)?;
        Ok(())
    }

    /// Move links, sources and card links of `others` onto `keep`, then delete `others`.
    pub fn merge_entities(&self, keep: i64, others: &[i64]) -> Res<Entity> {
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        for &o in others.iter().filter(|&&o| o != keep) {
            let old = self.entity(o)?;
            tx.execute("UPDATE link SET src=?1 WHERE src=?2", params![keep, o]).map_err(err)?;
            tx.execute("UPDATE link SET dst=?1 WHERE dst=?2", params![keep, o]).map_err(err)?;
            tx.execute("UPDATE source SET entity_id=?1 WHERE entity_id=?2", params![keep, o]).map_err(err)?;
            tx.execute(
                "INSERT OR IGNORE INTO card_link(card_id,entity_id) SELECT card_id,?1 FROM card_link WHERE entity_id=?2",
                params![keep, o],
            )
            .map_err(err)?;
            tx.execute(
                "INSERT INTO source(entity_id,tool,detail,created_utc) VALUES(?1,'merge',?2,?3)",
                params![keep, format!("merged {}: {}", old.kind, old.value), now_utc()],
            )
            .map_err(err)?;
            // Keep notes of the merged node.
            if !old.notes.is_empty() {
                tx.execute(
                    "UPDATE entity SET notes = CASE WHEN notes='' THEN ?1 ELSE notes || char(10) || ?1 END WHERE id=?2",
                    params![old.notes, keep],
                )
                .map_err(err)?;
            }
            tx.execute("DELETE FROM entity WHERE id=?1", [o]).map_err(err)?;
        }
        // A merge can turn A->B into A->A.
        tx.execute("DELETE FROM link WHERE src=dst", []).map_err(err)?;
        tx.commit().map_err(err)?;
        self.entity(keep)
    }

    // ---------- links ----------

    pub fn link(&self, id: i64) -> Res<Link> {
        self.conn
            .query_row(&format!("SELECT {LINK_COLS} FROM link WHERE id=?1"), [id], link_from)
            .map_err(err)
    }

    pub fn links(&self) -> Res<Vec<Link>> {
        let mut st = self.conn.prepare(&format!("SELECT {LINK_COLS} FROM link ORDER BY id")).map_err(err)?;
        let rows = st.query_map([], link_from).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    pub fn upsert_link(&self, l: &LinkInput, tool: &str) -> Res<Link> {
        if l.src == l.dst {
            return Err("A link needs two different nodes".into());
        }
        let kind = if l.kind.trim().is_empty() { "Relationship" } else { l.kind.trim() };
        if let Some(id) = l.id {
            self.conn
                .execute(
                    "UPDATE link SET src=?1,dst=?2,type=?3,label=?4,datetime_utc=?5,confidence=?6 WHERE id=?7",
                    params![l.src, l.dst, kind, l.label, l.datetime_utc, l.confidence, id],
                )
                .map_err(err)?;
            return self.link(id);
        }
        self.conn
            .execute(
                "INSERT INTO link(src,dst,type,label,datetime_utc,confidence,created_utc) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![l.src, l.dst, kind, l.label, l.datetime_utc, l.confidence, now_utc()],
            )
            .map_err(err)?;
        let id = self.conn.last_insert_rowid();
        self.add_source(None, Some(id), tool, "")?;
        self.link(id)
    }

    pub fn delete_link(&self, id: i64) -> Res<()> {
        self.conn.execute("DELETE FROM link WHERE id=?1", [id]).map_err(err)?;
        Ok(())
    }

    // ---------- sources ----------

    pub fn add_source(&self, entity_id: Option<i64>, link_id: Option<i64>, tool: &str, detail: &str) -> Res<()> {
        self.conn
            .execute(
                "INSERT INTO source(entity_id,link_id,tool,detail,created_utc) VALUES(?1,?2,?3,?4,?5)",
                params![entity_id, link_id, tool, detail, now_utc()],
            )
            .map_err(err)?;
        Ok(())
    }

    /// Sources of one node or one link; with both None, every source in the case.
    pub fn sources(&self, entity_id: Option<i64>, link_id: Option<i64>) -> Res<Vec<Source>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT id,entity_id,link_id,tool,detail,created_utc FROM source
                 WHERE (?1 IS NOT NULL AND entity_id=?1) OR (?2 IS NOT NULL AND link_id=?2)
                    OR (?1 IS NULL AND ?2 IS NULL) ORDER BY id",
            )
            .map_err(err)?;
        let rows = st
            .query_map(params![entity_id, link_id], |r| {
                Ok(Source {
                    id: r.get(0)?,
                    entity_id: r.get(1)?,
                    link_id: r.get(2)?,
                    tool: r.get(3)?,
                    detail: r.get(4)?,
                    created_utc: r.get(5)?,
                })
            })
            .map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    // ---------- cards (photos and notes) ----------

    pub fn card(&self, id: i64) -> Res<Card> {
        let mut c = self
            .conn
            .query_row(
                "SELECT id,kind,text,sha256,file,source_url,captured_utc,x,y FROM card WHERE id=?1",
                [id],
                |r| {
                    let file: String = r.get(4)?;
                    Ok(Card {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        text: r.get(2)?,
                        sha256: r.get(3)?,
                        path: if file.is_empty() { String::new() } else { self.dir.join(&file).to_string_lossy().to_string() },
                        source_url: r.get(5)?,
                        captured_utc: r.get(6)?,
                        x: r.get(7)?,
                        y: r.get(8)?,
                        entities: vec![],
                    })
                },
            )
            .map_err(err)?;
        let mut st = self.conn.prepare("SELECT entity_id FROM card_link WHERE card_id=?1").map_err(err)?;
        c.entities = st.query_map([id], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        Ok(c)
    }

    pub fn cards(&self) -> Res<Vec<Card>> {
        let ids: Vec<i64> = {
            let mut st = self.conn.prepare("SELECT id FROM card ORDER BY id DESC").map_err(err)?;
            let rows = st.query_map([], |r| r.get(0)).map_err(err)?;
            rows.collect::<Result<_, _>>().map_err(err)?
        };
        ids.into_iter().map(|id| self.card(id)).collect()
    }

    pub fn add_note(&self, text: &str) -> Res<Card> {
        self.conn
            .execute("INSERT INTO card(kind,text,captured_utc) VALUES('note',?1,?2)", params![text, now_utc()])
            .map_err(err)?;
        self.card(self.conn.last_insert_rowid())
    }

    /// Save a photo: hash it, store it once under shots/, add a MANIFEST.csv row.
    pub fn add_photo(&self, bytes: &[u8], ext: &str, source_url: &str, how: &str) -> Res<Card> {
        self.add_photo_full(bytes, ext, source_url, "", how)
    }

    /// `add_photo`, with an archive.org copy of the source for the manifest.
    pub fn add_photo_full(&self, bytes: &[u8], ext: &str, source_url: &str, archive_url: &str, how: &str) -> Res<Card> {
        if bytes.is_empty() {
            return Err("The image is empty".into());
        }
        let ext: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
        let ext = if ext.is_empty() { "png".to_string() } else { ext };
        let sha = format!("{:x}", Sha256::digest(bytes));
        if let Some(id) = self
            .conn
            .query_row("SELECT id FROM card WHERE sha256=?1", [&sha], |r| r.get::<_, i64>(0))
            .optional()
            .map_err(err)?
        {
            return self.card(id); // same file already in this case
        }
        let rel = format!("shots/{sha}.{ext}");
        let abs = self.dir.join(&rel);
        fs::write(&abs, bytes).map_err(err)?;
        let captured = now_utc();
        self.conn
            .execute(
                "INSERT INTO card(kind,sha256,file,source_url,captured_utc) VALUES('photo',?1,?2,?3,?4)",
                params![sha, rel, source_url, captured],
            )
            .map_err(err)?;
        let id = self.conn.last_insert_rowid();
        self.append_manifest(&rel, &sha, source_url, archive_url, &captured, how)?;
        self.card(id)
    }

    fn append_manifest(&self, file: &str, sha: &str, url: &str, archive: &str, captured: &str, how: &str) -> Res<()> {
        let path = self.dir.join("MANIFEST.csv");
        let new = !path.exists();
        let mut f = OpenOptions::new().create(true).append(true).open(&path).map_err(err)?;
        if new {
            f.write_all(MANIFEST_HEADER.as_bytes()).map_err(err)?;
        }
        let q = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
        let line = [q(file), q(sha), q(url), q(archive), q(captured), q(&format!("mnemosyne ({how})")), q("")].join(",");
        f.write_all(format!("{line}\n").as_bytes()).map_err(err)?;
        Ok(())
    }

    pub fn update_card(&self, id: i64, text: &str, source_url: &str) -> Res<Card> {
        self.conn
            .execute("UPDATE card SET text=?1, source_url=?2 WHERE id=?3", params![text, source_url, id])
            .map_err(err)?;
        self.card(id)
    }

    /// Removes the card from the board. A photo file stays in shots/ and in the manifest:
    /// evidence originals are never deleted by the app.
    pub fn delete_card(&self, id: i64) -> Res<()> {
        self.conn.execute("DELETE FROM card WHERE id=?1", [id]).map_err(err)?;
        Ok(())
    }

    pub fn link_card(&self, card_id: i64, entity_id: i64, on: bool) -> Res<Card> {
        if on {
            self.conn
                .execute("INSERT OR IGNORE INTO card_link(card_id,entity_id) VALUES(?1,?2)", params![card_id, entity_id])
                .map_err(err)?;
        } else {
            self.conn
                .execute("DELETE FROM card_link WHERE card_id=?1 AND entity_id=?2", params![card_id, entity_id])
                .map_err(err)?;
        }
        self.card(card_id)
    }

    // ---------- import ----------

    /// Mark candidates that are already on the graph (same type and value).
    pub fn annotate(&self, b: &mut Batch) -> Res<()> {
        for e in b.entities.iter_mut() {
            e.existing_id = self
                .conn
                .query_row("SELECT id FROM entity WHERE type=?1 AND value=?2", params![e.kind, e.value], |r| r.get(0))
                .optional()
                .map_err(err)?;
        }
        Ok(())
    }

    /// Write a reviewed batch: new nodes are created, existing ones get the new
    /// fields merged in, links are added once, and every row records the tool.
    pub fn import_batch(&self, b: &Batch) -> Res<ImportResult> {
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        let now = now_utc();
        let mut ids = std::collections::HashMap::new();
        let mut res = ImportResult::default();
        for e in &b.entities {
            let found: Option<(i64, String)> = tx
                .query_row("SELECT id, attrs FROM entity WHERE type=?1 AND value=?2", params![e.kind, e.value], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()
                .map_err(err)?;
            let id = match found {
                Some((id, attrs)) => {
                    let mut cur: serde_json::Map<String, serde_json::Value> =
                        serde_json::from_str(&attrs).unwrap_or_default();
                    for (k, v) in &e.attrs {
                        cur.entry(k.clone()).or_insert_with(|| serde_json::Value::String(v.clone()));
                    }
                    tx.execute(
                        "UPDATE entity SET attrs=?1, label=CASE WHEN label='' THEN ?2 ELSE label END WHERE id=?3",
                        params![serde_json::Value::Object(cur).to_string(), e.label, id],
                    )
                    .map_err(err)?;
                    res.updated += 1;
                    id
                }
                None => {
                    let attrs = serde_json::to_string(&e.attrs).map_err(err)?;
                    tx.execute(
                        "INSERT INTO entity(type,value,label,attrs,created_utc) VALUES(?1,?2,?3,?4,?5)",
                        params![e.kind, e.value, e.label, attrs, now],
                    )
                    .map_err(err)?;
                    res.added += 1;
                    tx.last_insert_rowid()
                }
            };
            tx.execute(
                "INSERT INTO source(entity_id,tool,detail,created_utc) VALUES(?1,?2,?3,?4)",
                params![id, b.tool, b.detail, now],
            )
            .map_err(err)?;
            ids.insert(e.key.clone(), id);
        }
        for l in &b.links {
            let (Some(&src), Some(&dst)) = (ids.get(&l.src), ids.get(&l.dst)) else { continue };
            let dup: Option<i64> = tx
                .query_row("SELECT id FROM link WHERE src=?1 AND dst=?2 AND label=?3", params![src, dst, l.label], |r| r.get(0))
                .optional()
                .map_err(err)?;
            if dup.is_some() || src == dst {
                continue;
            }
            tx.execute(
                "INSERT INTO link(src,dst,type,label,datetime_utc,created_utc) VALUES(?1,?2,?3,?4,?5,?6)",
                params![src, dst, l.kind, l.label, l.datetime_utc, now],
            )
            .map_err(err)?;
            let lid = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO source(link_id,tool,detail,created_utc) VALUES(?1,?2,?3,?4)",
                params![lid, b.tool, b.detail, now],
            )
            .map_err(err)?;
            res.links += 1;
        }
        tx.commit().map_err(err)?;
        Ok(res)
    }

    // ---------- graph ----------

    pub fn graph(&self) -> Res<Graph> {
        Ok(Graph { entities: self.entities()?, links: self.links()?, cards: self.cards()? })
    }

    pub fn save_positions(&self, ps: &[Position]) -> Res<()> {
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        for p in ps {
            let table = match p.kind.as_str() {
                "entity" => "entity",
                "card" => "card",
                _ => continue,
            };
            tx.execute(&format!("UPDATE {table} SET x=?1, y=?2 WHERE id=?3"), params![p.x, p.y, p.id])
                .map_err(err)?;
        }
        tx.commit().map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(kind: &str, value: &str) -> EntityInput {
        EntityInput {
            id: None,
            kind: kind.into(),
            value: value.into(),
            label: String::new(),
            confidence: String::new(),
            notes: String::new(),
            attrs: None,
            x: None,
            y: None,
        }
    }

    #[test]
    fn same_type_and_value_is_one_node() {
        let t = tempfile::tempdir().unwrap();
        let c = Case::create(t.path(), "Test Case").unwrap();
        let a = c.upsert_entity(&input("Domain", "example.org"), "manual").unwrap();
        let b = c.upsert_entity(&input("Domain", " example.org "), "spiderfoot").unwrap();
        assert_eq!(a.id, b.id);
        assert_eq!(c.sources(Some(a.id), None).unwrap().len(), 2);
        assert_eq!(c.info().unwrap().title, "Test Case");
        assert_eq!(list_cases(t.path()).unwrap()[0].slug, "test-case");
    }

    #[test]
    fn merge_moves_links_and_cards() {
        let t = tempfile::tempdir().unwrap();
        let c = Case::create(t.path(), "m").unwrap();
        let a = c.upsert_entity(&input("Domain", "a.org"), "manual").unwrap();
        let b = c.upsert_entity(&input("Domain", "www.a.org"), "manual").unwrap();
        let ip = c.upsert_entity(&input("IP", "192.0.2.1"), "manual").unwrap();
        let l = LinkInput { id: None, src: b.id, dst: ip.id, kind: "Network".into(), label: "resolves to".into(), datetime_utc: String::new(), confidence: String::new() };
        c.upsert_link(&l, "manual").unwrap();
        let ab = LinkInput { src: a.id, dst: b.id, ..l.clone() };
        c.upsert_link(&ab, "manual").unwrap();
        let note = c.add_note("same site").unwrap();
        c.link_card(note.id, b.id, true).unwrap();

        c.merge_entities(a.id, &[b.id]).unwrap();
        let links = c.links().unwrap();
        assert_eq!(links.len(), 1, "self link removed");
        assert_eq!((links[0].src, links[0].dst), (a.id, ip.id));
        assert_eq!(c.card(note.id).unwrap().entities, vec![a.id]);
        assert_eq!(c.entities().unwrap().len(), 2);
    }

    #[test]
    fn import_creates_merges_and_links_once() {
        let t = tempfile::tempdir().unwrap();
        let c = Case::create(t.path(), "i").unwrap();
        c.upsert_entity(&input("Domain", "example.org"), "manual").unwrap();
        let mut b = Batch::new("dig", "dig example.org");
        let d = b.ent("Domain", "example.org");
        b.attr(&d, "txt", "v=spf1 -all");
        let ip = b.ent("IP", "192.0.2.1");
        b.link(&d, &ip, "Network", "resolves to");
        c.annotate(&mut b).unwrap();
        assert!(b.entities[0].existing_id.is_some() && b.entities[1].existing_id.is_none());
        let r = c.import_batch(&b).unwrap();
        assert_eq!((r.added, r.updated, r.links), (1, 1, 1));
        let r2 = c.import_batch(&b).unwrap();
        assert_eq!((r2.added, r2.links), (0, 0));
        let dom = c.entities().unwrap().into_iter().find(|e| e.value == "example.org").unwrap();
        assert_eq!(dom.attrs["txt"], "v=spf1 -all");
        assert!(c.sources(Some(dom.id), None).unwrap().iter().any(|s| s.tool == "dig" && s.detail == "dig example.org"));
    }

    #[test]
    fn photo_is_hashed_stored_once_and_in_manifest() {
        let t = tempfile::tempdir().unwrap();
        let c = Case::create(t.path(), "p").unwrap();
        let p1 = c.add_photo(b"fake image", "png", "https://example.org", "paste").unwrap();
        let p2 = c.add_photo(b"fake image", "png", "", "paste").unwrap();
        assert_eq!(p1.id, p2.id);
        assert_eq!(p1.sha256.len(), 64);
        assert!(Path::new(&p1.path).exists());
        let m = fs::read_to_string(c.dir.join("MANIFEST.csv")).unwrap();
        assert!(m.starts_with("file,sha256"));
        assert_eq!(m.lines().count(), 2);
        c.delete_card(p1.id).unwrap();
        assert!(Path::new(&p1.path).exists(), "original kept");
    }
}
