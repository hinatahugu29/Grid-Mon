//! CLI と MCP サーバーで共通の処理（読み込み・書き出し・要約）。

use std::io::Read;
use std::path::Path;

use gridmark_core::document::Document;
use gridmark_core::export_common::ExportOptions;
use gridmark_core::export_png::{export_png_to_file_with_options, render_png_bytes_with_options};
use gridmark_core::export_svg::export_svg_to_file_with_options;
use gridmark_core::script::GridContext;
pub use gridmark_core::script::{report_text, summary_text as summary};

/// AI 向けの説明書（docs/ai-guide.md を埋め込む）。
pub const GUIDE: &str = include_str!("../../../docs/ai-guide.md");

/// ファイル（`-` なら標準入力）を文字列で読む。
pub fn read_input(path: &str) -> Result<String, String> {
    if path == "-" {
        let mut s = String::new();
        std::io::stdin()
            .read_to_string(&mut s)
            .map_err(|e| format!("標準入力を読めません: {e}"))?;
        Ok(s)
    } else {
        std::fs::read_to_string(path).map_err(|e| format!("{path} を読めません: {e}"))
    }
}

/// 書き出し設定。
#[derive(Debug, Clone, Copy)]
pub struct ExportSettings {
    pub size: u32,
    pub trim: bool,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            size: 1024,
            trim: false,
        }
    }
}

impl ExportSettings {
    fn options(self) -> ExportOptions {
        ExportOptions {
            trim: self.trim,
            ..ExportOptions::default()
        }
    }
}

pub fn export_svg(doc: &Document, path: &Path, settings: ExportSettings) -> Result<(), String> {
    let ctx = GridContext::new(&doc.grid);
    export_svg_to_file_with_options(doc, &ctx.cells, settings.options(), path)
}

pub fn export_png(doc: &Document, path: &Path, settings: ExportSettings) -> Result<(), String> {
    let ctx = GridContext::new(&doc.grid);
    export_png_to_file_with_options(doc, &ctx.cells, settings.size, &settings.options(), path)
}

pub fn render_png(doc: &Document, settings: ExportSettings) -> Result<Vec<u8>, String> {
    let ctx = GridContext::new(&doc.grid);
    render_png_bytes_with_options(doc, &ctx.cells, settings.size, &settings.options())
}

/// 標準の Base64 エンコード（MCP の画像返却用）。
pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_matches_rfc4648() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
