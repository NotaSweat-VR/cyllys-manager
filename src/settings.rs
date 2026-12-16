//! Persistent user settings, stored as JSON in %APPDATA%\CyllysManager\settings.json.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Accent {
    Amethyst,
    Sakura,
    Ocean,
    Mint,
    Sunset,
    Aurora,
}

impl Accent {
    pub const ALL: [Accent; 6] = [
        Accent::Amethyst,
        Accent::Sakura,
        Accent::Ocean,
        Accent::Mint,
        Accent::Sunset,
        Accent::Aurora,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Accent::Amethyst => "Amethyst",
            Accent::Sakura => "Sakura",
            Accent::Ocean => "Ocean",
            Accent::Mint => "Mint",
            Accent::Sunset => "Sunset",
            Accent::Aurora => "Aurora",
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Settings {
    /// Register in HKCU\...\Run so the manager starts with Windows.
    pub start_with_windows: bool,
    /// When launched at sign-in, start minimized instead of popping up.
    pub start_minimized: bool,
    /// Mirror of the Image File Execution Options hook (read back from the registry on start).
    pub replace_task_manager: bool,
    /// The user wants Cylly's Manager to stand in for Task Manager (on by default). On launch,
    /// if Windows isn't pointing taskmgr.exe here yet (first run, or the exe moved), it is set up.
    pub replace_wanted: bool,
    /// The name shown in the title bar and taskbar ("Cylly's Manager" by default).
    pub app_name: String,
    /// The one-time "run as administrator from now on" prompt has been shown.
    pub admin_asked: bool,
    /// Refresh interval in milliseconds.
    pub refresh_ms: u64,
    pub accent: Accent,
    /// 0.0 = nearly see-through glass, 1.0 = solid.
    pub glass_opacity: f32,
    pub always_on_top: bool,
    pub confirm_end_task: bool,
    pub group_processes: bool,
    pub show_per_core: bool,
    /// Process names pinned to the top of the list.
    pub pinned: Vec<String>,
    pub minimize_on_close: bool,
    pub window_size: [f32; 2],
    /// Set after the first run so defaults (like start-up registration) are applied once.
    pub first_run_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            start_with_windows: true,
            start_minimized: true,
            replace_task_manager: false,
            replace_wanted: true,
            app_name: crate::win::DEFAULT_NAME.to_string(),
            admin_asked: false,
            refresh_ms: 1000,
            accent: Accent::Amethyst,
            glass_opacity: 0.72,
            always_on_top: false,
            confirm_end_task: true,
            group_processes: true,
            show_per_core: false,
            pinned: Vec::new(),
            minimize_on_close: false,
            window_size: [1120.0, 720.0],
            first_run_done: false,
        }
    }
}

pub fn config_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("CYLLY_CONFIG_DIR") {
        return PathBuf::from(dir);
    }
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("CyllysManager")
}

impl Settings {
    /// The chosen app name, or the default when left blank.
    pub fn name(&self) -> String {
        let n = self.app_name.trim();
        if n.is_empty() { crate::win::DEFAULT_NAME.to_string() } else { n.chars().take(40).collect() }
    }

    pub fn load() -> Self {
        let path = config_dir().join("settings.json");
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let dir = config_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("settings.json"), json);
        }
    }
}
