pub mod history;
pub mod profile;
pub mod thumbnails;
pub mod vault;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Display mode for the Saved & Recent Connections section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HistoryViewMode {
    #[default]
    Tiles,
    Table,
}

fn default_true() -> bool {
    true
}

/// Global application settings persisted alongside connection history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub save_thumbnails_by_default: bool,
    pub clipboard_sync_enabled: bool,
    #[serde(default)]
    pub send_clipboard_on_connect: bool,
    #[serde(default = "default_true")]
    pub ctrl_w_closes_tab: bool,
    #[serde(default = "default_true")]
    pub ctrl_tab_switches_tab: bool,
    #[serde(default)]
    pub f11_toggles_fullscreen: bool,
    #[serde(default = "default_true")]
    pub capture_win_key: bool,
    #[serde(default)]
    pub capture_system_shortcuts: bool,
    pub show_hud_overlay: bool,
    pub sort_order: profile::SortOrder,
    pub dark_mode: bool,
    #[serde(default)]
    pub history_view_mode: HistoryViewMode,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            save_thumbnails_by_default: true,
            clipboard_sync_enabled: true,
            send_clipboard_on_connect: false,
            ctrl_w_closes_tab: true,
            ctrl_tab_switches_tab: true,
            f11_toggles_fullscreen: false,
            capture_win_key: true,
            capture_system_shortcuts: false,
            show_hud_overlay: false,
            sort_order: profile::SortOrder::LastConnected,
            dark_mode: true,
            history_view_mode: HistoryViewMode::Tiles,
        }
    }
}

/// Resolves Windows AppData directories for config, history, and thumbnails.
pub fn app_data_dir() -> PathBuf {
    if let Some(proj) = ProjectDirs::from("io", "gaVNC", "gaVNC") {
        proj.data_local_dir().to_path_buf()
    } else {
        PathBuf::from(".").join("gaVNC_data")
    }
}
