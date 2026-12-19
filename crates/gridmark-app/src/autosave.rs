//! OS 標準の設定ディレクトリへの自動保存・復元。

use std::path::PathBuf;

use gridmark_core::document::Document;

/// 自動保存ファイルのパスを返す（OS 標準の設定ディレクトリ配下）。
pub fn autosave_path() -> Option<PathBuf> {
    autosave_path_for("Grid-Mon", "grid-mon")
}

fn autosave_path_for(app_dir: &str, unix_dir: &str) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let _ = unix_dir;
        std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join(app_dir).join("autosave.json"))
    }
    #[cfg(target_os = "macos")]
    {
        let _ = unix_dir;
        std::env::var_os("HOME").map(|dir| {
            PathBuf::from(dir)
                .join("Library")
                .join("Application Support")
                .join(app_dir)
                .join("autosave.json")
        })
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = app_dir;
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return Some(PathBuf::from(xdg).join(unix_dir).join("autosave.json"));
        }
        std::env::var_os("HOME").map(|dir| {
            PathBuf::from(dir)
                .join(".config")
                .join(unix_dir)
                .join("autosave.json")
        })
    }
}

/// 自動保存ファイルが存在すれば読み込む（旧名称 GridMark からの移行フォールバック付き）。
pub fn load_autosave() -> Option<Document> {
    if let Some(path) = autosave_path()
        && path.exists()
        && let Ok(doc) = Document::load_from_file(&path)
    {
        return Some(doc);
    }
    if let Some(legacy_path) = autosave_path_for("GridMark", "gridmark")
        && legacy_path.exists()
    {
        return Document::load_from_file(&legacy_path).ok();
    }
    None
}

/// 自動保存ファイルへ書き込む。
pub fn save_autosave(doc: &Document) -> Result<(), String> {
    let Some(path) = autosave_path() else {
        return Err("自動保存先ディレクトリを取得できませんでした".to_string());
    };
    doc.save_to_file(&path)
}
