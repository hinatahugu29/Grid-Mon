//! MCP ツールの引数パースと実行実装。

use gridmark_core::document::{Background, Document, Symmetry};
use gridmark_core::export_common::{CornerStyle, CornerTarget, SmoothMode, SmoothScope};
use gridmark_core::grids::{GridParams, GridType};
use gridmark_core::script::{Recipe, apply_recipe};
use serde_json::{Value, json};

use crate::common::{
    ExportSettings, GUIDE, MAX_EXPORT_SIZE, TraceRequest, base64, base64_decode, decode_image,
    export_favicon, export_kit, export_png, export_svg, load_image, parse_palette, render_png, report_text,
    summary, trace_into,
};

use super::session::Session;

pub(crate) const DEFAULT_PREVIEW_SIZE: u32 = 512;

pub(crate) fn text(s: &str) -> Value {
    json!({"type": "text", "text": s})
}

fn preview_image(session: &Session, settings: ExportSettings) -> Result<Value, String> {
    let png = render_png(&session.doc, settings)?;
    Ok(json!({"type": "image", "data": base64(&png), "mimeType": "image/png"}))
}

/// 比較画像の番号に使う 3×5 の数字（1〜6）。各行の下位 3 ビットが左から右の点。
const DIGITS: [[u8; 5]; 6] = [
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b110, 0b001, 0b010, 0b100, 0b111],
    [0b110, 0b001, 0b010, 0b001, 0b110],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b110, 0b001, 0b110],
    [0b011, 0b100, 0b110, 0b101, 0b010],
];

/// 複数の案を並べた比較画像（PNG）を作る。各案の左上に番号を描く。
fn compose_comparison(tiles: &[Vec<u8>], size: u32) -> Result<Vec<u8>, String> {
    use image::{Rgba, RgbaImage, imageops};
    const GAP: u32 = 8;
    let cols = tiles.len().min(3) as u32;
    let rows = (tiles.len() as u32).div_ceil(cols);
    let mut canvas = RgbaImage::from_pixel(
        cols * size + (cols + 1) * GAP,
        rows * size + (rows + 1) * GAP,
        Rgba([156, 163, 175, 255]),
    );
    for (i, png) in tiles.iter().enumerate() {
        let tile = image::load_from_memory(png)
            .map_err(|e| format!("プレビューの読み込みに失敗しました: {e}"))?
            .to_rgba8();
        let (x, y) = (
            GAP + (i as u32 % cols) * (size + GAP),
            GAP + (i as u32 / cols) * (size + GAP),
        );
        let mut bg = RgbaImage::from_pixel(size, size, Rgba([243, 244, 246, 255]));
        imageops::overlay(&mut bg, &tile, 0, 0);
        imageops::replace(&mut canvas, &bg, x as i64, y as i64);
        // 番号（濃い四角に白い数字）
        let scale = (size / 64).max(2);
        let (bw, bh) = (5 * scale, 7 * scale);
        for dy in 0..bh {
            for dx in 0..bw {
                canvas.put_pixel(x + dx, y + dy, Rgba([17, 24, 39, 255]));
            }
        }
        for (row, bits) in DIGITS[i.min(5)].iter().enumerate() {
            for col in 0..3u32 {
                if bits >> (2 - col) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            canvas.put_pixel(
                                x + (col + 1) * scale + sx,
                                y + (row as u32 + 1) * scale + sy,
                                Rgba([255, 255, 255, 255]),
                            );
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    canvas
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|e| format!("比較画像の作成に失敗しました: {e}"))?;
    Ok(out)
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

/// 0 以上の整数の引数。数字だけの文字列（"16"）や 16.0 も受け付け、それ以外の値はエラーにする。
pub(crate) fn arg_u64(args: &Value, key: &str) -> Result<Option<u64>, String> {
    let v = match args.get(key) {
        None | Some(Value::Null) => return Ok(None),
        Some(v) => v,
    };
    let parsed = match v {
        Value::Number(n) => n.as_u64().or_else(|| {
            n.as_f64()
                .filter(|f| *f >= 0.0 && f.fract() == 0.0 && *f <= u32::MAX as f64)
                .map(|f| f as u64)
        }),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    };
    parsed
        .map(Some)
        .ok_or_else(|| format!("{key} は 0 以上の整数で指定してください（受け取った値: {v}）"))
}

/// 真偽値の引数。"true" / "false" の文字列も受け付ける。
pub(crate) fn arg_bool(args: &Value, key: &str) -> Result<Option<bool>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(Value::String(s)) if s.eq_ignore_ascii_case("true") => Ok(Some(true)),
        Some(Value::String(s)) if s.eq_ignore_ascii_case("false") => Ok(Some(false)),
        Some(v) => Err(format!(
            "{key} は true か false で指定してください（受け取った値: {v}）"
        )),
    }
}

fn parse_enum<T: serde::de::DeserializeOwned>(
    args: &Value,
    key: &str,
) -> Result<Option<T>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|_| format!("{key} の値 {v} は使えません")),
    }
}

fn arg_f64(args: &Value, key: &str) -> Result<Option<f64>, String> {
    let v = match args.get(key) {
        None | Some(Value::Null) => return Ok(None),
        Some(v) => v,
    };
    let parsed = match v {
        Value::Number(n) => n.as_f64().filter(|f| f.is_finite()),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    };
    parsed
        .map(Some)
        .ok_or_else(|| format!("{key} は数値で指定してください（受け取った値: {v}）"))
}

/// 範囲外の数値を丸める。丸めたときは、渡した側（AI）が気づけるよう警告文を残す。
fn clamp_noted(key: &str, v: u64, min: u64, max: u64, notes: &mut Vec<String>) -> u64 {
    let c = v.clamp(min, max);
    if c != v {
        notes.push(format!(
            "{key} {v} は範囲外のため {c} にしました（{min}〜{max}）"
        ));
    }
    c
}

/// 警告を本文の先頭に付ける（読み飛ばされないように）。
fn with_notes(body: String, notes: &[String]) -> String {
    if notes.is_empty() {
        return body;
    }
    let head: Vec<String> = notes.iter().map(|n| format!("警告: {n}")).collect();
    format!("{}\n\n{body}", head.join("\n"))
}

fn parse_export_settings(
    args: &Value,
    default_size: u32,
    max_size: u32,
    notes: &mut Vec<String>,
) -> Result<ExportSettings, String> {
    Ok(ExportSettings {
        size: match arg_u64(args, "size")? {
            Some(s) => clamp_noted("size", s, 16, max_size as u64, notes) as u32,
            None => default_size,
        },
        trim: arg_bool(args, "trim")?,
        padding: arg_f64(args, "padding")?,
        gap: arg_f64(args, "gap")?,
        corner: arg_f64(args, "corner")?,
        corner_style: parse_enum::<CornerStyle>(args, "corner_style")?,
        corner_target: parse_enum::<CornerTarget>(args, "corner_target")?,
        merge_same_color: arg_bool(args, "merge_same_color")?,
        layer_groups: arg_bool(args, "layer_groups")?,
        smooth_mode: parse_enum::<SmoothMode>(args, "smooth_mode")?,
        smooth_scope: parse_enum::<SmoothScope>(args, "smooth_scope")?,
        smooth_strength: arg_f64(args, "smooth_strength")?,
    })
}

pub(crate) fn call_tool(
    session: &mut Session,
    name: &str,
    args: &Value,
) -> Result<Vec<Value>, String> {
    match name {
        "get_guide" => Ok(vec![text(GUIDE)]),
        "new_document" => {
            let mut notes = Vec::new();
            let mut doc = Document::default();
            if let Some(t) = parse_enum::<GridType>(args, "grid_type")? {
                doc.grid.grid_type = t;
            }
            if let Some(d) = arg_u64(args, "density")? {
                let (min, max) = (
                    GridParams::MIN_DENSITY as u64,
                    doc.grid.max_density() as u64,
                );
                doc.grid.density = clamp_noted("density", d, min, max, &mut notes) as u32;
            }
            if let Some(s) = parse_enum::<Symmetry>(args, "symmetry")? {
                doc.symmetry = s;
            }
            if let Some(b) = parse_enum::<Background>(args, "background")? {
                doc.background = b;
            }
            session.push_undo();
            session.doc = doc;
            session.path = None;
            Ok(vec![text(&with_notes(
                format!("新しい文書を作りました。\n\n{}", summary(&session.doc, 0)),
                &notes,
            ))])
        }
        "open_document" => {
            let raw = arg_str(args, "path").ok_or("path が必要です")?;
            let path = session.resolve_path(raw, true)?;
            let doc = Document::load_from_file(&path)?;
            session.push_undo();
            session.doc = doc;
            session.path = Some(path.clone());
            Ok(vec![text(&format!(
                "{} を開きました。\n\n{}",
                path.display(),
                summary(&session.doc, 0)
            ))])
        }
        "apply_recipe" => {
            let mut value = args.clone();
            let preview = arg_bool(args, "preview")?.unwrap_or(false);
            if let Some(o) = value.as_object_mut() {
                o.remove("preview");
            }
            let recipe = Recipe::from_value(value)?;
            let before = session.snapshot();
            let report = apply_recipe(&mut session.doc, &recipe);
            session.push_undo_if_changed(before);
            let body = format!("{}\n{}", report_text(&report), summary(&session.doc, 0));
            let mut content = vec![text(&body)];
            if preview {
                content.push(preview_image(
                    session,
                    ExportSettings {
                        size: DEFAULT_PREVIEW_SIZE,
                        ..ExportSettings::default()
                    },
                )?);
            }
            Ok(content)
        }
        "compare_recipes" => {
            let variants = args
                .get("variants")
                .and_then(Value::as_array)
                .ok_or("variants に案（レシピ）の配列を指定してください")?;
            if variants.is_empty() || variants.len() > 6 {
                return Err(format!(
                    "variants は 1〜6 個にしてください（受け取った数: {}）",
                    variants.len()
                ));
            }
            let mut notes = Vec::new();
            let size = match arg_u64(args, "size")? {
                Some(s) => clamp_noted("size", s, 64, 512, &mut notes) as u32,
                None => 256,
            };
            let mut tiles = Vec::with_capacity(variants.len());
            let mut lines = Vec::new();
            for (i, v) in variants.iter().enumerate() {
                let mut value = v.clone();
                if let Some(o) = value.as_object_mut() {
                    o.remove("preview");
                }
                let recipe =
                    Recipe::from_value(value).map_err(|e| format!("案 {}: {e}", i + 1))?;
                let mut doc = session.doc.clone();
                let report = apply_recipe(&mut doc, &recipe);
                tiles.push(render_png(
                    &doc,
                    ExportSettings {
                        size,
                        ..ExportSettings::default()
                    },
                )?);
                let colors: Vec<String> = doc
                    .used_colors_in_grid(&doc.generate_cells())
                    .into_iter()
                    .map(|(c, n)| format!("{c}×{n}"))
                    .collect();
                lines.push(format!(
                    "案 {}: グリッド {} / 密度 {} / 使用色 {}\n{}",
                    i + 1,
                    serde_json::to_value(doc.grid.grid_type)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or_default(),
                    doc.grid.density,
                    if colors.is_empty() { "なし".to_string() } else { colors.join(", ") },
                    report_text(&report).trim_end()
                ));
            }
            let png = compose_comparison(&tiles, size)?;
            let body = format!(
                "{} 案を並べました（左上から右へ、番号順。作業中の文書は変えていません）。\n\
                 選んだ案は、同じレシピを apply_recipe で適用してください。\n\n{}",
                variants.len(),
                lines.join("\n\n")
            );
            Ok(vec![
                text(&with_notes(body, &notes)),
                json!({"type": "image", "data": base64(&png), "mimeType": "image/png"}),
            ])
        }
        "trace_image" => {
            let (rgba, w, h) = match (arg_str(args, "path"), arg_str(args, "data")) {
                (Some(p), _) => {
                    let path = session.resolve_path(p, true)?;
                    load_image(&path)?
                }
                (None, Some(d)) => decode_image(&base64_decode(d)?)?,
                (None, None) => return Err("path か data のどちらかを指定してください".into()),
            };
            let mut notes = Vec::new();
            let grid_type = parse_enum::<GridType>(args, "grid_type")?;
            let max = grid_type
                .unwrap_or(session.doc.grid.grid_type)
                .max_density() as u64;
            let mut req = TraceRequest {
                grid_type,
                density: arg_u64(args, "density")?.map(|d| {
                    clamp_noted(
                        "density",
                        d,
                        GridParams::MIN_DENSITY as u64,
                        max,
                        &mut notes,
                    ) as u32
                }),
                new_layer: arg_bool(args, "new_layer")?.unwrap_or(false),
                ..TraceRequest::default()
            };
            if let Some(c) = arg_u64(args, "colors")? {
                req.colors = clamp_noted("colors", c, 0, 64, &mut notes) as usize;
            }
            if let Some(b) = arg_bool(args, "ignore_white")? {
                req.ignore_white = b;
            }
            if let Some(p) = args.get("palette").filter(|p| !p.is_null()) {
                let list = p
                    .as_array()
                    .ok_or("palette は色（#rrggbb）の配列で指定してください")?;
                let mut strs = Vec::with_capacity(list.len());
                for item in list {
                    let s = item
                        .as_str()
                        .ok_or_else(|| format!("palette の要素は文字列で指定してください: {item}"))?;
                    strs.push(s);
                }
                req.palette = Some(parse_palette(strs)?);
            }
            let preview = arg_bool(args, "preview")?.unwrap_or(true);
            let before = session.snapshot();
            let result = match trace_into(&mut session.doc, &rgba, w, h, &req) {
                Ok(r) => r,
                Err(e) => {
                    session.restore(before);
                    return Err(e);
                }
            };
            session.push_undo_if_changed(before);
            let mut content = vec![text(&with_notes(
                format!("{}\n{}", result.text(), summary(&session.doc, 0)),
                &notes,
            ))];
            if preview {
                content.push(preview_image(
                    session,
                    ExportSettings {
                        size: DEFAULT_PREVIEW_SIZE,
                        ..ExportSettings::default()
                    },
                )?);
            }
            Ok(content)
        }
        "render_preview" => {
            let mut notes = Vec::new();
            let settings = parse_export_settings(args, DEFAULT_PREVIEW_SIZE, 2048, &mut notes)?;
            Ok(vec![
                preview_image(session, settings)?,
                text(&with_notes(summary(&session.doc, 0), &notes)),
            ])
        }
        "describe" => {
            let mut notes = Vec::new();
            let n = match arg_u64(args, "text_size")? {
                Some(v) => clamp_noted("text_size", v, 0, 96, &mut notes) as usize,
                None => 0,
            };
            Ok(vec![text(&with_notes(summary(&session.doc, n), &notes))])
        }
        "undo" => match session.history.undo(session.snapshot()) {
            Some(prev) => {
                session.restore(prev);
                Ok(vec![text(&format!(
                    "1 つ前の状態に戻しました。\n\n{}",
                    summary(&session.doc, 0)
                ))])
            }
            None => Err("取り消せる操作がありません".into()),
        },
        "redo" => match session.history.redo(session.snapshot()) {
            Some(next) => {
                session.restore(next);
                Ok(vec![text(&format!(
                    "取り消した操作をやり直しました。\n\n{}",
                    summary(&session.doc, 0)
                ))])
            }
            None => Err("やり直せる操作がありません".into()),
        },
        "save_document" => {
            let path = match arg_str(args, "path") {
                Some(p) => session.resolve_path(p, false)?,
                None => session
                    .path
                    .clone()
                    .ok_or("path を指定してください（まだ保存先がありません）")?,
            };
            session.doc.save_to_file(&path)?;
            session.path = Some(path.clone());
            Ok(vec![text(&format!("保存しました: {}", path.display()))])
        }
        "export" => {
            let raw = arg_str(args, "path").ok_or("path が必要です")?;
            let path = session.resolve_path(raw, false)?;
            let format = arg_str(args, "format")
                .map(str::to_ascii_lowercase)
                .or_else(|| {
                    path.extension()
                        .and_then(|e| e.to_str())
                        .map(str::to_ascii_lowercase)
                })
                .ok_or("format（svg / png / favicon / kit）を指定してください")?;
            let mut notes = Vec::new();
            let settings = parse_export_settings(args, 1024, MAX_EXPORT_SIZE, &mut notes)?;
            match format.as_str() {
                "svg" => export_svg(&session.doc, &path, settings)?,
                "png" => export_png(&session.doc, &path, settings)?,
                "favicon" => {
                    let files = export_favicon(&session.doc, &path, settings)?;
                    return Ok(vec![text(&with_notes(
                        format!(
                            "favicon 一式（{} ファイル）を書き出しました: {}",
                            files.len(),
                            path.display()
                        ),
                        &notes,
                    ))]);
                }
                "kit" => {
                    let files = export_kit(&session.doc, &path, settings)?;
                    return Ok(vec![text(&with_notes(
                        format!(
                            "バリエーション一式（{} ファイル）を書き出しました: {}\n{}",
                            files.len(),
                            path.display(),
                            files.join(", ")
                        ),
                        &notes,
                    ))]);
                }
                other => {
                    return Err(format!(
                        "format {other} には対応していません（svg / png / favicon / kit）"
                    ));
                }
            }
            Ok(vec![text(&with_notes(
                format!("書き出しました: {}", path.display()),
                &notes,
            ))])
        }
        other => Err(format!("不明なツール: {other}")),
    }
}
