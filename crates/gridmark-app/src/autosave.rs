//! OS 標準の設定ディレクトリへの自動保存・復元。

use std::path::PathBuf;

use gridmark_core::document::Document;

/// 自動保存ファイルのパスを返す（OS 標準の設定ディレクトリ配下）。
pub fn autosave_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("GridMark").join("autosave.json"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|dir| {
            PathBuf::from(dir)
                .join("Library")
                .join("Application Support")
                .join("GridMark")
                .join("autosave.json")
        })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return Some(PathBuf::from(xdg).join("gridmark").join("autosave.json"));
        }
        std::env::var_os("HOME").map(|dir| {
            PathBuf::from(dir)
                .join(".config")
                .join("gridmark")
                .join("autosave.json")
        })
    }
}

/// 自動保存ファイルが存在すれば読み込む。
pub fn load_autosave() -> Option<Document> {
    let path = autosave_path()?;
    if !path.exists() {
        return None;
    }
    Document::load_from_file(&path).ok()
}

/// 自動保存ファイルへ書き込む。
pub fn save_autosave(doc: &Document) -> Result<(), String> {
    let Some(path) = autosave_path() else {
        return Err("自動保存先ディレクトリを取得できませんでした".to_string());
    };
    doc.save_to_file(&path)
}
