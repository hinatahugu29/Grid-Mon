//! アプリ設定（最近使ったファイル・最近使った色）の永続化。自動保存と同じ設定ディレクトリに置く。

use std::fs;
use std::path::{Path, PathBuf};

use gridmark_core::brush::{MAX_BRUSH_SIZE, MIN_BRUSH_SIZE};
use serde::{Deserialize, Serialize};

use crate::autosave;

/// 最近使ったファイルの最大件数。
pub const MAX_RECENT_FILES: usize = 8;
/// 最近使った色の最大件数。
pub const MAX_RECENT_COLORS: usize = 10;
/// カスタムパレットの最大保存数。
pub const MAX_CUSTOM_PALETTES: usize = 16;

/// ユーザーが保存したカスタムパレット。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomPalette {
    pub name: String,
    pub colors: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub recent_files: Vec<PathBuf>,
    #[serde(default)]
    pub recent_colors: Vec<[u8; 3]>,
    /// ペンの太さ（0 は未設定として 1 扱い）。
    #[serde(default)]
    pub brush_size: u8,
    /// 消しゴムの太さ（ペンとは別に覚える）。
    #[serde(default)]
    pub eraser_size: u8,
    /// ユーザー定義のカスタムパレット一覧。
    #[serde(default)]
    pub custom_palettes: Vec<CustomPalette>,
}

impl AppSettings {
    fn path() -> Option<PathBuf> {
        autosave::autosave_path().map(|p| p.with_file_name("settings.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        if !path.exists() {
            return Self::default();
        }
        match fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
        {
            Ok(settings) => settings,
            Err(e) => {
                eprintln!("設定ファイル {} の読み込みに失敗しました: {e}", path.display());
                autosave::backup_corrupt_file(&path);
                Self::default()
            }
        }
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        match serde_json::to_string_pretty(self) {
            Ok(json) => {
                if let Err(e) = gridmark_core::document::write_atomic(&path, json.as_bytes()) {
                    eprintln!("設定ファイル {} の保存に失敗しました: {e}", path.display());
                }
            }
            Err(e) => eprintln!("設定のシリアライズに失敗しました: {e}"),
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

    pub fn brush_size(&self) -> u8 {
        self.brush_size.clamp(MIN_BRUSH_SIZE, MAX_BRUSH_SIZE)
    }

    pub fn eraser_size(&self) -> u8 {
        self.eraser_size.clamp(MIN_BRUSH_SIZE, MAX_BRUSH_SIZE)
    }

    /// ペン（eraser が false）または消しゴムの太さを設定し、変化があれば true を返す。
    pub fn set_tool_size(&mut self, eraser: bool, size: u8) -> bool {
        let size = size.clamp(MIN_BRUSH_SIZE, MAX_BRUSH_SIZE);
        let slot = if eraser {
            &mut self.eraser_size
        } else {
            &mut self.brush_size
        };
        let prev = (*slot).clamp(MIN_BRUSH_SIZE, MAX_BRUSH_SIZE);
        *slot = size;
        prev != size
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

    /// カスタムパレットを追加（同名があれば上書き）し、そのインデックスを返す。
    pub fn save_custom_palette(&mut self, name: String, colors: Vec<String>) -> usize {
        let name = if name.trim().is_empty() {
            format!("カスタム {}", self.custom_palettes.len() + 1)
        } else {
            name.trim().to_string()
        };
        if let Some(idx) = self.custom_palettes.iter().position(|p| p.name == name) {
            self.custom_palettes[idx].colors = colors;
            return idx;
        }
        if self.custom_palettes.len() >= MAX_CUSTOM_PALETTES {
            self.custom_palettes.remove(0);
        }
        self.custom_palettes.push(CustomPalette { name, colors });
        self.custom_palettes.len() - 1
    }

    /// カスタムパレットを削除する。
    pub fn remove_custom_palette(&mut self, idx: usize) -> bool {
        if idx < self.custom_palettes.len() {
            self.custom_palettes.remove(idx);
            true
        } else {
            false
        }
    }
}
