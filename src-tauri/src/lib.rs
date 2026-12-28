mod db;
mod adapters;
mod import;
mod runner;

use db::{Card, Case, CaseInfo, Entity, EntityInput, Graph, Link, LinkInput, Position, Res, Source};
use std::path::PathBuf;
use import::{Batch, ImportResult};
use runner::{Procs, RunStarted};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, State};

#[derive(Default)]
struct AppState {
    case: Mutex<Option<Case>>,
    procs: Arc<Procs>,
}

/// Where cases live. MNEMOSYNE_ROOT wins; else ~/panopticon/evidence (git-ignored).
fn root() -> PathBuf {
    if let Ok(r) = std::env::var("MNEMOSYNE_ROOT") {
        return PathBuf::from(r);
    }
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let p = home.join("panopticon").join("evidence");
    if p.exists() { p } else { home.join("mnemosyne-cases") }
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
    db::list_cases(&root())
}

#[tauri::command]
fn case_create(app: AppHandle, s: State<AppState>, title: String) -> Res<CaseInfo> {
    let c = Case::create(&root(), &title)?;
    allow_assets(&app, &c)?;
    let info = c.info()?;
    *s.case.lock().map_err(|e| e.to_string())? = Some(c);
    Ok(info)
}

#[tauri::command]
fn case_open(app: AppHandle, s: State<AppState>, slug: String) -> Res<CaseInfo> {
    let dir = root().join(&slug);
    if slug.contains('/') || !dir.join("mnemosyne.db").exists() {
        return Err(format!("No case named \"{slug}\""));
    }
    let c = Case::open(&dir)?;
    allow_assets(&app, &c)?;
    let info = c.info()?;
    *s.case.lock().map_err(|e| e.to_string())? = Some(c);
    Ok(info)
}

#[tauri::command]
fn case_update(s: State<AppState>, title: String, question: String) -> Res<CaseInfo> {
    with_case(&s, |c| {
        c.set_meta("title", &title)?;
        c.set_meta("question", &question)?;
        c.info()
    })
}

#[tauri::command]
fn graph_get(s: State<AppState>) -> Res<Graph> {
    with_case(&s, |c| c.graph())
}

#[tauri::command]
fn entity_upsert(s: State<AppState>, entity: EntityInput) -> Res<Entity> {
    with_case(&s, |c| c.upsert_entity(&entity, "manual"))
}

#[tauri::command]
fn entity_delete(s: State<AppState>, id: i64) -> Res<()> {
    with_case(&s, |c| c.delete_entity(id))
}

#[tauri::command]
fn entities_merge(s: State<AppState>, keep: i64, others: Vec<i64>) -> Res<Entity> {
    with_case(&s, |c| c.merge_entities(keep, &others))
}

#[tauri::command]
fn link_upsert(s: State<AppState>, link: LinkInput) -> Res<Link> {
    with_case(&s, |c| c.upsert_link(&link, "manual"))
}

#[tauri::command]
fn link_delete(s: State<AppState>, id: i64) -> Res<()> {
    with_case(&s, |c| c.delete_link(id))
}

#[tauri::command]
fn sources_get(s: State<AppState>, entity_id: Option<i64>, link_id: Option<i64>) -> Res<Vec<Source>> {
    with_case(&s, |c| c.sources(entity_id, link_id))
}

#[tauri::command]
fn positions_save(s: State<AppState>, positions: Vec<Position>) -> Res<()> {
    with_case(&s, |c| c.save_positions(&positions))
}

#[tauri::command]
fn note_add(s: State<AppState>, text: String) -> Res<Card> {
    with_case(&s, |c| c.add_note(&text))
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
    with_case(&s, |c| c.add_photo(bytes, &ext, &url, if how.is_empty() { "paste" } else { &how }))
}

/// Add a photo from a file on disk (drag and drop from the file manager).
#[tauri::command]
fn photo_add_path(s: State<AppState>, path: String) -> Res<Card> {
    let p = PathBuf::from(&path);
    let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
    let ext = p.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    with_case(&s, |c| c.add_photo(&bytes, &ext, "", &format!("file {}", p.display())))
}

/// Ctrl+V outside a text field. WebKitGTK sends no paste event there, so the
/// clipboard is read here: an image becomes a photo, text becomes a note.
#[tauri::command]
fn clipboard_paste(s: State<AppState>) -> Res<Card> {
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    if let Ok(img) = cb.get_image() {
        let png = encode_png(img.width as u32, img.height as u32, &img.bytes)?;
        return with_case(&s, |c| c.add_photo(&png, "png", "", "paste"));
    }
    match cb.get_text() {
        Ok(t) if !t.trim().is_empty() => with_case(&s, |c| c.add_note(t.trim())),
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
    with_case(&s, |c| c.update_card(id, &text, &source_url))
}

#[tauri::command]
fn card_delete(s: State<AppState>, id: i64) -> Res<()> {
    with_case(&s, |c| c.delete_card(id))
}

#[tauri::command]
fn card_link(s: State<AppState>, card_id: i64, entity_id: i64, on: bool) -> Res<Card> {
    with_case(&s, |c| c.link_card(card_id, entity_id, on))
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
    with_case(&s, |c| c.import_batch(&batch))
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            cases_root, case_initial, cases_list, case_create, case_open, case_update, graph_get,
            entity_upsert, entity_delete, entities_merge, link_upsert, link_delete,
            sources_get, positions_save, note_add, photo_add, photo_add_path,
            card_update, card_delete, card_link, clipboard_paste,
            tools_list, text_extract, import_apply, pty_open, pty_write, pty_resize, pty_close,
            tool_run, run_cancel, clipboard_text, clipboard_set_text
        ])
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::Destroyed = e {
                w.state::<AppState>().procs.shutdown();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Mnemosyne");
}
