//! Case report (M19): one HTML file in `exports/<time>/`, with copies of the photos it shows in
//! `evidence/` next to it. The page itself is built by the window (`src/lib/report.ts`); this
//! side writes it, copies the originals (checking their SHA-256) and opens it.

use crate::db::{Case, Res};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Every source of the case at once (the report lists them per node and link).
pub fn all_sources(c: &Case) -> Res<Vec<crate::db::Source>> {
    let mut st = c
        .conn
        .prepare("SELECT id, entity_id, link_id, tool, detail, created_utc FROM source ORDER BY created_utc, id")
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map([], |r| {
            Ok(crate::db::Source { id: r.get(0)?, entity_id: r.get(1)?, link_id: r.get(2)?, tool: r.get(3)?, detail: r.get(4)?, created_utc: r.get(5)? })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string());
    rows
}

/// Write `report.html` and copy the photos of `cards` into `evidence/`. Returns the report's path.
pub fn write(c: &Case, html: &str, cards: &[i64]) -> Res<PathBuf> {
    let dir = crate::export::new_dir(&c.dir)?;
    let ev = dir.join("evidence");
    for id in cards {
        let card = c.card(*id)?;
        if card.kind != "photo" || card.path.is_empty() {
            continue;
        }
        let src = PathBuf::from(&card.path);
        let bytes = std::fs::read(&src).map_err(|e| format!("Photo {}: {e}", src.display()))?;
        let sum = hex(&Sha256::digest(&bytes));
        if sum != card.sha256 {
            return Err(format!("Photo {} does not match its SHA-256 any more: not put in the report", src.display()));
        }
        std::fs::create_dir_all(&ev).map_err(|e| e.to_string())?;
        let name = src.file_name().ok_or("bad photo name")?;
        std::fs::write(ev.join(name), &bytes).map_err(|e| e.to_string())?;
    }
    let file = dir.join("report.html");
    std::fs::write(&file, html).map_err(|e| e.to_string())?;
    Ok(file)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Only a report.html inside this case's exports folder.
pub fn check_report(c: &Case, path: &str) -> Res<PathBuf> {
    let p = Path::new(path).canonicalize().map_err(|e| e.to_string())?;
    let exports = c.dir.join("exports").canonicalize().map_err(|e| e.to_string())?;
    if !p.starts_with(&exports) || p.file_name().is_none_or(|n| n != "report.html") {
        return Err("Only reports of the open case".into());
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_report_and_checked_copies() {
        let t = tempfile::tempdir().unwrap();
        let c = Case::create(t.path(), "r").unwrap();
        let p = c.add_photo(b"\x89PNG fake", "png", "https://example.org", "paste").unwrap();
        let n = c.add_note("a note").unwrap();
        let file = write(&c, "<!doctype html><p>hi</p>", &[p.id, n.id]).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "<!doctype html><p>hi</p>");
        let copy = file.parent().unwrap().join("evidence").join(Path::new(&p.path).file_name().unwrap());
        assert_eq!(std::fs::read(&copy).unwrap(), b"\x89PNG fake");
        assert!(check_report(&c, &file.to_string_lossy()).is_ok());
        assert!(check_report(&c, &copy.to_string_lossy()).is_err());

        std::fs::write(&p.path, b"changed").unwrap();
        assert!(write(&c, "x", &[p.id]).unwrap_err().contains("SHA-256"));

        let mut b = crate::import::Batch::new("dig", "dig example.org");
        b.ent("Domain", "example.org");
        c.import_batch(&b).unwrap();
        let s = all_sources(&c).unwrap();
        assert!(s.iter().any(|s| s.tool == "dig" && s.detail == "dig example.org"));
    }
}
