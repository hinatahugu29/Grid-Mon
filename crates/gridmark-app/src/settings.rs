//! アプリ設定（最近使ったファイル・最近使った色）の永続化。自動保存と同じ設定ディレクトリに置く。

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::autosave;

/// 最近使ったファイルの最大件数。
pub const MAX_RECENT_FILES: usize = 8;
/// 最近使った色の最大件数。
pub const MAX_RECENT_COLORS: usize = 10;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub recent_files: Vec<PathBuf>,
    #[serde(default)]
    pub recent_colors: Vec<[u8; 3]>,
}

impl AppSettings {
    fn path() -> Option<PathBuf> {
        autosave::autosave_path().map(|p| p.with_file_name("settings.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    /// ファイルを最近使った一覧の先頭へ追加する（重複は除く）。
    pub fn push_recent_file(&mut self, path: &Path) {
        self.recent_files.retain(|p| p != path);
        self.recent_files.insert(0, path.to_path_buf());
        self.recent_files.truncate(MAX_RECENT_FILES);
    }

    pub fn remove_recent_file(&mut self, path: &Path) {
        self.recent_files.retain(|p| p != path);
    }

    /// 色を最近使った色の先頭へ追加し、変化があれば true を返す。
    pub fn push_recent_color(&mut self, rgb: [u8; 3]) -> bool {
        if self.recent_colors.first() == Some(&rgb) {
            return false;
        }
        self.recent_colors.retain(|c| *c != rgb);
        self.recent_colors.insert(0, rgb);
        self.recent_colors.truncate(MAX_RECENT_COLORS);
        true
    }
}
