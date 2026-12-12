//! ClipboardJunkie: every copy kept in a history that survives restarts.
//! Ctrl+V (Cmd+V) pastes as normal. Ctrl+Alt+V (Ctrl+Cmd+V on macOS) opens the chooser; add Shift to paste as plain text.
//! A copy that looks like a secret is held in memory only until you say whether to keep it.

mod clip;
mod sensitive;
mod settings;
mod store;

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicU32, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

use clip::ClipData;
use rusqlite::Connection;
use serde::Serialize;
use settings::Settings;
use store::ItemView;
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, PhysicalPosition, RunEvent, WindowEvent, Wry,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// A sensitive copy kept in memory only: waiting for an answer, or kept for a few minutes.
#[derive(Clone)]
struct Held {
    id: i64,
    data: ClipData,
    source: Option<String>,
    reason: String,
    created: i64,
    /// None while the question is still open
    expires: Option<i64>,
    /// the clipboard sequence number of the copy, to empty the clipboard when it expires
    seq: u32,
}

struct State {
    db: Mutex<Connection>,
    db_path: PathBuf,
    settings_path: PathBuf,
    settings: Mutex<Settings>,
    held: Mutex<Vec<Held>>,
    next_held: AtomicI64,
    /// the clipboard sequence number after ClipboardJunkie's own write, so it is not recorded as a new copy
    own_write: AtomicU32,
    /// the window in front before the chooser opened: picks are pasted there
    target: AtomicIsize,
    plain: AtomicBool,
    shortcuts: Mutex<(Option<Shortcut>, Option<Shortcut>)>,
    last_hide: Mutex<Instant>,
}

fn state(app: &AppHandle) -> tauri::State<'_, State> {
    app.state::<State>()
}

fn settings(app: &AppHandle) -> Settings {
    state(app).settings.lock().unwrap().clone()
}

// ---- capturing copies ----

fn on_copy(app: &AppHandle) {
    let st = state(app);
    if clip::sequence() == st.own_write.load(Ordering::SeqCst) {
        return;
    }
    let s = settings(app);
    if s.paused {
        return;
    }
    let Some(cap) = clip::read() else { return };
    if cap.data.is_empty()
        || cap.data.size() as i64 > s.max_item_mb * 1024 * 1024
        || s.ignores(cap.source.as_deref())
    {
        return;
    }
    let reason = if cap.marked_private {
        Some(format!(
            "marked private by {}",
            cap.source.as_deref().unwrap_or("the app")
        ))
    } else if s.detect_patterns {
        cap.data.text.as_deref().and_then(sensitive::check_text)
    } else {
        None
    };
    match reason {
        None => save(app, &cap.data, cap.source.as_deref(), None),
        Some(reason) => {
            let held = Held {
                id: st.next_held.fetch_sub(1, Ordering::SeqCst),
                data: cap.data,
                source: cap.source,
                reason,
                created: store::now(),
                expires: None,
                seq: cap.seq,
            };
            match s.sensitive.as_str() {
                "never" => {}
                "keep" => save(app, &held.data, held.source.as_deref(), Some(&held.reason)),
                "temporary" => keep_for_now(app, held),
                _ => ask(app, held, s.toast_seconds),
            }
        }
    }
}

fn save(app: &AppHandle, data: &ClipData, source: Option<&str>, secret: Option<&str>) {
    let s = settings(app);
    {
        let st = state(app);
        let db = st.db.lock().unwrap();
        if store::insert(&db, data, source, secret).is_err() {
            return;
        }
        let _ = store::prune(
            &db,
            s.max_items,
            s.image_budget_mb * 1024 * 1024,
            s.max_age_days,
        );
    }
    let _ = app.emit("history-changed", ());
}

fn keep_for_now(app: &AppHandle, mut held: Held) {
    let minutes = settings(app).temp_minutes.max(1);
    held.expires = Some(store::now() + minutes * 60_000);
    let st = state(app);
    let mut list = st.held.lock().unwrap();
    list.retain(|h| h.id != held.id && store::hash(&h.data) != store::hash(&held.data));
    list.push(held);
    drop(list);
    let _ = app.emit("history-changed", ());
}

#[derive(Serialize, Clone)]
struct Question {
    id: i64,
    reason: String,
    preview: String,
    source: Option<String>,
    seconds: i64,
    minutes: i64,
}

/// Shows the toast asking what to do with a sensitive copy. Nothing touches the disk before the answer.
fn ask(app: &AppHandle, held: Held, seconds: i64) {
    let q = Question {
        id: held.id,
        reason: held.reason.clone(),
        preview: store::mask(held.data.text.as_deref().unwrap_or("")),
        source: held.source.clone(),
        seconds,
        minutes: settings(app).temp_minutes.max(1),
    };
    let id = held.id;
    state(app).held.lock().unwrap().push(held);
    if let Some(w) = app.get_webview_window("toast") {
        if let (Ok(Some(m)), Ok(size)) = (w.primary_monitor(), w.outer_size()) {
            let a = m.work_area();
            let _ = w.set_position(PhysicalPosition::new(
                a.position.x + a.size.width as i32 - size.width as i32 - 16,
                a.position.y + a.size.height as i32 - size.height as i32 - 16,
            ));
        }
        let _ = w.show();
    }
    let _ = app.emit_to("toast", "question", q);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds.max(3) as u64));
        let default = settings(&app).toast_default;
        answer(&app, id, &default);
    });
}

/// keep, temporary or never. Does nothing if the question was already answered.
fn answer(app: &AppHandle, id: i64, choice: &str) {
    let held = {
        let st = state(app);
        let mut list = st.held.lock().unwrap();
        let Some(i) = list.iter().position(|h| h.id == id && h.expires.is_none()) else {
            return;
        };
        list.remove(i)
    };
    match choice {
        "keep" => save(app, &held.data, held.source.as_deref(), Some(&held.reason)),
        "temporary" => keep_for_now(app, held),
        _ => {}
    }
    let open = state(app)
        .held
        .lock()
        .unwrap()
        .iter()
        .any(|h| h.expires.is_none());
    if !open {
        if let Some(w) = app.get_webview_window("toast") {
            let _ = w.hide();
        }
    }
    let _ = app.emit("history-changed", ());
}

/// Forgets temporary items whose time is up, and empties the clipboard if it still holds one.
fn expire(app: &AppHandle) {
    let now = store::now();
    let gone: Vec<Held> = {
        let st = state(app);
        let mut list = st.held.lock().unwrap();
        let (gone, keep): (Vec<Held>, Vec<Held>) = list
            .drain(..)
            .partition(|h| h.expires.is_some_and(|e| e <= now));
        *list = keep;
        gone
    };
    if gone.is_empty() {
        return;
    }
    if settings(app).clear_clipboard_on_expiry {
        for h in &gone {
            clip::clear_if(h.seq);
        }
    }
    let _ = app.emit("history-changed", ());
}

// ---- the chooser ----

fn show_chooser(app: &AppHandle, plain: bool) {
    let Some(w) = app.get_webview_window("chooser") else {
        return;
    };
    let st = state(app);
    if !w.is_visible().unwrap_or(false) {
        st.target.store(clip::foreground(), Ordering::SeqCst);
    }
    st.plain.store(plain, Ordering::SeqCst);
    // open by the mouse, kept on its monitor
    if let (Ok(p), Ok(size)) = (app.cursor_position(), w.outer_size()) {
        if let Ok(Some(m)) = app.monitor_from_point(p.x, p.y) {
            let a = m.work_area();
            let (ax, ay, aw, ah) = (
                a.position.x,
                a.position.y,
                a.size.width as i32,
                a.size.height as i32,
            );
            let (ww, wh) = (size.width as i32, size.height as i32);
            let x = (p.x as i32 - ww / 2).clamp(ax + 8, (ax + aw - ww - 8).max(ax + 8));
            let y = (p.y as i32 - 40).clamp(ay + 8, (ay + ah - wh - 8).max(ay + 8));
            let _ = w.set_position(PhysicalPosition::new(x, y));
        }
    }
    let _ = w.show();
    let _ = w.set_focus();
    let _ = app.emit_to("chooser", "chooser-shown", plain);
}

fn hide_chooser_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("chooser") {
        *state(app).last_hide.lock().unwrap() = Instant::now();
        let _ = w.hide();
        // a hidden window does not give the keyboard back on macOS; hiding the app does, unless Settings is open
        #[cfg(target_os = "macos")]
        if !app
            .get_webview_window("settings")
            .is_some_and(|s| s.is_visible().unwrap_or(false))
        {
            let _ = app.hide();
        }
    }
}

fn toggle_chooser(app: &AppHandle) {
    let Some(w) = app.get_webview_window("chooser") else {
        return;
    };
    let just_hidden = state(app).last_hide.lock().unwrap().elapsed() < Duration::from_millis(300);
    if w.is_visible().unwrap_or(false) {
        hide_chooser_window(app);
    } else if !just_hidden {
        show_chooser(app, false);
    }
}

fn find(app: &AppHandle, id: i64) -> Option<(ClipData, Option<String>)> {
    let st = state(app);
    if id < 0 {
        return st
            .held
            .lock()
            .unwrap()
            .iter()
            .find(|h| h.id == id)
            .map(|h| (h.data.clone(), Some(h.reason.clone())));
    }
    let db = st.db.lock().unwrap();
    store::get(&db, id).ok().flatten()
}

// ---- shortcuts, tray and settings ----

fn register_shortcuts(app: &AppHandle, s: &Settings) -> Result<(), String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let parse = |text: &str, what: &str| -> Result<Option<Shortcut>, String> {
        let t = text.trim();
        if t.is_empty() {
            return Ok(None);
        }
        t.parse::<Shortcut>()
            .map(Some)
            .map_err(|e| format!("{what} \"{t}\": {e}"))
    };
    let chooser = parse(&s.chooser_shortcut, "Chooser shortcut")?;
    let plain = parse(&s.plain_shortcut, "Plain text shortcut")?;
    let mut problems = Vec::new();
    for sc in [&chooser, &plain].into_iter().flatten() {
        if let Err(e) = gs.register(*sc) {
            problems.push(format!("{sc}: {e} (another app may own it)"));
        }
    }
    *state(app).shortcuts.lock().unwrap() = (chooser, plain);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("; "))
    }
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let s = settings(app);
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(
        app,
        "open",
        // macOS menus show a tab as a gap, not a right-aligned shortcut
        if cfg!(target_os = "macos") {
            "Open history".to_string()
        } else {
            format!("Open history\t{}", s.chooser_shortcut)
        },
        true,
        None::<&str>,
    )?)?;
    menu.append(&CheckMenuItem::with_id(
        app,
        "pause",
        "Pause saving copies",
        true,
        s.paused,
        None::<&str>,
    )?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(
        app,
        "settings",
        "Settings…",
        true,
        None::<&str>,
    )?)?;
    menu.append(&MenuItem::with_id(
        app,
        "folder",
        "Open data folder",
        true,
        None::<&str>,
    )?)?;
    if rebuild_script().is_some() {
        menu.append(&MenuItem::with_id(
            app,
            "rebuild",
            "Rebuild and install",
            true,
            None::<&str>,
        )?)?;
    }
    let autostart = {
        use tauri_plugin_autostart::ManagerExt;
        app.autolaunch().is_enabled().unwrap_or(false)
    };
    menu.append(&CheckMenuItem::with_id(
        app,
        "autostart",
        if cfg!(target_os = "macos") {
            "Start at login"
        } else {
            "Start with Windows"
        },
        true,
        autostart,
        None::<&str>,
    )?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(
        app,
        "quit",
        "Quit ClipboardJunkie",
        true,
        None::<&str>,
    )?)?;
    Ok(menu)
}

fn refresh_menu(app: &AppHandle) {
    if let (Ok(menu), Some(tray)) = (build_menu(app), app.tray_by_id("main")) {
        let _ = tray.set_menu(Some(menu));
        let _ = tray.set_tooltip(Some(if settings(app).paused {
            "ClipboardJunkie (paused)"
        } else {
            "ClipboardJunkie"
        }));
    }
}

fn update_settings(app: &AppHandle, f: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let st = state(app);
    let mut s = st.settings.lock().unwrap();
    f(&mut s);
    s.save(&st.settings_path)
}

fn show_settings(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        let _ = app.emit_to("settings", "settings-shown", ());
    }
}

fn open_folder(app: &AppHandle) -> Result<(), String> {
    let dir = state(app)
        .db_path
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    tauri_plugin_opener::open_path(dir, None::<&str>).map_err(|e| e.to_string())
}

/// scripts/rebuild.cmd in the source folder this exe was built from, when that folder is on this PC.
#[cfg(windows)]
fn rebuild_script() -> Option<PathBuf> {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()?
        .join("scripts")
        .join("rebuild.cmd");
    script.is_file().then_some(script)
}

/// Builds, installs to %LOCALAPPDATA%\Programs\ClipboardJunkie and restarts, in its own console window.
#[cfg(windows)]
fn start_rebuild() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = rebuild_script().ok_or("the ClipboardJunkie source folder is not on this PC")?;
    let target = script
        .parent()
        .and_then(|p| p.parent())
        .map(|root| root.join("src-tauri").join("target"));
    let from_target =
        matches!((std::env::current_exe(), target), (Ok(exe), Some(t)) if exe.starts_with(&t));
    let flag = if from_target { "stop-first" } else { "" };
    std::process::Command::new("cmd")
        .raw_arg(format!(
            "/c start \"ClipboardJunkie rebuild\" cmd /c \"\"{}\" {flag}\"",
            script.display()
        ))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn rebuild_script() -> Option<PathBuf> {
    None
}

#[cfg(not(windows))]
fn start_rebuild() -> Result<(), String> {
    Err("Rebuild only works on Windows".into())
}

/// A copy started inside another app's MSIX container lives where a normal login never looks. Never point the login item there.
fn in_container() -> bool {
    std::env::current_exe()
        .map(|p| {
            let p = p.to_string_lossy().to_lowercase();
            p.contains("\\packages\\") && p.contains("\\localcache\\")
        })
        .unwrap_or(false)
}

fn set_autostart(app: &AppHandle, on: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let launcher = app.autolaunch();
    let r = if !on {
        launcher.disable().map_err(|e| e.to_string())
    } else if in_container() {
        Err("this copy runs inside another app's container; start the installed ClipboardJunkie and turn it on there".into())
    } else {
        launcher.enable().map_err(|e| e.to_string())
    };
    refresh_menu(app);
    r
}

// ---- commands for the pages ----

#[tauri::command]
fn list(app: AppHandle, query: String, kind: String, offset: i64) -> Vec<ItemView> {
    let st = state(&app);
    let q = query.to_lowercase();
    let mut out: Vec<ItemView> = Vec::new();
    if offset == 0 && matches!(kind.as_str(), "all" | "text") {
        let held = st.held.lock().unwrap();
        out.extend(
            held.iter()
                .rev()
                .filter(|h| {
                    q.is_empty()
                        || h.source
                            .as_deref()
                            .unwrap_or("")
                            .to_lowercase()
                            .contains(&q)
                })
                .map(|h| {
                    store::view(
                        h.id,
                        &h.data,
                        None,
                        h.source.clone(),
                        h.created,
                        h.created,
                        false,
                        Some(h.reason.clone()),
                        Some(h.expires.unwrap_or(0)),
                    )
                }),
        );
    }
    let db = st.db.lock().unwrap();
    out.extend(store::list(&db, &query, &kind, offset, 150).unwrap_or_default());
    out
}

#[derive(Serialize)]
struct Detail {
    text: Option<String>,
    image: Option<String>,
    files: Vec<String>,
    /// the links a rich copy carries, as [text, url]
    links: Vec<(String, String)>,
}

#[tauri::command]
fn detail(app: AppHandle, id: i64, reveal: bool) -> Option<Detail> {
    let (d, secret) = find(&app, id)?;
    let text = d.text.as_deref().map(|t| {
        if secret.is_some() && !reveal {
            store::mask(t)
        } else {
            t.chars().take(200_000).collect()
        }
    });
    let links = if secret.is_some() && !reveal {
        Vec::new()
    } else {
        d.html.as_deref().map(clip::links).unwrap_or_default()
    };
    Some(Detail {
        text,
        image: d.png.as_deref().map(store::data_url),
        files: d.files.unwrap_or_default(),
        links,
    })
}

/// Puts an item on the clipboard and, unless `paste` is false, pastes it into the window you were in.
#[tauri::command]
async fn pick(
    app: AppHandle,
    id: i64,
    plain: Option<bool>,
    paste: Option<bool>,
) -> Result<(), String> {
    let (data, _) = find(&app, id).ok_or("that item is gone")?;
    let st = state(&app);
    let plain = plain.unwrap_or_else(|| st.plain.load(Ordering::SeqCst));
    let seq = clip::write(&data, plain).ok_or("the clipboard is busy, try again")?;
    st.own_write.store(seq, Ordering::SeqCst);
    if id > 0 {
        let _ = store::touch(&st.db.lock().unwrap(), id);
    } else if let Some(h) = st.held.lock().unwrap().iter_mut().find(|h| h.id == id) {
        h.seq = seq; // so expiry still empties the clipboard
    }
    hide_chooser_window(&app);
    if paste.unwrap_or_else(|| settings(&app).paste_on_pick) {
        let target = st.target.load(Ordering::SeqCst);
        std::thread::spawn(move || clip::paste_into(target));
    }
    let _ = app.emit("history-changed", ());
    Ok(())
}

#[tauri::command]
fn remove(app: AppHandle, id: i64) {
    let st = state(&app);
    if id < 0 {
        st.held.lock().unwrap().retain(|h| h.id != id);
    } else {
        let _ = store::delete(&st.db.lock().unwrap(), id);
    }
    let _ = app.emit("history-changed", ());
}

#[tauri::command]
fn pin(app: AppHandle, id: i64, pinned: bool) -> Result<(), String> {
    let st = state(&app);
    if id < 0 {
        // pinning a temporary secret keeps it for good
        let held = {
            let mut list = st.held.lock().unwrap();
            let i = list
                .iter()
                .position(|h| h.id == id)
                .ok_or("that item is gone")?;
            list.remove(i)
        };
        let db = st.db.lock().unwrap();
        let new = store::insert(&db, &held.data, held.source.as_deref(), Some(&held.reason))
            .map_err(|e| e.to_string())?;
        store::set_pinned(&db, new, pinned).map_err(|e| e.to_string())?;
    } else {
        store::set_pinned(&st.db.lock().unwrap(), id, pinned).map_err(|e| e.to_string())?;
    }
    let _ = app.emit("history-changed", ());
    Ok(())
}

#[tauri::command]
fn sensitive_answer(app: AppHandle, id: i64, choice: String) {
    answer(&app, id, &choice);
}

#[tauri::command]
fn hide_chooser(app: AppHandle) {
    hide_chooser_window(&app);
}

#[derive(Serialize)]
struct SettingsView {
    settings: Settings,
    stats: Option<store::Stats>,
    data_file: String,
    autostart: bool,
    rebuild: bool,
    shortcut_error: Option<String>,
}

#[tauri::command]
fn get_settings(app: AppHandle) -> SettingsView {
    use tauri_plugin_autostart::ManagerExt;
    let st = state(&app);
    let stats = store::stats(&st.db.lock().unwrap(), &st.db_path).ok();
    SettingsView {
        settings: settings(&app),
        stats,
        data_file: st.db_path.display().to_string(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        rebuild: rebuild_script().is_some(),
        shortcut_error: None,
    }
}

/// Saves settings, re-registers the shortcuts and applies the history limits at once.
#[tauri::command]
fn save_settings(app: AppHandle, new: Settings) -> Result<SettingsView, String> {
    update_settings(&app, |s| *s = new.clone())?;
    let shortcut_error = register_shortcuts(&app, &new).err();
    {
        let st = state(&app);
        let _ = store::prune(
            &st.db.lock().unwrap(),
            new.max_items,
            new.image_budget_mb * 1024 * 1024,
            new.max_age_days,
        );
    }
    refresh_menu(&app);
    let _ = app.emit("history-changed", ());
    Ok(SettingsView {
        shortcut_error,
        ..get_settings(app)
    })
}

#[tauri::command]
fn clear_history(app: AppHandle) -> Result<usize, String> {
    let st = state(&app);
    let n = store::clear(&st.db.lock().unwrap()).map_err(|e| e.to_string())?;
    st.held.lock().unwrap().clear();
    let _ = app.emit("history-changed", ());
    Ok(n)
}

#[tauri::command]
fn autostart(app: AppHandle, on: bool) -> Result<(), String> {
    set_autostart(&app, on)
}

#[tauri::command]
fn open_data_folder(app: AppHandle) -> Result<(), String> {
    open_folder(&app)
}

#[tauri::command]
fn open_settings(app: AppHandle) {
    hide_chooser_window(&app);
    show_settings(&app);
}

#[tauri::command]
fn hide_window(window: tauri::WebviewWindow) {
    let _ = window.hide();
}

#[tauri::command]
fn rebuild() -> Result<(), String> {
    start_rebuild()
}

pub fn run() {
    let app = tauri::Builder::default()
        // starting it again opens the chooser
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_chooser(app, false)
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let plain = state(app).shortcuts.lock().unwrap().1.as_ref() == Some(shortcut);
                    show_chooser(app, plain);
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            list,
            detail,
            pick,
            remove,
            pin,
            sensitive_answer,
            hide_chooser,
            get_settings,
            save_settings,
            clear_history,
            autostart,
            open_data_folder,
            open_settings,
            hide_window,
            rebuild
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db_path = data_dir.join("history.db");
            let settings_path = app.path().app_config_dir()?.join("settings.json");
            let s = Settings::load(&settings_path);
            let db = store::open(&db_path).map_err(|e| format!("{}: {e}", db_path.display()))?;
            let _ = store::prune(
                &db,
                s.max_items,
                s.image_budget_mb * 1024 * 1024,
                s.max_age_days,
            );
            // a menu bar app: no Dock icon, no app menu
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            app.manage(State {
                db: Mutex::new(db),
                db_path,
                settings_path,
                settings: Mutex::new(s.clone()),
                held: Mutex::new(Vec::new()),
                next_held: AtomicI64::new(-1),
                own_write: AtomicU32::new(0),
                target: AtomicIsize::new(0),
                plain: AtomicBool::new(false),
                shortcuts: Mutex::new((None, None)),
                last_hide: Mutex::new(Instant::now() - Duration::from_secs(5)),
            });

            // the pages call into State as soon as they load, so they are made only now
            for cfg in app.config().app.windows.clone() {
                tauri::WebviewWindowBuilder::from_config(&handle, &cfg)?.build()?;
            }

            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().expect("app icon"))
                .tooltip(if s.paused {
                    "ClipboardJunkie (paused)"
                } else {
                    "ClipboardJunkie"
                })
                .menu(&build_menu(&handle)?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_chooser(app, false),
                    "pause" => {
                        let _ = update_settings(app, |s| s.paused = !s.paused);
                        refresh_menu(app);
                    }
                    "settings" => show_settings(app),
                    "folder" => {
                        let _ = open_folder(app);
                    }
                    "rebuild" => {
                        let _ = start_rebuild();
                    }
                    "autostart" => {
                        use tauri_plugin_autostart::ManagerExt;
                        let on = app.autolaunch().is_enabled().unwrap_or(false);
                        let _ = set_autostart(app, !on);
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_chooser(tray.app_handle());
                    }
                })
                .build(app)?;

            // pop-ups: clicking elsewhere hides the chooser; closing any window only hides it
            for label in ["chooser", "toast", "settings"] {
                if let Some(w) = app.get_webview_window(label) {
                    let w2 = w.clone();
                    let h2 = handle.clone();
                    w.on_window_event(move |e| match e {
                        WindowEvent::Focused(false)
                            if w2.label() == "chooser" && w2.is_visible().unwrap_or(false) =>
                        {
                            hide_chooser_window(&h2)
                        }
                        WindowEvent::CloseRequested { api, .. } => {
                            api.prevent_close();
                            let _ = w2.hide();
                        }
                        _ => {}
                    });
                }
            }

            if let Err(e) = register_shortcuts(&handle, &s) {
                eprintln!("ClipboardJunkie shortcuts: {e}");
            }

            let h = handle.clone();
            clip::listen(move || on_copy(&h));
            let h = handle.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(5));
                expire(&h);
            });

            // start at login is on from the first run; later it stays as the user left it.
            // Re-enabling also keeps the login item pointing at the installed exe after moves and updates.
            {
                use tauri_plugin_autostart::ManagerExt;
                if !in_container() {
                    let first = !settings(&handle).autostart_set;
                    if first || handle.autolaunch().is_enabled().unwrap_or(false) {
                        let _ = handle.autolaunch().enable();
                    }
                    if first {
                        let _ = update_settings(&handle, |s| s.autostart_set = true);
                        refresh_menu(&handle);
                    }
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building ClipboardJunkie");

    // it lives in the tray until Quit
    app.run(|_app, event| {
        if let RunEvent::ExitRequested {
            api, code: None, ..
        } = event
        {
            api.prevent_exit();
        }
    });
}
