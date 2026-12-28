//! Undo and redo for a case, kept in SQLite itself.
//!
//! Temporary triggers on every board table write the statement that reverses each
//! change into `undo_log`, grouped by step (one user action). Undoing a step runs
//! those statements backwards; the triggers then log the opposite into the redo
//! stack. The history lives as long as the case is open.

use crate::db::Case;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

const TABLES: [&str; 6] = ["meta", "entity", "link", "source", "card", "card_link"];
/// Steps kept per case.
const KEEP: i64 = 300;

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct UndoState {
    /// What Ctrl+Z would undo, e.g. "Delete node".
    pub undo: Option<String>,
    pub redo: Option<String>,
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

impl Case {
    /// Set up the log and triggers. Called once when the case opens.
    pub fn install_undo(&self) -> Result<(), String> {
        let mut sql = String::from(
            "CREATE TEMP TABLE IF NOT EXISTS undo_log(seq INTEGER PRIMARY KEY, stack TEXT NOT NULL, step INTEGER NOT NULL, sql TEXT NOT NULL);
             CREATE TEMP TABLE IF NOT EXISTS undo_step(step INTEGER PRIMARY KEY, label TEXT NOT NULL);
             CREATE TEMP TABLE IF NOT EXISTS undo_state(mode TEXT NOT NULL, step INTEGER NOT NULL);
             DELETE FROM undo_state; INSERT INTO undo_state VALUES('off', 0);",
        );
        for t in TABLES {
            let cols: Vec<String> = self
                .conn
                .prepare(&format!("SELECT name FROM pragma_table_info('{t}')"))
                .and_then(|mut s| s.query_map([], |r| r.get::<_, String>(0))?.collect())
                .map_err(err)?;
            let set = cols.iter().map(|c| format!("'\"{c}\"='||quote(old.\"{c}\")")).collect::<Vec<_>>().join("||','||");
            let names = cols.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(",");
            let vals = cols.iter().map(|c| format!("quote(old.\"{c}\")")).collect::<Vec<_>>().join("||','||");
            // `log` adds one row to whichever stack the current mode writes to.
            let log = |inverse: &str| {
                format!(
                    "DELETE FROM undo_log WHERE stack='redo' AND (SELECT mode FROM undo_state)='normal';
                     INSERT INTO undo_log(stack,step,sql) SELECT CASE mode WHEN 'undoing' THEN 'redo' ELSE 'undo' END, step, {inverse}
                     FROM undo_state WHERE mode<>'off';"
                )
            };
            sql += &format!(
                "DROP TRIGGER IF EXISTS temp.u_{t}_i; DROP TRIGGER IF EXISTS temp.u_{t}_u; DROP TRIGGER IF EXISTS temp.u_{t}_d;
                 CREATE TEMP TRIGGER u_{t}_i AFTER INSERT ON main.{t} BEGIN {} END;
                 CREATE TEMP TRIGGER u_{t}_u AFTER UPDATE ON main.{t} BEGIN {} END;
                 CREATE TEMP TRIGGER u_{t}_d AFTER DELETE ON main.{t} BEGIN {} END;",
                log(&format!("'DELETE FROM {t} WHERE rowid='||new.rowid")),
                log(&format!("'UPDATE {t} SET '||{set}||' WHERE rowid='||old.rowid")),
                log(&format!("'INSERT INTO {t}(rowid,{names}) VALUES('||old.rowid||','||{vals}||')'")),
            );
        }
        self.conn.execute_batch(&sql).map_err(err)
    }

    /// Start a new user action: everything written until the next `step` undoes together.
    pub fn step(&self, label: &str) -> Result<(), String> {
        if self.group.get() {
            return Ok(());
        }
        let next: i64 = self
            .conn
            .query_row("SELECT COALESCE(MAX(step),0)+1 FROM undo_step", [], |r| r.get(0))
            .map_err(err)?;
        self.conn
            .execute_batch(&format!(
                "INSERT INTO undo_step VALUES({next}, {label});
                 UPDATE undo_state SET mode='normal', step={next};
                 DELETE FROM undo_log WHERE stack='undo' AND step <= {old};
                 DELETE FROM undo_step WHERE step <= {old};",
                label = quote(label),
                old = next - KEEP,
            ))
            .map_err(err)
    }

    /// Writes that should not be undone (positions picked by the app, not the user).
    pub fn untracked<T>(&self, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        self.conn.execute("UPDATE undo_state SET mode='off'", []).map_err(err)?;
        f()
    }

    pub fn undo_state(&self) -> Result<UndoState, String> {
        let top = |stack: &str| -> Result<Option<String>, String> {
            self.conn
                .query_row(
                    "SELECT s.label FROM undo_log l JOIN undo_step s ON s.step=l.step WHERE l.stack=?1 ORDER BY l.step DESC LIMIT 1",
                    [stack],
                    |r| r.get(0),
                )
                .optional()
                .map_err(err)
        };
        Ok(UndoState { undo: top("undo")?, redo: top("redo")? })
    }

    /// Undo (`redo = false`) or redo the latest step. Returns its label, or None if there is nothing.
    pub fn undo(&self, redo: bool) -> Result<Option<String>, String> {
        let (from, mode) = if redo { ("redo", "redoing") } else { ("undo", "undoing") };
        let Some(step) = self
            .conn
            .query_row("SELECT MAX(step) FROM undo_log WHERE stack=?1", [from], |r| r.get::<_, Option<i64>>(0))
            .map_err(err)?
        else {
            return Ok(None);
        };
        let label: String = self
            .conn
            .query_row("SELECT label FROM undo_step WHERE step=?1", [step], |r| r.get(0))
            .optional()
            .map_err(err)?
            .unwrap_or_else(|| "change".into());
        let stmts: Vec<(i64, String)> = self
            .conn
            .prepare("SELECT seq, sql FROM undo_log WHERE stack=?1 AND step=?2 ORDER BY seq DESC")
            .and_then(|mut s| s.query_map(params![from, step], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
            .map_err(err)?;
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        // Rows come back in reverse order: a link may return before its node does.
        tx.execute_batch("PRAGMA defer_foreign_keys = ON").map_err(err)?;
        tx.execute("DELETE FROM undo_log WHERE stack=?1 AND step=?2", params![from, step]).map_err(err)?;
        tx.execute("UPDATE undo_state SET mode=?1, step=?2", params![mode, step]).map_err(err)?;
        for (_, s) in &stmts {
            tx.execute_batch(s).map_err(|e| format!("Could not undo: {e}"))?;
        }
        tx.execute("UPDATE undo_state SET mode='off'", []).map_err(err)?;
        tx.commit().map_err(err)?;
        Ok(Some(label))
    }
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use crate::db::{Case, EntityInput, LinkInput};
    use crate::import::Batch;

    fn ent(kind: &str, value: &str) -> EntityInput {
        EntityInput { id: None, kind: kind.into(), value: value.into(), ..Default::default() }
    }

    fn counts(c: &Case) -> (usize, usize, usize, usize) {
        let g = c.graph().unwrap();
        let n = |t: &str| c.conn.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap() as usize;
        (g.entities.len(), g.links.len(), n("source"), n("card_link"))
    }

    #[test]
    fn undo_redo_round_trip() {
        let dir = std::env::temp_dir().join(format!("mnemo-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("root");
        let c = Case::create(&root, "Undo test").unwrap();
        assert_eq!(c.undo(false).unwrap(), None);

        c.step("Add node").unwrap();
        let a = c.upsert_entity(&ent("Domain", "example.org"), "manual").unwrap();
        c.step("Add node").unwrap();
        let b = c.upsert_entity(&ent("IP", "192.0.2.1"), "manual").unwrap();
        c.step("Link").unwrap();
        c.upsert_link(&LinkInput { id: None, src: a.id, dst: b.id, kind: "Network".into(), label: "resolves to".into(), ..Default::default() }, "manual")
            .unwrap();
        c.step("Add note").unwrap();
        let note = c.add_note("seen on a forum").unwrap();
        c.step("Pin note").unwrap();
        c.link_card(note.id, b.id, true).unwrap();
        let full = counts(&c);
        assert_eq!(full, (2, 1, 3, 1));

        // Deleting a node takes its link, sources and pins with it; undo brings all back.
        c.step("Delete node").unwrap();
        c.delete_entity(b.id).unwrap();
        assert_eq!(counts(&c), (1, 0, 1, 0));
        assert_eq!(c.undo_state().unwrap().undo.as_deref(), Some("Delete node"));
        assert_eq!(c.undo(false).unwrap().as_deref(), Some("Delete node"));
        assert_eq!(counts(&c), full);
        assert_eq!(c.entity(b.id).unwrap().value, "192.0.2.1");

        // Redo deletes it again, undo restores it again.
        assert_eq!(c.undo_state().unwrap().redo.as_deref(), Some("Delete node"));
        c.undo(true).unwrap();
        assert_eq!(counts(&c), (1, 0, 1, 0));
        c.undo(false).unwrap();
        assert_eq!(counts(&c), full);

        // An edit undoes to the old values; a new action clears redo.
        c.step("Edit node").unwrap();
        let mut e = ent("Domain", "example.org");
        e.id = Some(a.id);
        e.notes = "registrar is X".into();
        c.upsert_entity(&e, "manual").unwrap();
        c.undo(false).unwrap();
        assert_eq!(c.entity(a.id).unwrap().notes, "");
        c.step("Add node").unwrap();
        c.upsert_entity(&ent("Email", "a@example.org"), "manual").unwrap();
        assert_eq!(c.undo_state().unwrap().redo, None);

        // An import is one step; positions saved by the app are not steps.
        c.step("Import").unwrap();
        let mut batch = Batch::new("dig", "dig example.org");
        let k = batch.ent("Domain", "example.org");
        let h = batch.ent("Host", "www.example.org");
        batch.link(&k, &h, "Network", "CNAME");
        c.import_batch(&batch).unwrap();
        c.untracked(|| c.save_positions(&[])).unwrap();
        let before_import = (3, 1);
        c.undo(false).unwrap();
        let g = c.graph().unwrap();
        assert_eq!((g.entities.len(), g.links.len()), before_import);

        // Merge undoes fully.
        c.step("Merge").unwrap();
        c.merge_entities(a.id, &[b.id]).unwrap();
        assert_eq!(c.graph().unwrap().entities.len(), 2);
        c.undo(false).unwrap();
        assert_eq!(c.graph().unwrap().entities.len(), 3);
        assert_eq!(c.graph().unwrap().links.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
