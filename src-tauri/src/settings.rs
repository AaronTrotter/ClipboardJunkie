//! settings.json in the app's config folder. Every field has a default, so an old or partial file still loads.

use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// 0: keep every item forever
    pub max_items: i64,
    /// 0: never forget by age
    pub max_age_days: i64,
    /// pictures are dropped oldest first past this many megabytes (0: no limit)
    pub image_budget_mb: i64,
    /// a single copy bigger than this is not saved
    pub max_item_mb: i64,
    /// what to do with a copy that looks sensitive: ask, temporary, never or keep
    pub sensitive: String,
    /// how long a temporary item stays
    pub temp_minutes: i64,
    /// how long the question stays up before `toast_default` is used
    pub toast_seconds: i64,
    /// temporary, never or keep
    pub toast_default: String,
    /// when a temporary item expires, also empty the clipboard if it still holds it
    pub clear_clipboard_on_expiry: bool,
    /// match keys, tokens, card numbers and password-like text, not only copies password managers mark
    pub detect_patterns: bool,
    /// program names whose copies are never saved, such as keepass.exe (Windows) or KeePassXC (macOS)
    pub ignore_apps: Vec<String>,
    pub chooser_shortcut: String,
    pub plain_shortcut: String,
    /// picking an item pastes it straight into the window you were in
    pub paste_on_pick: bool,
    pub paused: bool,
    /// start at login has been turned on once; after that it stays as the user left it
    pub autostart_set: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            max_items: 0,
            max_age_days: 0,
            image_budget_mb: 2048,
            max_item_mb: 64,
            sensitive: "ask".into(),
            temp_minutes: 5,
            toast_seconds: 20,
            toast_default: "temporary".into(),
            clear_clipboard_on_expiry: true,
            detect_patterns: true,
            ignore_apps: Vec::new(),
            // Cmd+Shift+V is "paste and match style" in many Mac apps, so the Mac default adds Ctrl
            chooser_shortcut: if cfg!(target_os = "macos") {
                "Ctrl+Cmd+V"
            } else {
                "Ctrl+Alt+V"
            }
            .into(),
            plain_shortcut: if cfg!(target_os = "macos") {
                "Ctrl+Cmd+Shift+V"
            } else {
                "Ctrl+Alt+Shift+V"
            }
            .into(),
            paste_on_pick: true,
            paused: false,
            autostart_set: false,
        }
    }
}

impl Settings {
    pub fn load(file: &std::path::Path) -> Settings {
        std::fs::read_to_string(file)
            .ok()
            .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, file: &std::path::Path) -> Result<(), String> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(file, serde_json::to_string_pretty(self).unwrap_or_default())
            .map_err(|e| e.to_string())
    }

    pub fn ignores(&self, exe: Option<&str>) -> bool {
        exe.is_some_and(|e| {
            self.ignore_apps
                .iter()
                .any(|a| a.trim().eq_ignore_ascii_case(e))
        })
    }
}
