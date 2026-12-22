//! CLI と MCP サーバーで共通の処理（読み込み・書き出し・要約）。

use std::io::Read;
use std::path::Path;

use gridmark_core::document::Document;
use gridmark_core::export_common::{
    CornerStyle, CornerTarget, ExportOptions, SmoothMode, SmoothScope,
};
use gridmark_core::export_png::{
    export_favicon_set, export_png_to_file_with_options, render_png_bytes_with_options,
};
use gridmark_core::export_svg::export_svg_to_file_with_options;
use gridmark_core::geometry::parse_hex_color;
use gridmark_core::grids::GridType;
use gridmark_core::script::{GridContext, Recipe, apply_recipe};
pub use gridmark_core::script::{report_text, summary_text as summary};
use gridmark_core::trace::{TraceOptions, trace_rgba_to_fills};

/// AI 向けの説明書（docs/ai-guide.md を埋め込む）。
pub const GUIDE: &str = include_str!("../../../docs/ai-guide.md");

/// テキスト入力の最大サイズ（32 MiB）。
pub const MAX_INPUT_BYTES: u64 = 32 * 1024 * 1024;
/// 画像入力の最大バイト数（64 MiB）。
pub const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;
/// 画像デコード前に許可する最大辺長（圧縮爆弾による OOM を防止）。
pub const MAX_IMAGE_DIMENSION: u32 = 16_384;
/// PNG 書き出しの最大一辺サイズ。
pub const MAX_EXPORT_SIZE: u32 = 8192;

/// ファイル（`-` なら標準入力）を文字列で読む（サイズ上限付き）。
pub fn read_input(path: &str) -> Result<String, String> {
    if path == "-" {
        let mut buf = Vec::new();
        std::io::stdin()
            .take(MAX_INPUT_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("標準入力を読めません: {e}"))?;
        if buf.len() as u64 > MAX_INPUT_BYTES {
            return Err(format!(
                "標準入力のサイズが上限（{} MiB）を超えています",
                MAX_INPUT_BYTES / (1024 * 1024)
            ));
        }
        String::from_utf8(buf).map_err(|e| format!("標準入力が UTF-8 ではありません: {e}"))
    } else {
        let meta = std::fs::metadata(path).map_err(|e| format!("{path} を読めません: {e}"))?;
        if meta.len() > MAX_INPUT_BYTES {
            return Err(format!(
                "{path} のサイズが上限（{} MiB）を超えています",
                MAX_INPUT_BYTES / (1024 * 1024)
            ));
        }
        std::fs::read_to_string(path).map_err(|e| format!("{path} を読めません: {e}"))
    }
}

/// 書き出し設定（省略された項目は文書内の `doc.export` を既定値として継承する）。
#[derive(Debug, Clone, Copy)]
pub struct ExportSettings {
    pub size: u32,
    pub trim: Option<bool>,
    pub padding: Option<f64>,
    pub gap: Option<f64>,
    pub corner: Option<f64>,
    pub corner_style: Option<CornerStyle>,
    pub corner_target: Option<CornerTarget>,
    pub merge_same_color: Option<bool>,
    pub layer_groups: Option<bool>,
    pub smooth_mode: Option<SmoothMode>,
    pub smooth_scope: Option<SmoothScope>,
    pub smooth_strength: Option<f64>,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            size: 1024,
            trim: None,
            padding: None,
            gap: None,
            corner: None,
            corner_style: None,
            corner_target: None,
            merge_same_color: None,
            layer_groups: None,
            smooth_mode: None,
            smooth_scope: None,
            smooth_strength: None,
        }
    }
}

impl ExportSettings {
    pub fn resolve(self, base: ExportOptions) -> ExportOptions {
        let mut opts = ExportOptions {
            merge_same_color: self.merge_same_color.unwrap_or(base.merge_same_color),
            trim: self.trim.unwrap_or(base.trim),
            padding: self.padding.unwrap_or(base.padding),
            gap: self.gap.unwrap_or(base.gap),
            corner: self.corner.unwrap_or(base.corner),
            corner_style: self.corner_style.unwrap_or(base.corner_style),
            corner_target: self.corner_target.unwrap_or(base.corner_target),
            layer_groups: self.layer_groups.unwrap_or(base.layer_groups),
            smooth_mode: self.smooth_mode.unwrap_or(base.smooth_mode),
            smooth_scope: self.smooth_scope.unwrap_or(base.smooth_scope),
            smooth_strength: self.smooth_strength.unwrap_or(base.smooth_strength),
        };
        opts.sanitize();
        opts
    }
}

pub fn export_svg(doc: &Document, path: &Path, settings: ExportSettings) -> Result<(), String> {
    let ctx = GridContext::for_document(doc);
    export_svg_to_file_with_options(doc, &ctx.cells, settings.resolve(doc.export), path)
}

pub fn export_png(doc: &Document, path: &Path, settings: ExportSettings) -> Result<(), String> {
    let ctx = GridContext::for_document(doc);
    export_png_to_file_with_options(doc, &ctx.cells, settings.size, &settings.resolve(doc.export), path)
}

pub fn export_favicon(
    doc: &Document,
    dir: &Path,
    settings: ExportSettings,
) -> Result<Vec<String>, String> {
    let ctx = GridContext::for_document(doc);
    export_favicon_set(doc, &ctx.cells, &settings.resolve(doc.export), dir)
}

/// ロゴのバリエーション一式（カラー・白地・単色の黒・単色の白・黒地に白）を書き出す。
pub fn export_kit(
    doc: &Document,
    dir: &Path,
    settings: ExportSettings,
) -> Result<Vec<String>, String> {
    let ctx = GridContext::for_document(doc);
    gridmark_core::export_kit::export_logo_kit(
        doc,
        &ctx.cells,
        &settings.resolve(doc.export),
        settings.size,
        dir,
    )
}

pub fn render_png(doc: &Document, settings: ExportSettings) -> Result<Vec<u8>, String> {
    let ctx = GridContext::for_document(doc);
    render_png_bytes_with_options(doc, &ctx.cells, settings.size, &settings.resolve(doc.export))
}

/// トレースの前に画像の長辺をこのピクセル数まで縮める（アプリの下絵と同じ。セルの色の平均には十分）。
const MAX_TRACE_SIDE: u32 = 2048;

/// 画像トレースの指定。
#[derive(Debug, Clone)]
pub struct TraceRequest {
    /// グリッドの種類（省略時は文書のまま）。
    pub grid_type: Option<GridType>,
    /// 密度（省略時は文書のまま。種類ごとの上限に丸める）。
    pub density: Option<u32>,
    /// 減色後の色数（0 で減色しない）。
    pub colors: usize,
    /// 白に近い背景を塗らない。
    pub ignore_white: bool,
    /// 指定した色だけに合わせる（`colors` より優先）。
    pub palette: Option<Vec<[u8; 3]>>,
    /// 編集中のレイヤーの上に新しいレイヤーを足して、そこへトレースする。
    pub new_layer: bool,
}

impl Default for TraceRequest {
    fn default() -> Self {
        Self {
            grid_type: None,
            density: None,
            colors: 6,
            ignore_white: true,
            palette: None,
            new_layer: false,
        }
    }
}

/// トレースの結果。
#[derive(Debug, Clone)]
pub struct TraceResult {
    pub filled: usize,
    pub colors: usize,
    pub warnings: Vec<String>,
}

impl TraceResult {
    pub fn text(&self) -> String {
        let mut s = format!(
            "画像をトレースし、{} マスを {} 色で塗りました。\n",
            self.filled, self.colors
        );
        for w in &self.warnings {
            s.push_str(&format!("警告: {w}\n"));
        }
        s
    }
}

/// PNG / JPEG / WebP / BMP のバイト列を RGBA に読み込む（大きい画像は縮める、圧縮爆弾を事前拒否）。
pub fn decode_image(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!(
            "画像データが大きすぎます（上限 {} MiB）",
            MAX_IMAGE_BYTES / (1024 * 1024)
        ));
    }
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("画像形式を判定できません: {e}"))?;
    let (w, h) = reader
        .into_dimensions()
        .map_err(|e| format!("画像サイズを読めません: {e}"))?;
    if w == 0 || h == 0 || w > MAX_IMAGE_DIMENSION || h > MAX_IMAGE_DIMENSION {
        return Err(format!(
            "画像サイズ {w}x{h} が許容範囲（1〜{MAX_IMAGE_DIMENSION}）外です"
        ));
    }
    let img = image::load_from_memory(bytes).map_err(|e| format!("画像を読めません: {e}"))?;
    let img = if img.width().max(img.height()) > MAX_TRACE_SIDE {
        img.resize(
            MAX_TRACE_SIDE,
            MAX_TRACE_SIDE,
            image::imageops::FilterType::Triangle,
        )
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    Ok((rgba.into_raw(), w, h))
}

/// 画像ファイルを RGBA に読み込む。
pub fn load_image(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{} を読めません: {e}", path.display()))?;
    if meta.len() > MAX_IMAGE_BYTES as u64 {
        return Err(format!(
            "{} のサイズが大きすぎます（上限 {} MiB）",
            path.display(),
            MAX_IMAGE_BYTES / (1024 * 1024)
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{} を読めません: {e}", path.display()))?;
    decode_image(&bytes)
}

/// `#rrggbb` の並びをトレース用のパレットにする。
pub fn parse_palette<'a>(
    colors: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<[u8; 3]>, String> {
    let mut out = Vec::new();
    for c in colors {
        let c = c.trim();
        if c.is_empty() {
            continue;
        }
        let [r, g, b, _] =
            parse_hex_color(c).ok_or_else(|| format!("色 {c:?} を読めません（#rrggbb 形式）"))?;
        out.push([r, g, b]);
    }
    if out.is_empty() {
        return Err("パレットに色がありません".into());
    }
    Ok(out)
}

/// 画像を文書の編集中のレイヤーへトレースする（そのレイヤーの今の塗りは置き換わる）。
///
/// グリッドの変更とレイヤーの追加はレシピの `grid`・`add_layer` 操作と同じ扱い
/// （ほかのレイヤーの絵は新しいグリッドへ写す）。
pub fn trace_into(
    doc: &mut Document,
    rgba: &[u8],
    width: u32,
    height: u32,
    req: &TraceRequest,
) -> Result<TraceResult, String> {
    if req.new_layer && doc.layer_count() >= gridmark_core::document::MAX_LAYERS {
        return Err(format!(
            "レイヤーはすでに最大の {} 枚あるため、新しいレイヤーへはトレースできません\
             （new_layer を外すと編集中のレイヤーを置き換えます）",
            gridmark_core::document::MAX_LAYERS
        ));
    }
    let mut ops = Vec::new();
    if req.grid_type.is_some() || req.density.is_some() {
        let mut op = serde_json::json!({"op": "grid"});
        if let Some(t) = req.grid_type {
            op["type"] = serde_json::to_value(t).map_err(|e| e.to_string())?;
        }
        if let Some(d) = req.density {
            op["density"] = d.into();
        }
        ops.push(op);
    }
    if req.new_layer {
        ops.push(serde_json::json!({"op": "add_layer", "name": "トレース"}));
    }
    let mut warnings = Vec::new();
    if !ops.is_empty() {
        let recipe = Recipe::from_value(serde_json::Value::Array(ops))?;
        warnings.extend(apply_recipe(doc, &recipe).warnings);
    }

    let ctx = GridContext::for_document(doc);
    let opts = TraceOptions {
        max_colors: req.colors,
        alpha_threshold: 128,
        ignore_white_bg: req.ignore_white,
        palette: req.palette.clone(),
        ..TraceOptions::default()
    };
    doc.fills = trace_rgba_to_fills(rgba, width, height, &ctx.cells, &doc.fills, &opts);

    let filled = ctx
        .cells
        .iter()
        .filter(|c| doc.fills.contains_key(&c.id))
        .count();
    let mut used: Vec<&String> = doc.fills.values().collect();
    used.sort();
    used.dedup();
    if filled == 0 {
        warnings.push(
            "塗れるマスがありませんでした（画像が白い背景だけなら ignore_white を外してください）"
                .into(),
        );
    }
    Ok(TraceResult {
        filled,
        colors: used.len(),
        warnings,
    })
}

/// 標準の Base64 をデコードする（MCP で画像データを受け取る用。空白・改行は無視）。
pub fn base64_decode(s: &str) -> Result<Vec<u8>, String> {
    // data:image/png;base64,... の形も受け付ける
    let s = s.split_once("base64,").map_or(s, |(_, rest)| rest);
    if s.len() > (MAX_IMAGE_BYTES / 3 + 1) * 4 + 1024 {
        return Err(format!(
            "Base64 データが大きすぎます（上限 {} MiB）",
            MAX_IMAGE_BYTES / (1024 * 1024)
        ));
    }
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut buf = 0u32;
    let mut bits = 0u32;
    let mut ended = false;
    for ch in s.bytes() {
        if ch.is_ascii_whitespace() {
            continue;
        }
        if ended {
            if ch == b'=' {
                continue;
            }
            return Err("Base64 パディング後に不正な文字があります".into());
        }
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => {
                ended = true;
                continue;
            }
            _ => return Err("Base64 として読めない文字があります".into()),
        };
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Ok(out)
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
    use super::*;

    #[test]
    fn base64_matches_rfc4648() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn base64_roundtrip() {
        for data in [
            &b""[..],
            b"f",
            b"fo",
            b"foo",
            b"foobar",
            &[0u8, 255, 128, 7, 9],
        ] {
            assert_eq!(base64_decode(&base64(data)).unwrap(), data);
        }
        assert_eq!(
            base64_decode("data:image/png;base64,Zm9v\nYmFy").unwrap(),
            b"foobar"
        );
        assert!(base64_decode("Zm9v*").is_err());
    }

    /// 左半分が赤・右半分が青の画像を四角 8 にトレースすると、左右で色が分かれる。
    #[test]
    fn trace_splits_two_color_image() {
        let (w, h) = (64u32, 64u32);
        let mut rgba = Vec::new();
        for _y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(if x < w / 2 {
                    &[255, 0, 0, 255]
                } else {
                    &[0, 0, 255, 255]
                });
            }
        }
        let mut doc = Document::default();
        let req = TraceRequest {
            grid_type: Some(GridType::Square),
            density: Some(16),
            colors: 2,
            new_layer: true,
            ..TraceRequest::default()
        };
        let r = trace_into(&mut doc, &rgba, w, h, &req).unwrap();
        assert_eq!(doc.grid.density, 16);
        assert_eq!(doc.layer_count(), 2);
        assert_eq!(r.filled, 256);
        assert_eq!(r.colors, 2);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let hexes: Vec<&String> = doc.fills.values().collect();
        assert!(hexes.iter().any(|c| c.as_str() == "#ff0000"));
        assert!(hexes.iter().any(|c| c.as_str() == "#0000ff"));

        // 3 枚あると新しいレイヤーへはトレースせず、文書も変えない
        doc.add_layer();
        assert_eq!(doc.layer_count(), 3);
        let before = doc.clone();
        let err = trace_into(&mut doc, &rgba, w, h, &req).unwrap_err();
        assert!(err.contains("最大"), "{err}");
        assert_eq!(doc, before);

        // パレット指定では、指定した色だけになる
        let mut doc2 = Document::default();
        let req2 = TraceRequest {
            palette: Some(parse_palette(["#111111", "#eeeeee"]).unwrap()),
            ..TraceRequest::default()
        };
        trace_into(&mut doc2, &rgba, w, h, &req2).unwrap();
        assert!(
            doc2.fills
                .values()
                .all(|c| c == "#111111" || c == "#eeeeee")
        );
    }
}
