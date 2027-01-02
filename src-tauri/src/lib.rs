mod db;
mod adapters;
mod import;
mod runner;
mod export;
mod inbox;
mod custom;
mod undo;
mod capture;
mod geo;
mod platform;
mod library;
mod browser;
mod keys;
mod bridge;
mod extension;
mod visits;
mod report;
mod lock;

use db::{Card, Case, CaseInfo, Entity, EntityInput, Graph, Link, LinkInput, Position, Res, Source};
use std::path::PathBuf;
use import::{Batch, ImportResult};
use runner::{Procs, RunStarted};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, State};

#[derive(Default)]
struct AppState {
    case: Mutex<Option<Case>>,
    /// Set while the open case is a locked one (its file and passphrase).
    lock: Mutex<Option<OpenLock>>,
    procs: Arc<Procs>,
    /// The node a web capture is for, while its window is open.
    capture: Mutex<Option<i64>>,
}

/// Where cases live: MNEMOSYNE_ROOT, else the folder named in
/// ~/.config/mnemosyne/root (one line, `~/` allowed), else ~/Mnemosyne.
fn root() -> PathBuf {
    if let Ok(r) = std::env::var("MNEMOSYNE_ROOT") {
        return PathBuf::from(r);
    }
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let cfg = dirs::config_dir().map(|d| d.join("mnemosyne").join("root"));
    if let Some(line) = cfg.and_then(|f| std::fs::read_to_string(f).ok()) {
        let line = line.trim();
        if !line.is_empty() {
            return match line.strip_prefix("~/") {
                Some(rest) => home.join(rest),
                None => PathBuf::from(line),
            };
        }
    }
    home.join("Mnemosyne")
}

/// `mnemo push …` (or `mnemosyne push …`): write into a case's imports/ folder and exit.
/// Run as the browser extension's native messaging host?
pub fn host_call(args: &[String]) -> bool {
    bridge::is_host_call(args)
}

pub fn host_cli() -> i32 {
    bridge::serve(&root())
}

pub fn push_cli(args: &[String]) -> i32 {
    inbox::push(&root(), args)
}

/// Remember the open case, so `mnemo push` without --case sends there.
fn mark_current(c: &Case) {
    let _ = std::fs::write(root().join(".current-case"), &c.slug);
}

/// Let the window show photos from this case folder, wherever it lives.
fn allow_assets(app: &AppHandle, c: &Case) -> Res<()> {
    app.asset_protocol_scope()
        .allow_directory(&c.dir, true)
        .map_err(|e| e.to_string())
}

fn with_case<T>(s: &State<AppState>, f: impl FnOnce(&Case) -> Res<T>) -> Res<T> {
    let g = s.case.lock().map_err(|e| e.to_string())?;
    match g.as_ref() {
        Some(c) => f(c),
        None => Err("Open a case first".into()),
    }
}

/// Like `with_case`, as one undo step named `label`.
fn with_step<T>(s: &State<AppState>, label: &str, f: impl FnOnce(&Case) -> Res<T>) -> Res<T> {
    with_case(s, |c| {
        c.step(label)?;
        f(c)
    })
}

struct OpenLock {
    file: PathBuf,
    pass: age::secrecy::SecretString,
    /// Files as they were at the last save.
    sig: u64,
}

/// Write the open locked case to its encrypted file if anything changed. `force` saves anyway.
fn save_locked(c: &Case, l: &mut OpenLock, force: bool) -> Res<bool> {
    let _ = c.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)");
    let sig = lock::signature(&c.dir);
    if sig == l.sig && !force {
        return Ok(false);
    }
    lock::pack(&c.dir, &l.file, &l.pass)?;
    l.sig = sig;
    Ok(true)
}

/// Close the open case. A locked one is saved, then its working folder is removed.
fn close_case(s: &AppState) -> Res<()> {
    let mut g = s.case.lock().map_err(|e| e.to_string())?;
    let mut lg = s.lock.lock().map_err(|e| e.to_string())?;
    if let (Some(c), Some(l)) = (g.as_ref(), lg.as_mut()) {
        save_locked(c, l, false)?;
        let dir = c.dir.clone();
        *g = None;
        *lg = None;
        std::fs::remove_dir_all(&dir).map_err(|e| format!("Saved, but the working folder stayed: {e}"))?;
    }
    *g = None;
    *lg = None;
    Ok(())
}

fn info_of(c: &Case, locked: bool, note: &str) -> Res<CaseInfo> {
    let mut i = c.info()?;
    i.locked = locked;
    i.note = note.into();
    Ok(i)
}

#[tauri::command]
fn cases_root() -> String {
    root().to_string_lossy().to_string()
}

/// Case to open at start: `--case <slug>` or MNEMOSYNE_CASE.
#[tauri::command]
fn case_initial() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == "--case")
        .and_then(|i| args.get(i + 1).cloned())
        .or_else(|| std::env::var("MNEMOSYNE_CASE").ok())
}

#[tauri::command]
fn cases_list() -> Res<Vec<CaseInfo>> {
    let r = root();
    let mut v = db::list_cases(&r)?;
    for slug in lock::list_locked(&r) {
        if v.iter().any(|c| c.slug == slug) {
            continue;
        }
        // The title is inside the encrypted file: only the file name shows.
        v.push(CaseInfo { title: slug.clone(), slug, question: String::new(), dir: String::new(), locked: true, note: String::new() });
    }
    v.sort_by(|a, b| a.slug.cmp(&b.slug));
    Ok(v)
}

#[tauri::command]
fn case_create(app: AppHandle, s: State<AppState>, title: String) -> Res<CaseInfo> {
    if lock::locked_file(&root(), &db::slugify(&title)).exists() {
        return Err(format!("A locked case named \"{}\" already exists", db::slugify(&title)));
    }
    close_case(&s)?;
    let c = Case::create(&root(), &title)?;
    allow_assets(&app, &c)?;
    mark_current(&c);
    let info = c.info()?;
    *s.case.lock().map_err(|e| e.to_string())? = Some(c);
    Ok(info)
}

#[tauri::command]
fn case_open(app: AppHandle, s: State<AppState>, slug: String, passphrase: Option<String>) -> Res<CaseInfo> {
    if slug.is_empty() || slug.contains(['/', '\\']) || slug.starts_with('.') {
        return Err(format!("No case named \"{slug}\""));
    }
    let file = lock::locked_file(&root(), &slug);
    if file.exists() {
        // The answer the window looks for to ask the passphrase.
        let pass = lock::secret(passphrase.filter(|p| !p.is_empty()).ok_or("PASSPHRASE")?);
        lock::check(&file, &pass)?;
        close_case(&s)?;
        let work = lock::work_dir(&slug);
        // A working folder left behind is newer than the file: keep it and save it now.
        let recovered = work.join("mnemosyne.db").exists();
        if !recovered {
            lock::unpack(&file, &pass, &work)?;
        }
        let c = Case::open(&work)?;
        allow_assets(&app, &c)?;
        mark_current(&c);
        let mut l = OpenLock { file, pass, sig: lock::signature(&c.dir) };
        if recovered {
            save_locked(&c, &mut l, true)?;
        }
        let info = info_of(&c, true, if recovered { "Recovered the changes that were not saved when Mnemosyne last stopped" } else { "" })?;
        *s.case.lock().map_err(|e| e.to_string())? = Some(c);
        *s.lock.lock().map_err(|e| e.to_string())? = Some(l);
        return Ok(info);
    }
    let dir = root().join(&slug);
    if !dir.join("mnemosyne.db").exists() {
        return Err(format!("No case named \"{slug}\""));
    }
    close_case(&s)?;
    let c = Case::open(&dir)?;
    allow_assets(&app, &c)?;
    mark_current(&c);
    let info = c.info()?;
    *s.case.lock().map_err(|e| e.to_string())? = Some(c);
    Ok(info)
}

/// Turn the open (plain) case into a locked one. The plain folder is removed only after the
/// encrypted file has been opened again and holds the case.
#[tauri::command]
fn case_lock(app: AppHandle, s: State<AppState>, passphrase: String) -> Res<CaseInfo> {
    if passphrase.chars().count() < lock::MIN_PASS {
        return Err(format!("Use at least {} characters: a short sentence is good", lock::MIN_PASS));
    }
    let pass = lock::secret(passphrase);
    let mut g = s.case.lock().map_err(|e| e.to_string())?;
    let mut lg = s.lock.lock().map_err(|e| e.to_string())?;
    if lg.is_some() {
        return Err("This case is locked already".into());
    }
    let c = g.take().ok_or("Open a case first")?;
    let _ = c.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)");
    let (dir, slug) = (c.dir.clone(), c.slug.clone());
    drop(c);
    let file = lock::locked_file(&root(), &slug);
    let work = lock::work_dir(&slug);
    let made = lock::pack(&dir, &file, &pass).and_then(|_| lock::unpack(&file, &pass, &work)).and_then(|_| Case::open(&work));
    let c = match made {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_file(&file);
            let _ = std::fs::remove_dir_all(&work);
            *g = Some(Case::open(&dir)?);
            return Err(format!("Not locked: {e}"));
        }
    };
    std::fs::remove_dir_all(&dir).map_err(|e| format!("Locked, but the plain folder could not be removed ({e}): remove {} yourself", dir.display()))?;
    allow_assets(&app, &c)?;
    let info = info_of(&c, true, "")?;
    *lg = Some(OpenLock { file, pass, sig: lock::signature(&c.dir) });
    *g = Some(c);
    Ok(info)
}

/// Make the open locked case a plain folder again (asks the passphrase once more).
#[tauri::command]
fn case_unlock(app: AppHandle, s: State<AppState>, passphrase: String) -> Res<CaseInfo> {
    let mut g = s.case.lock().map_err(|e| e.to_string())?;
    let mut lg = s.lock.lock().map_err(|e| e.to_string())?;
    let (Some(c), Some(l)) = (g.as_ref(), lg.as_mut()) else { return Err("This case is not locked".into()) };
    lock::check(&l.file, &lock::secret(passphrase))?;
    save_locked(c, l, false)?;
    let dest = root().join(&c.slug);
    let (work, file) = (c.dir.clone(), l.file.clone());
    *g = None; // close the database before its folder is copied
    if let Err(e) = lock::unlock_into(&work, &file, &dest) {
        // Still locked (with the same passphrase): open it again from the working folder.
        *g = Some(Case::open(&work)?);
        return Err(e);
    }
    *lg = None;
    let plain = Case::open(&dest)?;
    allow_assets(&app, &plain)?;
    let info = plain.info()?;
    *g = Some(plain);
    Ok(info)
}

/// The third-party licence list built into the app (scripts/licenses.mjs writes it at build time).
#[tauri::command]
fn third_party_licenses(app: AppHandle) -> Res<String> {
    app.asset_resolver()
        .get("third-party-licenses.txt".into())
        .map(|a| String::from_utf8_lossy(&a.bytes).into_owned())
        .ok_or_else(|| "This copy was built without the list (run npm run build)".into())
}

/// Save the open locked case now (the window calls this before it closes, too).
#[tauri::command]
fn case_save(s: State<AppState>) -> Res<bool> {
    let g = s.case.lock().map_err(|e| e.to_string())?;
    let mut lg = s.lock.lock().map_err(|e| e.to_string())?;
    match (g.as_ref(), lg.as_mut()) {
        (Some(c), Some(l)) => save_locked(c, l, false),
        _ => Ok(false),
    }
}

#[tauri::command]
fn case_update(s: State<AppState>, title: String, question: String) -> Res<CaseInfo> {
    with_step(&s, "Edit case", |c| {
        c.set_meta("title", &title)?;
        c.set_meta("question", &question)?;
        c.info()
    })
}

#[derive(serde::Serialize)]
struct AppInfo {
    version: &'static str,
    os: &'static str,
    homepage: &'static str,
    capture: bool,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo { version: env!("CARGO_PKG_VERSION"), os: platform::os_name(), homepage: env!("CARGO_PKG_REPOSITORY"), capture: cfg!(target_os = "linux") }
}

/// Open the project's pages (releases, README) in the browser. Nothing else.
#[tauri::command]
fn open_url(url: String) -> Res<()> {
    let home = env!("CARGO_PKG_REPOSITORY");
    if !(url == home || url.starts_with(&format!("{home}/")) || library::is_homepage(&url) || keys::is_get_url(&url)) {
        return Err("Only the project's own pages and the library's tool pages open from here".into());
    }
    platform::open_url(&url)
}

#[derive(serde::Serialize)]
struct UpdateInfo {
    current: String,
    latest: String,
    url: String,
    newer: bool,
    /// Installed from a release package that can update itself (AppImage, Windows installer,
    /// macOS app). A copy built from source (install.sh) cannot.
    installable: bool,
}

fn self_updating() -> bool {
    let exe = std::env::current_exe().unwrap_or_default();
    let from_source = exe.components().any(|c| c.as_os_str() == "target") || exe.starts_with(dirs::home_dir().unwrap_or_default().join(".local"));
    if cfg!(target_os = "linux") {
        std::env::var_os("APPIMAGE").is_some()
    } else {
        !from_source
    }
}

/// Download the newer release, check its signature (the public key is in tauri.conf.json;
/// the private one never leaves the release workflow), install it and start it.
#[tauri::command]
async fn update_install(app: AppHandle) -> Res<()> {
    use tauri_plugin_updater::UpdaterExt;
    if !self_updating() {
        return Err("This copy was built from source: download the new version or run install.sh again".into());
    }
    let up = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?.ok_or("No newer version")?;
    up.download_and_install(|_, _| {}, || {}).await.map_err(|e| format!("Update failed: {e}"))?;
    app.restart()
}

/// Ask GitHub for the newest published release. Only runs when the user asks.
#[tauri::command]
async fn update_check() -> Res<UpdateInfo> {
    tauri::async_runtime::spawn_blocking(|| {
        let api = "https://api.github.com/repos/ozqurba/mnemosyne/releases/latest";
        let curl = platform::which("curl").ok_or("curl is needed to check for updates")?;
        let out = platform::quiet(curl)
            .args(["-s", "--max-time", "20", "-w", "\n%{http_code}", "-H", "Accept: application/vnd.github+json", "-A", "mnemosyne-update-check", api])
            .output()
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&out.stdout);
        let (body, code) = text.rsplit_once('\n').unwrap_or((&text, ""));
        let current = env!("CARGO_PKG_VERSION").to_string();
        match code.trim() {
            "200" => {}
            "404" => return Ok(UpdateInfo { current, latest: String::new(), url: String::new(), newer: false, installable: self_updating() }),
            "" | "000" => return Err("Could not reach api.github.com".into()),
            c => return Err(format!("GitHub answered {c}; try again later")),
        }
        let j: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
        let latest = j["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
        let url = j["html_url"].as_str().unwrap_or("").to_string();
        let newer = version_newer(&latest, &current);
        Ok(UpdateInfo { current, latest, url, newer, installable: self_updating() })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// "0.10.0" is newer than "0.9.3"; anything after a "-" (pre-release) is ignored.
fn version_newer(a: &str, b: &str) -> bool {
    let p = |v: &str| v.split('-').next().unwrap_or("").split('.').map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (mut x, mut y) = (p(a), p(b));
    let n = x.len().max(y.len());
    x.resize(n, 0);
    y.resize(n, 0);
    x > y
}

#[tauri::command]
fn graph_get(s: State<AppState>) -> Res<Graph> {
    with_case(&s, |c| c.graph())
}

#[derive(serde::Serialize)]
struct PhotoPlace {
    card: i64,
    lat: f64,
    lon: f64,
}

/// Address search on OpenStreetMap: only when the user presses Search online.
#[tauri::command]
async fn places_online(q: String) -> Res<Vec<geo::OnlinePlace>> {
    tauri::async_runtime::spawn_blocking(move || geo::search_online(&q)).await.map_err(|e| e.to_string())?
}

/// Photos whose EXIF data says where they were taken.
#[tauri::command]
fn photos_gps(s: State<AppState>) -> Res<Vec<PhotoPlace>> {
    let cards = with_case(&s, |c| c.graph())?.cards;
    Ok(cards
        .into_iter()
        .filter(|c| c.kind == "photo" && !c.path.is_empty())
        .filter_map(|c| geo::photo_gps_cached(&c.sha256, &c.path).map(|(lat, lon)| PhotoPlace { card: c.id, lat, lon }))
        .collect())
}

#[tauri::command]
fn entity_upsert(s: State<AppState>, entity: EntityInput) -> Res<Entity> {
    with_step(&s, if entity.id.is_some() { "Edit node" } else { "Add node" }, |c| c.upsert_entity(&entity, "manual"))
}

#[tauri::command]
fn entity_delete(s: State<AppState>, id: i64) -> Res<()> {
    with_step(&s, "Delete node", |c| c.delete_entity(id))
}

#[tauri::command]
fn entities_merge(s: State<AppState>, keep: i64, others: Vec<i64>) -> Res<Entity> {
    with_step(&s, "Merge nodes", |c| c.merge_entities(keep, &others))
}

#[tauri::command]
fn link_upsert(s: State<AppState>, link: LinkInput) -> Res<Link> {
    with_step(&s, if link.id.is_some() { "Edit link" } else { "Add link" }, |c| c.upsert_link(&link, "manual"))
}

#[tauri::command]
fn link_delete(s: State<AppState>, id: i64) -> Res<()> {
    with_step(&s, "Delete link", |c| c.delete_link(id))
}

#[tauri::command]
fn sources_get(s: State<AppState>, entity_id: Option<i64>, link_id: Option<i64>) -> Res<Vec<Source>> {
    with_case(&s, |c| c.sources(entity_id, link_id))
}

#[tauri::command]
fn positions_save(s: State<AppState>, positions: Vec<Position>, track: bool) -> Res<()> {
    if track {
        with_step(&s, "Move", |c| c.save_positions(&positions))
    } else {
        with_case(&s, |c| c.untracked(|| c.save_positions(&positions)))
    }
}

#[tauri::command]
fn undo(s: State<AppState>, redo: bool) -> Res<Option<String>> {
    with_case(&s, |c| {
        c.group.set(false);
        c.undo(redo)
    })
}

#[tauri::command]
fn undo_state(s: State<AppState>) -> Res<undo::UndoState> {
    with_case(&s, |c| c.undo_state())
}

/// Several actions in a row that undo as one (`label`), until `group_end`.
#[tauri::command]
fn group_begin(s: State<AppState>, label: String) -> Res<()> {
    with_case(&s, |c| {
        c.group.set(false);
        c.step(&label)?;
        c.group.set(true);
        Ok(())
    })
}

#[tauri::command]
fn group_end(s: State<AppState>) -> Res<()> {
    with_case(&s, |c| {
        c.group.set(false);
        Ok(())
    })
}

#[tauri::command]
fn note_add(s: State<AppState>, text: String) -> Res<Card> {
    with_step(&s, "Add note", |c| c.add_note(&text))
}

/// Raw body = image bytes; headers carry the file extension, source URL and how it arrived.
#[tauri::command]
fn photo_add(s: State<AppState>, request: tauri::ipc::Request<'_>) -> Res<Card> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("Expected raw image bytes".into());
    };
    let h = |k: &str| {
        request
            .headers()
            .get(k)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string()
    };
    let (ext, url, how) = (h("x-ext"), h("x-source-url"), h("x-how"));
    with_step(&s, "Add photo", |c| c.add_photo(bytes, &ext, &url, if how.is_empty() { "paste" } else { &how }))
}

/// Add a photo from a file on disk (drag and drop from the file manager).
#[tauri::command]
fn photo_add_path(s: State<AppState>, path: String) -> Res<Card> {
    let p = PathBuf::from(&path);
    let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
    let ext = p.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    with_step(&s, "Add photo", |c| c.add_photo(&bytes, &ext, "", &format!("file {}", p.display())))
}

/// Ctrl+V outside a text field. WebKitGTK sends no paste event there, so the
/// clipboard is read here: an image becomes a photo, text becomes a note.
#[tauri::command]
fn clipboard_paste(s: State<AppState>) -> Res<Card> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    if let Ok(img) = cb.get_image() {
        let png = encode_png(img.width as u32, img.height as u32, &img.bytes)?;
        return with_step(&s, "Add photo", |c| c.add_photo(&png, "png", "", "paste"));
    }
    match cb.get_text() {
        Ok(t) if !t.trim().is_empty() => with_step(&s, "Add note", |c| c.add_note(t.trim())),
        _ => Err("The clipboard has no image or text".into()),
    }
}

fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Res<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

#[tauri::command]
fn card_update(s: State<AppState>, id: i64, text: String, source_url: String) -> Res<Card> {
    with_step(&s, "Edit note", |c| c.update_card(id, &text, &source_url))
}

#[tauri::command]
fn card_delete(s: State<AppState>, id: i64) -> Res<()> {
    with_step(&s, "Remove from board", |c| c.delete_card(id))
}

#[tauri::command]
fn card_link(s: State<AppState>, card_id: i64, entity_id: i64, on: bool) -> Res<Card> {
    with_step(&s, if on { "Pin to node" } else { "Unpin" }, |c| c.link_card(card_id, entity_id, on))
}

// ---------------- import, terminal, tools ----------------

#[tauri::command]
fn tools_list() -> Vec<adapters::ToolInfo> {
    adapters::tools()
}

/// Find nodes in text (a terminal selection, pasted output) for the import preview.
#[tauri::command]
fn text_extract(s: State<AppState>, text: String, tool: String, detail: String) -> Res<Batch> {
    let mut b = import::extract_text(&text, &tool, &detail);
    with_case(&s, |c| c.annotate(&mut b))?;
    Ok(b)
}

#[tauri::command]
fn import_apply(s: State<AppState>, batch: Batch) -> Res<ImportResult> {
    with_step(&s, &format!("Import from {}", batch.tool), |c| c.import_batch(&batch))
}

#[tauri::command]
fn pty_open(app: AppHandle, s: State<AppState>, cols: u16, rows: u16) -> Res<u32> {
    let cwd = with_case(&s, |c| Ok(c.dir.clone()))
        .unwrap_or_else(|_| dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")));
    s.procs.pty_open(app, &cwd, cols.max(10), rows.max(3))
}

#[tauri::command]
fn pty_write(s: State<AppState>, id: u32, data: String) -> Res<()> {
    s.procs.pty_write(id, &data)
}

#[tauri::command]
fn pty_resize(s: State<AppState>, id: u32, cols: u16, rows: u16) -> Res<()> {
    s.procs.pty_resize(id, cols.max(10), rows.max(3))
}

#[tauri::command]
fn pty_close(s: State<AppState>, id: u32) -> Res<()> {
    s.procs.pty_close(id)
}

#[tauri::command]
fn tool_run(app: AppHandle, s: State<AppState>, tool: String, kind: String, value: String) -> Res<RunStarted> {
    let dir = with_case(&s, |c| Ok(c.dir.clone()))?;
    let h = app.clone();
    let annotate = move |b: &mut Batch| {
        let st = h.state::<AppState>();
        let g = st.case.lock();
        if let Ok(g) = g {
            if let Some(c) = g.as_ref() {
                let _ = c.annotate(b);
            }
        }
    };
    s.procs.run_tool(app, &dir, &tool, &kind, &value, annotate)
}

#[tauri::command]
fn run_cancel(s: State<AppState>, id: u32) -> Res<()> {
    s.procs.run_cancel(id)
}

/// Terminal copy and paste go through Rust: the webview clipboard API is not
/// reliable in WebKitGTK.
#[tauri::command]
fn clipboard_text() -> Res<String> {
    arboard::Clipboard::new().and_then(|mut c| c.get_text()).map_err(|e| e.to_string())
}

#[tauri::command]
fn clipboard_set_text(text: String) -> Res<()> {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).map_err(|e| e.to_string())
}

// ---------------- export and inbox ----------------

/// Write the tables and the Constellation CSV into a new exports/<time>/ folder.
#[tauri::command]
fn export_tables(s: State<AppState>, skip_people: bool) -> Res<String> {
    with_case(&s, |c| {
        let dir = export::new_dir(&c.dir)?;
        export::tables(c, &dir, skip_people)?;
        Ok(dir.to_string_lossy().to_string())
    })
}

/// Save a picture made in the window (PNG or SVG) into an export folder of this case.
#[tauri::command]
fn export_file(s: State<AppState>, request: tauri::ipc::Request<'_>) -> Res<String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("Expected raw bytes".into());
    };
    let h = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let (dir, name) = (h("x-dir"), h("x-name"));
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        return Err("Bad file name".into());
    }
    with_case(&s, |c| {
        let exports = c.dir.join("exports");
        let d = PathBuf::from(&dir);
        // Only inside this case's exports folder.
        let d = if dir.is_empty() { export::new_dir(&c.dir)? } else { d };
        let canon = d.canonicalize().map_err(|e| e.to_string())?;
        if !canon.starts_with(exports.canonicalize().map_err(|e| e.to_string())?) {
            return Err("Exports go inside the case's exports folder".into());
        }
        std::fs::write(canon.join(&name), bytes).map_err(|e| e.to_string())?;
        Ok(canon.to_string_lossy().to_string())
    })
}

/// A photo of this case as a data: URL. Pictures made from the graph need it: an
/// image from the asset protocol makes the canvas "insecure" to read back.
#[tauri::command]
fn photo_data_url(s: State<AppState>, path: String) -> Res<String> {
    use base64::Engine;
    with_case(&s, |c| {
        let canon = PathBuf::from(&path).canonicalize().map_err(|e| e.to_string())?;
        if !canon.starts_with(c.dir.canonicalize().map_err(|e| e.to_string())?) {
            return Err("Only photos of the open case".into());
        }
        let ext = canon.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let mime = match ext.as_str() {
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            "bmp" => "image/bmp",
            _ => "image/png",
        };
        let bytes = std::fs::read(&canon).map_err(|e| e.to_string())?;
        Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
    })
}

/// Open the node's web page in the capture window. Returns the address.
#[tauri::command]
fn capture_open(app: AppHandle, s: State<AppState>, entity_id: i64) -> Res<String> {
    let e = with_case(&s, |c| c.entity(entity_id))?;
    let url = capture::url_for(&e.kind, &e.value)?;
    capture::open(&app, &url)?;
    *s.capture.lock().map_err(|e| e.to_string())? = Some(entity_id);
    Ok(url)
}

#[tauri::command]
fn capture_cancel(app: AppHandle, s: State<AppState>) -> Res<()> {
    capture::close(&app);
    *s.capture.lock().map_err(|e| e.to_string())? = None;
    Ok(())
}

#[derive(serde::Serialize)]
struct Captured {
    card: Card,
    dir: String,
    archive_url: String,
    partial: bool,
}

/// Keep what the capture window shows: picture, HTML, address, time, hashes.
#[tauri::command]
async fn capture_take(app: AppHandle, s: State<'_, AppState>, lookup: bool, save: bool) -> Res<Captured> {
    let entity = s.capture.lock().map_err(|e| e.to_string())?.ok_or("No page is open for capture")?;
    let page = capture::grab(&app).await?;
    capture::close(&app);
    *s.capture.lock().map_err(|e| e.to_string())? = None;
    let url = page.url.clone();
    let archive = tauri::async_runtime::spawn_blocking(move || {
        let saved = if save { capture::archive_save(&url) } else { None };
        saved.or_else(|| if lookup { capture::archive_lookup(&url) } else { None }).unwrap_or_default()
    })
    .await
    .map_err(|e| e.to_string())?;
    let utc = db::now_utc();
    with_step(&s, "Capture page", |c| {
        let card = c.add_photo_full(&page.png, "png", &page.url, &archive, "web capture")?;
        let host = tauri::Url::parse(&page.url).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_else(|| "page".into());
        let safe: String = host.chars().map(|ch| if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' { ch } else { '_' }).take(60).collect();
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
        let rel = format!("captures/{stamp}-{safe}");
        let png_rel = std::path::Path::new(&card.path).strip_prefix(&c.dir).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| card.path.clone());
        capture::write_folder(&c.dir.join(&rel), &page, &png_rel, &archive, &utc)?;
        let mut text = format!("Web capture: {}\n{}\nHTML: {rel}/page.html", if page.title.is_empty() { "(no title)" } else { &page.title }, page.url);
        if !archive.is_empty() {
            text += &format!("\narchive.org: {archive}");
        }
        if page.partial {
            text += "\nOnly the visible part: the page was too long for one picture.";
        }
        c.update_card(card.id, &text, &page.url)?;
        let card = c.link_card(card.id, entity, true)?;
        Ok(Captured { card, dir: c.dir.join(&rel).to_string_lossy().to_string(), archive_url: archive, partial: page.partial })
    })
}

// Looking for browsers and writing the registry take a moment on Windows: off the window's
// thread, so the window does not freeze meanwhile.
#[tauri::command]
async fn extension_targets() -> Res<Vec<extension::Target>> {
    tauri::async_runtime::spawn_blocking(extension::targets).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn extension_setup(browser: String) -> Res<String> {
    tauri::async_runtime::spawn_blocking(move || extension::setup(&browser)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn extension_remove(browser: String) -> Res<()> {
    tauri::async_runtime::spawn_blocking(move || extension::remove(&browser)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn keys_list() -> Vec<keys::KeyInfo> {
    keys::list()
}

/// The value comes in, never goes back out.
#[tauri::command]
fn key_set(name: String, value: String) -> Res<()> {
    keys::set(&name, &value)
}

#[tauri::command]
fn key_remove(name: String) -> Res<()> {
    keys::remove(&name)
}

#[tauri::command]
async fn browsers_list() -> Res<Vec<browser::Browser>> {
    tauri::async_runtime::spawn_blocking(browser::list).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn open_link(url: String, browser: String, private: bool) -> Res<()> {
    browser::open(&url, &browser, private)
}

#[tauri::command]
fn library_list() -> Vec<library::LibTool> {
    library::list()
}

#[tauri::command]
fn library_add(file: String, replace: bool) -> Res<()> {
    library::add(&file, replace)
}

/// The user approved a tool file (as it is now).
#[tauri::command]
fn tool_trust(id: String) -> Res<()> {
    custom::trust(&id)
}

/// Open the folder for the user's own tools, made with a README on first use.
#[tauri::command]
fn tools_folder() -> Res<String> {
    let d = custom::dir().ok_or("no config folder")?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let readme = d.join("README.txt");
    if !readme.exists() {
        std::fs::write(&readme, custom::README).map_err(|e| e.to_string())?;
    }
    platform::open_folder(&d)?;
    Ok(d.to_string_lossy().to_string())
}

/// Open a folder of this case in the file manager.
#[tauri::command]
fn open_folder(s: State<AppState>, path: String) -> Res<()> {
    let p = PathBuf::from(&path);
    with_case(&s, |c| {
        let canon = p.canonicalize().map_err(|e| e.to_string())?;
        if !canon.starts_with(c.dir.canonicalize().map_err(|e| e.to_string())?) || !canon.is_dir() {
            return Err("Only folders of the open case".into());
        }
        platform::open_folder(&canon)
    })
}

#[derive(serde::Serialize)]
struct InboxItem {
    file: String,
    batch: Option<Batch>,
    error: Option<String>,
    /// A screenshot from the browser extension was added to the board.
    photo: bool,
}

/// Take the oldest file waiting in imports/, read it, and file it away.
/// The extension's screenshot of a page: kept as a photo card, pinned to the node.
fn browser_evidence(c: &Case, ev: &inbox::Evidence) -> Res<()> {
    let src = c.dir.join("imports").join(".evidence").join(&ev.file);
    let bytes = std::fs::read(&src).map_err(|e| e.to_string())?;
    c.step("Page from the browser")?;
    let card = c.add_photo_full(&bytes, "png", &ev.url, "", "browser extension")?;
    let text = format!(
        "Seen in the browser: {}\n{}\nCaptured {} (visible part of the page)",
        if ev.title.is_empty() { "(no title)" } else { &ev.title },
        ev.url,
        if ev.captured_utc.is_empty() { db::now_utc() } else { ev.captured_utc.clone() }
    );
    c.update_card(card.id, &text, &ev.url)?;
    if let Some(id) = ev.pin {
        let _ = c.link_card(card.id, id, true); // the node may have been deleted since
    }
    let done = c.dir.join("imports").join("done");
    std::fs::create_dir_all(&done).map_err(|e| e.to_string())?;
    let _ = std::fs::rename(&src, done.join(&ev.file));
    Ok(())
}

#[tauri::command]
fn inbox_take(s: State<AppState>) -> Res<Option<InboxItem>> {
    with_case(&s, |c| {
        let Some(path) = inbox::next_file(&c.dir) else { return Ok(None) };
        let file = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let parsed = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .map(|b| String::from_utf8_lossy(&b).to_string())
            .and_then(|t| inbox::parse(&file, &t));
        match parsed {
            Ok(mut b) => {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                // A page read with the extension is ticked off the visit list.
                if b.tool == "browser" {
                    if let Some(url) = b.detail.strip_prefix("browser extension: ") {
                        let _ = c.visit_done_url(url);
                    }
                }
                let photo = match inbox::evidence_of(&text) {
                    Some(ev) => browser_evidence(c, &ev).map_err(|e| b.notes.push(format!("Screenshot not kept: {e}"))).is_ok(),
                    None => false,
                };
                c.annotate(&mut b)?;
                inbox::file_away(&path, None)?;
                Ok(Some(InboxItem { file, batch: Some(b), error: None, photo }))
            }
            Err(e) => {
                inbox::file_away(&path, Some(&e))?;
                Ok(Some(InboxItem { file, batch: None, error: Some(e), photo: false }))
            }
        }
    })
}

// ---------- leads and the visit list (M18) ----------

#[tauri::command]
fn visits_list(s: State<AppState>) -> Res<Vec<visits::Visit>> {
    with_case(&s, |c| c.visits())
}

#[tauri::command]
fn visit_add(s: State<AppState>, urls: Vec<String>, entity_id: Option<i64>, reason: String) -> Res<usize> {
    with_case(&s, |c| {
        let mut n = 0;
        for u in &urls {
            c.visit_add(u, entity_id, &reason)?;
            n += 1;
        }
        Ok(n)
    })
}

#[tauri::command]
fn visit_set(s: State<AppState>, id: i64, state: String) -> Res<visits::Visit> {
    with_case(&s, |c| c.visit_set(id, &state))
}

#[tauri::command]
fn visit_delete(s: State<AppState>, id: i64) -> Res<()> {
    with_case(&s, |c| c.visit_delete(id))
}

/// Which tools already ran on which values in this case.
#[tauri::command]
fn runs_done(s: State<AppState>) -> Res<Vec<visits::RunRec>> {
    with_case(&s, |c| Ok(visits::runs_done(&c.dir)))
}

/// Leads the user put aside, kept with the case.
#[tauri::command]
fn leads_ignored(s: State<AppState>) -> Res<Vec<String>> {
    with_case(&s, |c| Ok(serde_json::from_str(&c.meta("leads_ignored")?).unwrap_or_default()))
}

#[tauri::command]
fn leads_ignore(s: State<AppState>, id: String, on: bool) -> Res<()> {
    with_step(&s, if on { "Put a lead aside" } else { "Bring a lead back" }, |c| {
        let mut v: Vec<String> = serde_json::from_str(&c.meta("leads_ignored")?).unwrap_or_default();
        v.retain(|x| x != &id);
        if on {
            v.push(id);
        }
        c.set_meta("leads_ignored", &serde_json::to_string(&v).map_err(|e| e.to_string())?)
    })
}

// ---------- case report (M19) ----------

#[tauri::command]
fn sources_all(s: State<AppState>) -> Res<Vec<Source>> {
    with_case(&s, report::all_sources)
}

/// The investigator's own summary at the top of the report, kept with the case.
#[tauri::command]
fn report_summary(s: State<AppState>, text: Option<String>) -> Res<String> {
    match text {
        Some(t) => with_case(&s, |c| c.untracked(|| c.set_meta("report_summary", &t)).map(|_| t)),
        None => with_case(&s, |c| c.meta("report_summary")),
    }
}

#[tauri::command]
fn report_write(s: State<AppState>, html: String, cards: Vec<i64>) -> Res<String> {
    with_case(&s, |c| report::write(c, &html, &cards).map(|p| p.to_string_lossy().to_string()))
}

/// Open a report with the system's program for HTML files (it loads nothing from the web).
#[tauri::command]
fn report_open(s: State<AppState>, path: String) -> Res<()> {
    with_case(&s, |c| platform::open_folder(&report::check_report(c, &path)?))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            cases_root, case_initial, cases_list, case_create, case_open, case_update, graph_get,
            entity_upsert, entity_delete, entities_merge, link_upsert, link_delete,
            sources_get, positions_save, note_add, photo_add, photo_add_path,
            card_update, card_delete, card_link, clipboard_paste,
            tools_list, text_extract, import_apply, pty_open, pty_write, pty_resize, pty_close,
            tool_run, run_cancel, clipboard_text, clipboard_set_text,
            export_tables, export_file, open_folder, inbox_take, photo_data_url, tool_trust, tools_folder, undo, undo_state, group_begin, group_end, capture_open, capture_cancel, capture_take, photos_gps, app_info, update_check, open_url, places_online, library_list, library_add, browsers_list, open_link, keys_list, key_set, key_remove, extension_targets, extension_setup, extension_remove,
            visits_list, visit_add, visit_set, visit_delete, runs_done, leads_ignored, leads_ignore,
            sources_all, report_summary, report_write, report_open, update_install,
            case_lock, case_unlock, case_save, third_party_licenses
        ])
        .setup(|app| {
            // A locked case is written to its encrypted file every minute when it changed.
            let h = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(60));
                let st = h.state::<AppState>();
                let (Ok(g), Ok(mut lg)) = (st.case.lock(), st.lock.lock()) else { continue };
                if let (Some(c), Some(l)) = (g.as_ref(), lg.as_mut()) {
                    if let Err(e) = save_locked(c, l, false) {
                        eprintln!("mnemosyne: could not save the locked case: {e}");
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::Destroyed = e {
                let st = w.state::<AppState>();
                st.procs.shutdown();
                if let Err(e) = close_case(&st) {
                    eprintln!("mnemosyne: {e}");
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Mnemosyne");
}

#[cfg(test)]
mod version_tests {
    #[test]
    fn newer() {
        assert!(super::version_newer("0.10.0", "0.9.3"));
        assert!(super::version_newer("1.0", "0.99.99"));
        assert!(!super::version_newer("0.1.0", "0.1.0"));
        assert!(!super::version_newer("0.1.0-rc1", "0.1.0"));
        assert!(!super::version_newer("", "0.1.0"));
    }
}
