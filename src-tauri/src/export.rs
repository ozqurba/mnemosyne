//! Exports: tables (CSV) and a Constellation import file, written next to the
//! graph pictures in `<case>/exports/<time>/`.

use crate::db::{Case, Res};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Node types that describe people rather than infrastructure ("Leave out people").
pub const PEOPLE: &[&str] = &["Person", "Email", "Username", "Account", "Phone"];

/// Mnemosyne type -> Constellation node type (Analytic Graph schema).
pub fn constellation_type(t: &str) -> &'static str {
    match t {
        "Domain" | "Host" => "Host Name",
        "IP" => "IP Address",
        "Netblock" | "ASN" => "Network Identifier",
        "URL" => "URL",
        "Email" => "Email",
        "Username" | "Account" | "Wallet" => "Online Identifier",
        "Person" => "Person",
        "Organisation" => "Organisation",
        "Phone" => "Telephone Identifier",
        "Hash" => "Hash",
        "Location" => "Country",
        "Document" => "Document",
        _ => "Unknown",
    }
}

/// The reverse, for Constellation CSV files dropped in `imports/`.
pub fn from_constellation_type(t: &str, value: &str) -> &'static str {
    match t {
        "Host Name" => crate::import::domain_or_host(value),
        "IP Address" => "IP",
        "Network Identifier" => if value.to_uppercase().starts_with("AS") { "ASN" } else { "Netblock" },
        "URL" => "URL",
        "Email" | "Email Address" => "Email",
        "Online Identifier" => "Username",
        "Person" => "Person",
        "Organisation" | "Organization" => "Organisation",
        "Telephone Identifier" => "Phone",
        "Hash" | "MD5 Hash" | "SHA1 Hash" | "SHA256 Hash" => "Hash",
        "Country" | "Geo" | "Location" => "Location",
        "Document" => "Document",
        _ => "Other",
    }
}

pub fn new_dir(case_dir: &Path) -> Res<PathBuf> {
    let d = case_dir.join("exports").join(chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string());
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

fn writer(p: &Path) -> Res<csv::Writer<std::fs::File>> {
    csv::Writer::from_path(p).map_err(|e| e.to_string())
}

/// Write nodes.csv, links.csv, evidence.csv and constellation.csv into `dir`.
/// Returns the file names written.
pub fn tables(c: &Case, dir: &Path, skip_people: bool) -> Res<Vec<String>> {
    let e = |x: csv::Error| x.to_string();
    let ents: Vec<_> = c.entities()?.into_iter().filter(|x| !(skip_people && PEOPLE.contains(&x.kind.as_str()))).collect();
    let keep: HashSet<i64> = ents.iter().map(|x| x.id).collect();
    let by_id: HashMap<i64, _> = ents.iter().map(|x| (x.id, x)).collect();
    let links: Vec<_> = c.links()?.into_iter().filter(|l| keep.contains(&l.src) && keep.contains(&l.dst)).collect();
    let sources = c.sources(None, None)?;
    let mut tools_of: HashMap<i64, Vec<String>> = HashMap::new();
    for s in &sources {
        if let Some(id) = s.entity_id {
            let v = tools_of.entry(id).or_default();
            if !v.contains(&s.tool) {
                v.push(s.tool.clone());
            }
        }
    }

    let mut w = writer(&dir.join("nodes.csv"))?;
    w.write_record(["id", "type", "value", "label", "confidence", "notes", "fields", "sources", "created_utc"]).map_err(e)?;
    for x in &ents {
        let fields = x
            .attrs
            .as_object()
            .map(|m| m.iter().map(|(k, v)| format!("{k}: {}", v.as_str().map(String::from).unwrap_or_else(|| v.to_string()))).collect::<Vec<_>>().join(" | "))
            .unwrap_or_default();
        let tools = tools_of.get(&x.id).map(|v| v.join(", ")).unwrap_or_default();
        w.write_record([&x.id.to_string(), &x.kind, &x.value, &x.label, &x.confidence, &x.notes, &fields, &tools, &x.created_utc]).map_err(e)?;
    }
    w.flush().map_err(|x| x.to_string())?;

    let mut w = writer(&dir.join("links.csv"))?;
    w.write_record(["id", "source_type", "source", "target_type", "target", "type", "label", "datetime_utc", "confidence", "created_utc"]).map_err(e)?;
    for l in &links {
        let (s, d) = (by_id[&l.src], by_id[&l.dst]);
        w.write_record([&l.id.to_string(), &s.kind, &s.value, &d.kind, &d.value, &l.kind, &l.label, &l.datetime_utc, &l.confidence, &l.created_utc]).map_err(e)?;
    }
    w.flush().map_err(|x| x.to_string())?;

    let mut w = writer(&dir.join("evidence.csv"))?;
    w.write_record(["id", "kind", "file", "sha256", "text", "source_url", "captured_utc", "linked_nodes"]).map_err(e)?;
    for card in c.cards()? {
        let linked: Vec<String> = card.entities.iter().filter_map(|id| by_id.get(id)).map(|x| format!("{}: {}", x.kind, x.value)).collect();
        if skip_people && card.entities.iter().any(|id| !keep.contains(id)) && linked.is_empty() {
            continue; // only linked to people that are left out
        }
        let file = Path::new(&card.path).strip_prefix(&c.dir).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        w.write_record([&card.id.to_string(), &card.kind, &file, &card.sha256, &card.text, &card.source_url, &card.captured_utc, &linked.join(" | ")]).map_err(e)?;
    }
    w.flush().map_err(|x| x.to_string())?;

    // Same columns as tools/sf2constellation, so the saved Constellation import template fits.
    let mut w = writer(&dir.join("constellation.csv"))?;
    w.write_record(["source", "source_type", "target", "target_type", "transaction_type", "relation", "datetime_utc", "mnemosyne_source_type", "mnemosyne_target_type"]).map_err(e)?;
    let mut linked: HashSet<i64> = HashSet::new();
    for l in &links {
        let (s, d) = (by_id[&l.src], by_id[&l.dst]);
        linked.insert(s.id);
        linked.insert(d.id);
        let when = if l.datetime_utc.is_empty() { l.created_utc.replace('T', " ").replace('Z', "") } else { l.datetime_utc.clone() };
        let tx = if l.kind.is_empty() { "Relationship" } else { &l.kind };
        w.write_record([&s.value, constellation_type(&s.kind), &d.value, constellation_type(&d.kind), tx, &l.label, &when, &s.kind, &d.kind]).map_err(e)?;
    }
    // Lone nodes: a row with no target, so they are not lost.
    for x in ents.iter().filter(|x| !linked.contains(&x.id)) {
        w.write_record([&x.value, constellation_type(&x.kind), "", "", "", "", "", &x.kind, ""]).map_err(e)?;
    }
    w.flush().map_err(|x| x.to_string())?;

    let mut readme = format!(
        "Mnemosyne export of \"{}\" at {} UTC\n\nnodes.csv          every node with its fields and the tools it came from\nlinks.csv          every link, by type and value of both ends\nevidence.csv       photos and notes, with SHA-256 and linked nodes\nconstellation.csv  File > Import > From File in Constellation (Analytic Graph):\n                   source/target -> Identifier, *_type -> Type, transaction_type -> Transaction Type\n",
        c.info()?.title,
        chrono::Utc::now().format("%Y-%m-%d %H:%M:%S")
    );
    if skip_people {
        readme.push_str(&format!("\nPeople were left out: no {} nodes, and no links to them.\n", PEOPLE.join(", ")));
    }
    std::fs::write(dir.join("README.txt"), readme).map_err(|x| x.to_string())?;
    Ok(vec!["nodes.csv".into(), "links.csv".into(), "evidence.csv".into(), "constellation.csv".into(), "README.txt".into()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::Batch;

    #[test]
    fn tables_and_people_filter() {
        let t = tempfile::tempdir().unwrap();
        let c = Case::create(t.path(), "x").unwrap();
        let mut b = Batch::new("test", "");
        let d = b.ent("Domain", "example.org");
        let ip = b.ent("IP", "192.0.2.1");
        let m = b.ent("Email", "a@example.org");
        let lone = b.ent("Hash", "d41d8cd98f00b204e9800998ecf8427e");
        let _ = lone;
        b.attr(&d, "registrar", "Example, Inc");
        b.link(&d, &ip, "Network", "resolves to");
        b.link(&d, &m, "Communication", "contact");
        c.import_batch(&b).unwrap();

        let all = new_dir(&c.dir).unwrap();
        tables(&c, &all, false).unwrap();
        let con = std::fs::read_to_string(all.join("constellation.csv")).unwrap();
        assert!(con.contains("example.org,Host Name,192.0.2.1,IP Address,Network,resolves to"));
        assert!(con.contains("a@example.org,Email"));
        assert!(con.contains("d41d8cd98f00b204e9800998ecf8427e,Hash,,"), "lone node kept");
        let nodes = std::fs::read_to_string(all.join("nodes.csv")).unwrap();
        assert!(nodes.contains("registrar: \"Example, Inc\"") || nodes.contains("registrar: Example, Inc"));
        assert!(nodes.contains("test"));

        std::thread::sleep(std::time::Duration::from_millis(1100)); // new timestamped folder
        let safe = new_dir(&c.dir).unwrap();
        tables(&c, &safe, true).unwrap();
        let con = std::fs::read_to_string(safe.join("constellation.csv")).unwrap();
        assert!(!con.contains("a@example.org"));
        assert!(con.contains("resolves to"));
        assert!(std::fs::read_to_string(safe.join("README.txt")).unwrap().contains("People were left out"));
    }

    #[test]
    fn type_mapping_round_trips() {
        for t in ["Domain", "IP", "Netblock", "URL", "Email", "Person", "Organisation", "Phone", "Hash"] {
            let v = match t { "Domain" => "example.org", "Netblock" => "192.0.2.0/24", _ => "x" };
            assert_eq!(from_constellation_type(constellation_type(t), v), t, "{t}");
        }
    }
}
