//! The `imports/` folder of a case, and `mnemo push` that writes into it.
//!
//! The app checks the folder every few seconds. Each file is recognised by its
//! content, turned into a batch for the review window, then moved to
//! `imports/done/` (or `imports/failed/` with a note on why).
//!
//! Recognised: Mnemosyne JSON (`{"nodes": […], "links": […]}`), Constellation CSV
//! (the columns Mnemosyne and sf2constellation write), Sherlock CSV, Holehe CSV,
//! Maigret simple JSON, SpiderFoot JSON. Anything else is read as text and the
//! indicators in it are picked out.

use crate::adapters;
use crate::export::from_constellation_type;
use crate::import::{extract_text, key, Batch};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct PushNode {
    #[serde(rename = "type")]
    kind: String,
    value: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    attrs: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct PushLink {
    /// "Type|value" of each end.
    from: String,
    to: String,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    datetime_utc: String,
}

#[derive(Deserialize)]
struct PushFile {
    #[serde(default)]
    tool: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    nodes: Vec<PushNode>,
    #[serde(default)]
    links: Vec<PushLink>,
}

/// Mnemosyne JSON (the `mnemo push` format) into a batch. `tool` is used when the
/// file names none.
pub fn from_push_json(text: &str, tool: &str, detail: &str) -> Result<Batch, String> {
    let p: PushFile = serde_json::from_str(text).map_err(|e| format!("Not Mnemosyne JSON: {e}"))?;
    let tool = if !p.tool.is_empty() { p.tool.clone() } else if !tool.is_empty() { tool.into() } else { "push".into() };
    let mut b = Batch::new(&tool, if p.detail.is_empty() { detail } else { &p.detail });
    for n in &p.nodes {
        let k = b.ent(&n.kind, &n.value);
        if !n.label.is_empty() {
            b.label(&k, &n.label);
        }
        for (a, v) in &n.attrs {
            b.attr(&k, a, &v.as_str().map(String::from).unwrap_or_else(|| v.to_string()));
        }
    }
    for l in &p.links {
        for end in [&l.from, &l.to] {
            let (t, v) = end.split_once('|').ok_or_else(|| format!("Link end \"{end}\" must be Type|value"))?;
            b.ent(t, v);
        }
        let (fk, tk) = (norm(&l.from), norm(&l.to));
        b.link(&fk, &tk, if l.kind.is_empty() { "Relationship" } else { &l.kind }, &l.label);
        if let Some(x) = b.links.last_mut() {
            if x.src == fk && x.dst == tk && x.datetime_utc.is_empty() {
                x.datetime_utc = l.datetime_utc.clone();
            }
        }
    }
    b.notes.push(format!("{} nodes, {} links in {detail}", b.entities.len(), b.links.len()));
    Ok(b)
}

/// A page screenshot sent by the browser extension along with its findings.
#[derive(Deserialize, Debug)]
pub struct Evidence {
    /// File name inside imports/.evidence/.
    pub file: String,
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub captured_utc: String,
    /// Node the page was read for: the screenshot is pinned to it.
    #[serde(default)]
    pub pin: Option<i64>,
}

pub fn evidence_of(text: &str) -> Option<Evidence> {
    #[derive(Deserialize)]
    struct W {
        evidence: Option<Evidence>,
    }
    let ev = serde_json::from_str::<W>(text).ok()?.evidence?;
    // A plain file name in .evidence/, nothing else.
    let ok = !ev.file.is_empty() && ev.file.ends_with(".png") && !ev.file.contains(['/', '\\']) && !ev.file.starts_with('.');
    ok.then_some(ev)
}

/// Read one dropped file. `name` is its file name (some tools put the target in it).
pub fn parse(name: &str, text: &str) -> Result<Batch, String> {
    // Pushed files are named <time>-<tool>-<original name>.
    let pushed = name.len() > 9 && name[..8].chars().all(|c| c.is_ascii_digit()) && name.as_bytes()[8] == b'-';
    let tool_from_name = if pushed { name.split('-').nth(2).unwrap_or("") } else { "" };
    let tool_from_name = if tool_from_name == "push" { "" } else { tool_from_name };
    let detail = format!("imports/{name}");
    let trimmed = text.trim_start();
    let first = text.lines().next().unwrap_or("").trim().trim_start_matches('\u{feff}');

    // Mnemosyne JSON
    if trimmed.starts_with('{') && (text.contains("\"nodes\"") || text.contains("\"links\"")) {
        if let Ok(b) = from_push_json(text, tool_from_name, &detail) {
            return Ok(b);
        }
    }

    // Constellation CSV (as exported here or by tools/sf2constellation)
    if first.starts_with("source,source_type,target,target_type") {
        let mut b = Batch::new(if tool_from_name.is_empty() { "constellation csv" } else { tool_from_name }, &detail);
        let mut r = csv::Reader::from_reader(text.as_bytes());
        let h = r.headers().map_err(|e| e.to_string())?.clone();
        let col = |n: &str| h.iter().position(|x| x == n);
        let (rel, when, tx, mst, mtt) = (col("relation"), col("datetime_utc"), col("transaction_type"), col("mnemosyne_source_type"), col("mnemosyne_target_type"));
        for row in r.records() {
            let row = row.map_err(|e| e.to_string())?;
            let g = |i: Option<usize>| i.and_then(|i| row.get(i)).unwrap_or("").to_string();
            let (sv, st, tv, tt) = (g(Some(0)), g(Some(1)), g(Some(2)), g(Some(3)));
            if sv.is_empty() {
                continue;
            }
            let sk = { let m = g(mst); if m.is_empty() { from_constellation_type(&st, &sv).to_string() } else { m } };
            let s = b.ent(&sk, &sv);
            if tv.is_empty() {
                continue;
            }
            let tk = { let m = g(mtt); if m.is_empty() { from_constellation_type(&tt, &tv).to_string() } else { m } };
            let t = b.ent(&tk, &tv);
            let txk = g(tx);
            b.link(&s, &t, if txk.is_empty() { "Relationship" } else { &txk }, &g(rel));
            let w = g(when);
            if let Some(x) = b.links.last_mut() {
                if x.datetime_utc.is_empty() {
                    x.datetime_utc = w;
                }
            }
        }
        return Ok(b);
    }

    // Sherlock CSV
    if first.starts_with("username,name,url_main,url_user,exists") {
        let user = text.lines().nth(1).and_then(|l| l.split(',').next()).unwrap_or("").to_string();
        let mut b = Batch::new("sherlock", &detail);
        adapters::parse_sherlock(&mut b, &user, text)?;
        return Ok(b);
    }

    // Holehe CSV: holehe_<time>_<email>_results.csv
    if first.starts_with("name,domain,method,frequent_rate_limit") {
        let email = name.splitn(3, '_').nth(2).and_then(|r| r.strip_suffix("_results.csv")).unwrap_or("").to_string();
        if email.is_empty() {
            return Err("A Holehe file needs its original name (holehe_<time>_<email>_results.csv)".into());
        }
        let mut b = Batch::new("holehe", &detail);
        adapters::parse_holehe(&mut b, &email, text)?;
        return Ok(b);
    }

    // SpiderFoot JSON
    if text.contains("{\"generated\"") {
        let root = text
            .lines()
            .find_map(|l| l.find("{\"generated\"").and_then(|s| serde_json::from_str::<serde_json::Value>(l[s..].trim_end_matches([',', ']'])).ok()))
            .and_then(|v| v["source"].as_str().map(String::from))
            .unwrap_or_default();
        let mut b = Batch::new("spiderfoot", &detail);
        adapters::parse_spiderfoot(&mut b, adapters::sf_guess(&root), &root, text);
        return Ok(b);
    }

    // Maigret simple JSON: {"Site": {"url_user": …, "status": {…}}, …}
    if trimmed.starts_with('{') {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
            let user = v.as_object().and_then(|m| m.values().find_map(|s| s["username"].as_str().or(s["status"]["username"].as_str()))).map(String::from);
            if let Some(user) = user {
                let mut b = Batch::new("maigret", &detail);
                adapters::parse_maigret(&mut b, &user, text)?;
                return Ok(b);
            }
        }
    }

    // Anything else: pick out what looks like an indicator.
    let b = extract_text(text, if tool_from_name.is_empty() { "import" } else { tool_from_name }, &detail);
    if b.entities.is_empty() {
        return Err("Nothing recognisable in this file".into());
    }
    Ok(b)
}

fn norm(end: &str) -> String {
    let (t, v) = end.split_once('|').unwrap_or(("Other", end));
    key(t, v.trim().trim_end_matches('.'))
}

/// Oldest waiting file in `<case>/imports/`, if any.
pub fn next_file(case_dir: &Path) -> Option<PathBuf> {
    let dir = case_dir.join("imports");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            !n.starts_with('.') && !n.ends_with(".part") && !n.ends_with('~')
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    // Skip a file still being written (changed in the last second).
    files.into_iter().map(|(_, p)| p).find(|p| {
        std::fs::metadata(p).and_then(|m| m.modified()).map(|t| t.elapsed().map(|e| e.as_millis() > 1000).unwrap_or(true)).unwrap_or(false)
    })
}

/// Move a handled file out of the way: `done/` or `failed/` (with `<name>.why.txt`).
pub fn file_away(path: &Path, error: Option<&str>) -> Result<(), String> {
    let parent = path.parent().ok_or("bad path")?;
    let sub = parent.join(if error.is_some() { "failed" } else { "done" });
    std::fs::create_dir_all(&sub).map_err(|e| e.to_string())?;
    let name = path.file_name().ok_or("bad path")?;
    let mut dest = sub.join(name);
    if dest.exists() {
        dest = sub.join(format!("{}-{}", chrono::Utc::now().format("%H%M%S"), name.to_string_lossy()));
    }
    std::fs::rename(path, &dest).map_err(|e| e.to_string())?;
    if let Some(why) = error {
        std::fs::write(sub.join(format!("{}.why.txt", dest.file_name().unwrap_or(name).to_string_lossy())), why).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// mnemo push
// ---------------------------------------------------------------------------

pub const PUSH_HELP: &str = "\
mnemo push: send data to a Mnemosyne case. It shows up in the app's review window.

  mnemo push FILE...                  tool output, CSV or JSON (format is detected)
  some-command | mnemo push -         text on stdin: indicators are picked out
  mnemo push TYPE VALUE [VALUE...]    nodes by hand, e.g.  mnemo push Domain example.org

Options:
  --case SLUG         case to send to (default: the case open in the app last)
  --from NAME         name of the tool or script, kept as the source
  --link-to TYPE|VALUE  link every pushed node to this node (with TYPE VALUE)
  --as LABEL          label of those links (default: related to)

Types: Domain Host IP Netblock ASN URL Email Username Account Person Organisation
       Phone Wallet Hash Location Document Other

JSON for scripts:
  {\"tool\": \"my script\", \"nodes\": [{\"type\": \"Domain\", \"value\": \"example.org\",
    \"attrs\": {\"registrar\": \"…\"}}], \"links\": [{\"from\": \"Domain|example.org\",
    \"to\": \"IP|192.0.2.1\", \"label\": \"resolves to\"}]}
";

fn safe(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '_' }).take(40).collect();
    if s.is_empty() { "push".into() } else { s }
}

/// Run `mnemo push …`. Returns the process exit code.
pub fn push(root: &Path, args: &[String]) -> i32 {
    match push_inner(root, args) {
        Ok(msg) => {
            println!("{msg}");
            0
        }
        Err(e) => {
            eprintln!("mnemo push: {e}");
            if e.contains("Usage") || e.contains("Nothing to push") {
                eprintln!("\n{PUSH_HELP}");
            }
            2
        }
    }
}

fn push_inner(root: &Path, args: &[String]) -> Result<String, String> {
    let (mut case, mut from, mut link_to, mut link_as) = (None::<String>, None::<String>, None::<String>, "related to".to_string());
    let mut rest = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |n: &str| it.next().cloned().ok_or(format!("{n} needs a value"));
        match a.as_str() {
            "-h" | "--help" => return Ok(PUSH_HELP.to_string()),
            "--case" => case = Some(val("--case")?),
            "--from" => from = Some(val("--from")?),
            "--link-to" => link_to = Some(val("--link-to")?),
            "--as" => link_as = val("--as")?,
            _ => rest.push(a.clone()),
        }
    }
    if rest.is_empty() {
        return Err("Nothing to push".into());
    }
    let slug = match case {
        Some(c) => c,
        None => std::fs::read_to_string(root.join(".current-case")).map(|s| s.trim().to_string()).map_err(|_| {
            "No case given and none opened in the app yet: use --case SLUG".to_string()
        })?,
    };
    let Some(case_dir) = crate::lock::case_dir(root, &slug) else {
        if crate::lock::locked_file(root, &slug).exists() {
            return Err(format!("\"{slug}\" is locked: open it in Mnemosyne first"));
        }
        return Err(format!("No case named \"{slug}\" in {}", root.display()));
    };
    let inbox = case_dir.join("imports");
    std::fs::create_dir_all(&inbox).map_err(|e| e.to_string())?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S%3f").to_string();
    let tool = from.clone().unwrap_or_default();
    // Write to .part first, then rename: the app never reads a half-written file.
    let put = |name: String, bytes: &[u8]| -> Result<PathBuf, String> {
        let dest = inbox.join(&name);
        let part = inbox.join(format!("{name}.part"));
        std::fs::write(&part, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&part, &dest).map_err(|e| e.to_string())?;
        Ok(dest)
    };

    let types = crate::adapters::KINDS;
    let mut written = vec![];
    if let Some(t) = types.iter().find(|t| t.eq_ignore_ascii_case(&rest[0])) {
        if rest.len() < 2 {
            return Err(format!("Usage: mnemo push {t} VALUE"));
        }
        let mut nodes: Vec<serde_json::Value> = rest[1..].iter().map(|v| serde_json::json!({"type": t, "value": v})).collect();
        let mut links = vec![];
        if let Some(lt) = &link_to {
            let (lt_t, lt_v) = lt.split_once('|').ok_or("--link-to must be TYPE|VALUE, e.g. Domain|example.org")?;
            nodes.push(serde_json::json!({"type": lt_t, "value": lt_v}));
            for v in &rest[1..] {
                links.push(serde_json::json!({"from": lt, "to": format!("{t}|{v}"), "label": link_as}));
            }
        }
        let doc = serde_json::json!({"tool": if tool.is_empty() { "mnemo push" } else { &tool }, "detail": format!("mnemo push {}", rest.join(" ")), "nodes": nodes, "links": links});
        written.push(put(format!("{stamp}-{}.mnemo.json", safe(&tool)), doc.to_string().as_bytes())?);
    } else {
        if link_to.is_some() {
            return Err("--link-to works with TYPE VALUE pushes only".into());
        }
        for f in &rest {
            let (bytes, base) = if f == "-" {
                let mut buf = vec![];
                std::io::Read::read_to_end(&mut std::io::stdin(), &mut buf).map_err(|e| e.to_string())?;
                (buf, "stdin.txt".to_string())
            } else {
                let p = Path::new(f);
                let b = std::fs::read(p).map_err(|e| format!("{f}: {e}"))?;
                (b, p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into()))
            };
            if bytes.is_empty() {
                return Err(format!("{f} is empty"));
            }
            // Keep the original name (Holehe puts the email in it); prefix time and tool.
            let name = format!("{stamp}-{}-{base}", safe(if tool.is_empty() { "push" } else { &tool }));
            written.push(put(name, &bytes)?);
        }
    }
    Ok(format!(
        "Sent {} to case \"{slug}\". Open Mnemosyne to review it.",
        written.iter().map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_string()).collect::<Vec<_>>().join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(b: &Batch) -> Vec<String> {
        b.entities.iter().map(|e| format!("{}|{}", e.kind, e.value)).collect()
    }

    #[test]
    fn recognises_formats() {
        let j = r#"{"tool":"my script","nodes":[{"type":"Domain","value":"example.org","attrs":{"n":1}}],
                    "links":[{"from":"Domain|example.org","to":"IP|192.0.2.1","label":"resolves to"}]}"#;
        let b = parse("x.mnemo.json", j).unwrap();
        assert_eq!(b.tool, "my script");
        assert_eq!(kinds(&b), vec!["Domain|example.org", "IP|192.0.2.1"]);
        assert_eq!(b.entities[0].attrs["n"], "1");
        assert_eq!(b.links.len(), 1);

        let c = "source,source_type,target,target_type,transaction_type,relation,spiderfoot_type,module,datetime_utc\n\
                 pardus.org.tr,Host Name,193.140.1.1,IP Address,Network,resolves to,IP Address,sfp_dns,2026-12-01 10:00:00\n";
        let b = parse("constellation-pardus-infra.csv", c).unwrap();
        assert_eq!(kinds(&b), vec!["Domain|pardus.org.tr", "IP|193.140.1.1"]);
        assert_eq!(b.links[0].datetime_utc, "2026-12-01 10:00:00");

        let s = include_str!("../tests/fixtures/sherlock_alice.csv");
        assert_eq!(parse("20261228-push-alice.csv", s).unwrap().tool, "sherlock");
        let h = include_str!("../tests/fixtures/holehe_1798000000_alice@example.org_results.csv");
        let b = parse("20261228-push-holehe_1798000000_alice@example.org_results.csv".split_once("-push-").unwrap().1, h).unwrap();
        assert!(kinds(&b).contains(&"Email|alice@example.org".to_string()));
        let m = include_str!("../tests/fixtures/report_alice_simple.json");
        assert!(kinds(&parse("report_alice_simple.json", m).unwrap()).contains(&"Username|alice".to_string()));
        let f = include_str!("../tests/fixtures/spiderfoot_example.json");
        assert_eq!(parse("sf.json", f).unwrap().tool, "spiderfoot");
        let t = parse("notes.txt", "seen on evil.example.com and 198.51.100.7").unwrap();
        assert_eq!(t.entities.len(), 2);
        assert!(parse("empty.txt", "nothing here").is_err());
    }

    #[test]
    fn push_writes_to_inbox() {
        let t = tempfile::tempdir().unwrap();
        let c = crate::db::Case::create(t.path(), "Push Case").unwrap();
        std::fs::write(t.path().join(".current-case"), &c.slug).unwrap();
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(push(t.path(), &a(&["domain", "example.org", "example.net", "--from", "my script", "--link-to", "IP|192.0.2.1", "--as", "hosts"])), 0);
        let f = std::fs::read_dir(c.dir.join("imports")).unwrap().next().unwrap().unwrap().path();
        let b = parse(&f.file_name().unwrap().to_string_lossy(), &std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(b.tool, "my script");
        assert_eq!(b.entities.len(), 3);
        assert_eq!(b.links.iter().filter(|l| l.label == "hosts").count(), 2);
        assert_eq!(push(t.path(), &a(&["--case", "nope", "Domain", "x.org"])), 2);
        file_away(&f, None).unwrap();
        assert!(c.dir.join("imports/done").join(f.file_name().unwrap()).exists());
        assert!(next_file(&c.dir).is_none());
    }
}
