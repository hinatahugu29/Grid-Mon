//! MCP（Model Context Protocol）サーバー。標準入出力で 1 行 1 メッセージの JSON-RPC 2.0 を話す。
//!
//! AI クライアント（Claude Desktop / Claude Code など）から、文書の作成・レシピの適用・
//! プレビュー画像の取得・保存を行える。サーバーは 1 つの「作業中の文書」を持ち、
//! レシピを適用するたびに Undo 用の履歴を積む。
//!
//! 標準出力はプロトコル専用のため、ログは標準エラーへ出す。

use std::io::{BufRead, Write};
use std::path::PathBuf;

use gridmark_core::document::{Background, Document, History, Symmetry};
use gridmark_core::export_common::{CornerStyle, CornerTarget, SmoothMode, SmoothScope};
use gridmark_core::grids::{GridParams, GridType};
use gridmark_core::script::{Recipe, apply_recipe};
use serde_json::{Value, json};

use crate::common::{
    ExportSettings, GUIDE, TraceRequest, base64, base64_decode, decode_image, export_favicon,
    export_png, export_svg, load_image, parse_palette, render_png, report_text, summary,
    trace_into,
};

const SUPPORTED_PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_UNDO: usize = 50;
const DEFAULT_PREVIEW_SIZE: u32 = 512;

const INSTRUCTIONS: &str = "Grid-Mon はグリッドのマスを塗ってロゴを作るツールです。\
最初に get_guide でレシピ（操作スクリプト）の書き方を読んでください。\
座標は描画領域に対する 0〜1 の割合です。apply_recipe で描き、render_preview で画像を見て確認・修正し、\
save_document で Grid-Mon アプリで開ける保存ファイルに書き出します。\
画像（画像生成 AI の絵など）から作るときは trace_image でグリッドへ取り込み、apply_recipe で描き足します。";

struct Session {
    doc: Document,
    path: Option<PathBuf>,
    history: History<Document>,
}

impl Session {
    fn new() -> Self {
        Self {
            doc: Document::default(),
            path: None,
            history: History::new(MAX_UNDO),
        }
    }

    fn push_undo(&mut self) {
        self.history.push(self.doc.clone());
    }
}

/// サーバーを起動し、標準入力が閉じるまで処理する。
pub fn serve() {
    let mut session = Session::new();
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        // Windows PowerShell からパイプで渡すと先頭に BOM が付くことがあるため読み飛ばす
        let line = line.trim_start_matches('\u{feff}');
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(line) {
            Ok(msg) => handle_message(&mut session, &msg),
            Err(e) => Some(error_response(
                Value::Null,
                -32700,
                &format!("parse error: {e}"),
            )),
        };
        if let Some(resp) = response {
            let _ = writeln!(stdout, "{resp}");
            let _ = stdout.flush();
        }
    }
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// 1 つのメッセージを処理する。通知（id なし）には応答しない。
fn handle_message(session: &mut Session, msg: &Value) -> Option<Value> {
    if let Some(batch) = msg.as_array() {
        let out: Vec<Value> = batch
            .iter()
            .filter_map(|m| handle_message(session, m))
            .collect();
        return (!out.is_empty()).then_some(Value::Array(out));
    }
    let id = msg.get("id").cloned()?;
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(SUPPORTED_PROTOCOLS[0]);
            let version = SUPPORTED_PROTOCOLS
                .iter()
                .find(|v| **v == requested)
                .copied()
                .unwrap_or(SUPPORTED_PROTOCOLS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "grid-mon", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tool_list()}),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call_tool(session, name, &args) {
                Ok(content) => json!({"content": content, "isError": false}),
                Err(msg) => json!({"content": [text(&msg)], "isError": true}),
            }
        }
        "resources/list" => json!({"resources": []}),
        "prompts/list" => json!({"prompts": []}),
        _ => {
            return Some(error_response(
                id,
                -32601,
                &format!("method not found: {method}"),
            ));
        }
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn text(s: &str) -> Value {
    json!({"type": "text", "text": s})
}

fn enum_values<T: serde::Serialize>(all: &[T]) -> Vec<Value> {
    all.iter()
        .filter_map(|v| serde_json::to_value(v).ok())
        .collect()
}

fn tool_list() -> Value {
    let grid_types = enum_values(&GridType::ALL);
    let symmetries = enum_values(&Symmetry::ALL);
    let backgrounds = enum_values(&Background::ALL);
    let corner_styles = enum_values(&CornerStyle::ALL);
    let corner_targets = enum_values(&CornerTarget::ALL);
    let smooth_modes = enum_values(&SmoothMode::ALL);
    let smooth_scopes = enum_values(&SmoothScope::ALL);
    json!([
        {
            "name": "get_guide",
            "description": "レシピ（操作スクリプト）の書き方・座標の考え方・作例をまとめた説明書を返す。最初に一度読むこと。",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "new_document",
            "description": "作業中の文書を新しくする（Undo で戻せる）。",
            "inputSchema": {"type": "object", "properties": {
                "grid_type": {"type": "string", "enum": grid_types, "description": "グリッドの種類（既定 square）"},
                "density": {"type": "integer", "minimum": GridParams::MIN_DENSITY, "maximum": GridParams::MAX_DENSITY, "description": "密度（既定 8）。上限は種類ごと: square・hex・polar・brick は 256、diamond・octagon は 192、tri・iso は 160、diag は 128、circleinsquare は 112、trihex・sunburst・nested は 96、overlap・flower・rosette は 48、rings は 32（超えた値は丸める）"},
                "symmetry": {"type": "string", "enum": symmetries},
                "background": {"type": "string", "enum": backgrounds}
            }}
        },
        {
            "name": "open_document",
            "description": "Grid-Mon の保存ファイル（JSON）を開いて作業中の文書にする。",
            "inputSchema": {"type": "object", "properties": {
                "path": {"type": "string"}
            }, "required": ["path"]}
        },
        {
            "name": "apply_recipe",
            "description": "作業中の文書にレシピを適用する（差分として描き足す。Undo で戻せる）。引数はレシピそのもの（ops は必須、grid / symmetry / background / color は任意）。座標は描画領域に対する 0〜1 の割合（左上 [0,0]、右下 [1,1]）。主な op: rect {from,to}、ellipse {from,to}、circle {center,radius}、line {points}、point {at,size}、bucket {at}、text {rows,legend,region}、erase は各 op に \"erase\": true。どの op にも color（#rrggbb）を付けられる。詳しくは get_guide。結果の要約と文字の図を返し、警告があれば書き方を見直す。preview を true にするとプレビュー画像も返す。",
            "inputSchema": {"type": "object", "properties": {
                "ops": {"type": "array", "items": {"type": "object"}, "description": "操作の配列。各要素は {\"op\": \"rect\", ...} の形。書き方は get_guide を参照"},
                "grid": {"type": "object", "properties": {"type": {"type": "string", "enum": grid_types}, "density": {"type": "integer"}}},
                "symmetry": {"type": "string", "enum": symmetries},
                "background": {"type": "string", "enum": backgrounds},
                "color": {"type": "string", "description": "最初の描画色 #rrggbb"},
                "export": {"type": "object", "description": "書き出し設定（smooth_mode, smooth_scope, smooth_strength, corner, corner_style, corner_target, gap, trim, padding, merge_same_color, layer_groups）"},
                "guides": {"type": "array", "items": {"type": "object"}, "description": "作図ガイド図形（kind: circle/rect/line/polygon、0〜1 座標）。交差領域がそのまま塗れるセルになる"},
                "guides_only": {"type": "boolean", "description": "true にするとベースグリッドを使わず作図ガイドだけで分割する（Logo Grid モード）"},
                "preview": {"type": "boolean", "description": "true ならプレビュー画像も返す"}
            }, "required": ["ops"]}
        },
        {
            "name": "trace_image",
            "description": "画像（PNG / JPEG / WebP / BMP）を作業中の文書のグリッドへトレースし、マスの色に落とし込む（Undo で戻せる）。画像生成 AI の絵をモザイク画やロゴ風の図にするときに使う。編集中のレイヤーの塗りは置き換わる（new_layer で別レイヤーにできる）。結果の要約とプレビュー画像を返す。",
            "inputSchema": {"type": "object", "properties": {
                "path": {"type": "string", "description": "画像ファイルのパス（path か data のどちらかが必要）"},
                "data": {"type": "string", "description": "画像の Base64（data:image/png;base64,... の形も可）"},
                "grid_type": {"type": "string", "enum": grid_types, "description": "グリッドの種類（省略時は今のまま）"},
                "density": {"type": "integer", "minimum": GridParams::MIN_DENSITY, "maximum": GridParams::MAX_DENSITY, "description": "密度（省略時は今のまま）。画像に近づけるなら 128〜256（square・hex・polar・brick が 256 まで）、ロゴ風なら 24〜64"},
                "colors": {"type": "integer", "minimum": 0, "maximum": 64, "description": "減色後の色数（既定 6、0 で減色しない）。ロゴ・ポスター風なら 3〜8"},
                "palette": {"type": "array", "items": {"type": "string"}, "description": "この色（#rrggbb）だけに合わせる。colors より優先"},
                "ignore_white": {"type": "boolean", "description": "白に近い背景を塗らない（既定 true）"},
                "new_layer": {"type": "boolean", "description": "新しいレイヤーを足してそこへトレースする（既定 false）"},
                "preview": {"type": "boolean", "description": "プレビュー画像も返す（既定 true）"}
            }}
        },
        {
            "name": "render_preview",
            "description": "作業中の文書のプレビュー画像（PNG）と要約を返す。",
            "inputSchema": {"type": "object", "properties": {
                "size": {"type": "integer", "minimum": 64, "maximum": 2048, "description": "一辺のピクセル数（既定 512）"},
                "trim": {"type": "boolean", "description": "塗った範囲に合わせて切り抜く"},
                "padding": {"type": "number", "minimum": 0.0, "maximum": 0.5, "description": "トリム時の余白割合"},
                "corner": {"type": "number", "minimum": 0.0, "maximum": 4.0, "description": "角丸・フィレット半径（セル一辺に対する倍率）"},
                "corner_style": {"type": "string", "enum": corner_styles, "description": "角の形状（round / chamfer）"},
                "corner_target": {"type": "string", "enum": corner_targets, "description": "角の対象（both / outer / inner）"},
                "gap": {"type": "number", "minimum": 0.0, "maximum": 0.4, "description": "セル間の隙間割合"},
                "merge_same_color": {"type": "boolean", "description": "同色の隣接セルを結合して角丸するか"},
                "smooth_mode": {"type": "string", "enum": smooth_modes, "description": "外殻スムージング方式（off / diagonal / curve）"},
                "smooth_scope": {"type": "string", "enum": smooth_scopes, "description": "スムージング範囲（outer / all）"},
                "smooth_strength": {"type": "number", "minimum": 0.0, "maximum": 1.0, "description": "スムージング強さ（既定 0.5）"}
            }}
        },
        {
            "name": "describe",
            "description": "作業中の文書の要約（グリッド・対称・使用色・塗りの範囲・レイヤー）と文字の図を返す。",
            "inputSchema": {"type": "object", "properties": {
                "text_size": {"type": "integer", "description": "文字の図の一辺の文字数（0 で既定）"}
            }}
        },
        {
            "name": "undo",
            "description": "直前の new_document / open_document / apply_recipe / trace_image を取り消す。",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "redo",
            "description": "直前の undo をやり直す。",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "save_document",
            "description": "作業中の文書を Grid-Mon アプリで開ける保存ファイル（JSON）に書き出す。path を省略すると前回のパスに保存する。",
            "inputSchema": {"type": "object", "properties": {
                "path": {"type": "string"}
            }}
        },
        {
            "name": "export",
            "description": "作業中の文書を SVG / PNG / favicon 一式に書き出す。",
            "inputSchema": {"type": "object", "properties": {
                "path": {"type": "string", "description": "出力先ファイルパス（format が favicon のときは出力先ディレクトリ）"},
                "format": {"type": "string", "enum": ["svg", "png", "favicon"], "description": "省略時は拡張子から判断"},
                "size": {"type": "integer", "description": "PNG の一辺のピクセル数（既定 1024）"},
                "trim": {"type": "boolean"},
                "padding": {"type": "number", "minimum": 0.0, "maximum": 0.5},
                "corner": {"type": "number", "minimum": 0.0, "maximum": 4.0},
                "corner_style": {"type": "string", "enum": corner_styles},
                "corner_target": {"type": "string", "enum": corner_targets},
                "gap": {"type": "number", "minimum": 0.0, "maximum": 0.4},
                "merge_same_color": {"type": "boolean"},
                "layer_groups": {"type": "boolean", "description": "SVG をレイヤーごとに <g> で分ける"},
                "smooth_mode": {"type": "string", "enum": smooth_modes},
                "smooth_scope": {"type": "string", "enum": smooth_scopes},
                "smooth_strength": {"type": "number", "minimum": 0.0, "maximum": 1.0}
            }, "required": ["path"]}
        }
    ])
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

/// 0 以上の整数の引数。数字だけの文字列（"16"）や 16.0 も受け付け、それ以外の値はエラーにする
/// （黙って無視すると、AI が指定したつもりの値が効かない理由に気づけないため）。
fn arg_u64(args: &Value, key: &str) -> Result<Option<u64>, String> {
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
fn arg_bool(args: &Value, key: &str) -> Result<Option<bool>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(Value::String(s)) if s.eq_ignore_ascii_case("true") => Ok(Some(true)),
        Some(Value::String(s)) if s.eq_ignore_ascii_case("false") => Ok(Some(false)),
        Some(v) => Err(format!("{key} は true か false で指定してください（受け取った値: {v}）")),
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

fn parse_export_settings(args: &Value, default_size: u32, max_size: u32) -> Result<ExportSettings, String> {
    Ok(ExportSettings {
        size: arg_u64(args, "size")?.map_or(default_size, |s| s.clamp(16, max_size as u64) as u32),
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

fn preview_content(session: &Session, settings: ExportSettings) -> Result<Vec<Value>, String> {
    let png = render_png(&session.doc, settings)?;
    Ok(vec![
        json!({"type": "image", "data": base64(&png), "mimeType": "image/png"}),
        text(&summary(&session.doc, 0)),
    ])
}

fn call_tool(session: &mut Session, name: &str, args: &Value) -> Result<Vec<Value>, String> {
    match name {
        "get_guide" => Ok(vec![text(GUIDE)]),
        "new_document" => {
            let mut doc = Document::default();
            if let Some(t) = parse_enum::<GridType>(args, "grid_type")? {
                doc.grid.grid_type = t;
            }
            if let Some(d) = arg_u64(args, "density")? {
                doc.grid.density = d.min(u32::MAX as u64) as u32;
                doc.grid.density = doc.grid.clamped_density();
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
            Ok(vec![text(&format!(
                "新しい文書を作りました。\n\n{}",
                summary(&session.doc, 0)
            ))])
        }
        "open_document" => {
            let path = PathBuf::from(arg_str(args, "path").ok_or("path が必要です")?);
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
            let before = session.doc.clone();
            let report = apply_recipe(&mut session.doc, &recipe);
            if session.doc != before {
                session.history.push(before);
            }
            let body = format!("{}\n{}", report_text(&report), summary(&session.doc, 0));
            let mut content = vec![text(&body)];
            if preview {
                let png = render_png(
                    &session.doc,
                    ExportSettings {
                        size: DEFAULT_PREVIEW_SIZE,
                        ..ExportSettings::default()
                    },
                )?;
                content
                    .push(json!({"type": "image", "data": base64(&png), "mimeType": "image/png"}));
            }
            Ok(content)
        }
        "trace_image" => {
            let (rgba, w, h) = match (arg_str(args, "path"), arg_str(args, "data")) {
                (Some(p), _) => load_image(p.as_ref())?,
                (None, Some(d)) => decode_image(&base64_decode(d)?)?,
                (None, None) => return Err("path か data のどちらかを指定してください".into()),
            };
            let mut req = TraceRequest {
                grid_type: parse_enum::<GridType>(args, "grid_type")?,
                density: arg_u64(args, "density")?.map(|d| d.min(u32::MAX as u64) as u32),
                new_layer: arg_bool(args, "new_layer")?.unwrap_or(false),
                ..TraceRequest::default()
            };
            if let Some(c) = arg_u64(args, "colors")? {
                req.colors = c.min(64) as usize;
            }
            if let Some(b) = arg_bool(args, "ignore_white")? {
                req.ignore_white = b;
            }
            if let Some(p) = args.get("palette").filter(|p| !p.is_null()) {
                let list = p
                    .as_array()
                    .ok_or("palette は色（#rrggbb）の配列で指定してください")?;
                req.palette = Some(parse_palette(list.iter().filter_map(Value::as_str))?);
            }
            let preview = arg_bool(args, "preview")?.unwrap_or(true);
            let before = session.doc.clone();
            let result = match trace_into(&mut session.doc, &rgba, w, h, &req) {
                Ok(r) => r,
                Err(e) => {
                    session.doc = before;
                    return Err(e);
                }
            };
            if session.doc != before {
                session.history.push(before);
            }
            let mut content = vec![text(&format!(
                "{}\n{}",
                result.text(),
                summary(&session.doc, 0)
            ))];
            if preview {
                let png = render_png(
                    &session.doc,
                    ExportSettings {
                        size: DEFAULT_PREVIEW_SIZE,
                        ..ExportSettings::default()
                    },
                )?;
                content
                    .push(json!({"type": "image", "data": base64(&png), "mimeType": "image/png"}));
            }
            Ok(content)
        }
        "render_preview" => {
            let settings = parse_export_settings(args, DEFAULT_PREVIEW_SIZE, 2048)?;
            preview_content(session, settings)
        }
        "describe" => {
            let n = arg_u64(args, "text_size")?.unwrap_or(0).min(1000) as usize;
            Ok(vec![text(&summary(&session.doc, n))])
        }
        "undo" => match session.history.undo(session.doc.clone()) {
            Some(prev) => {
                session.doc = prev;
                Ok(vec![text(&format!(
                    "1 つ前の状態に戻しました。\n\n{}",
                    summary(&session.doc, 0)
                ))])
            }
            None => Err("取り消せる操作がありません".into()),
        },
        "redo" => match session.history.redo(session.doc.clone()) {
            Some(next) => {
                session.doc = next;
                Ok(vec![text(&format!(
                    "取り消した操作をやり直しました。\n\n{}",
                    summary(&session.doc, 0)
                ))])
            }
            None => Err("やり直せる操作がありません".into()),
        },
        "save_document" => {
            let path = match arg_str(args, "path") {
                Some(p) => PathBuf::from(p),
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
            let path = PathBuf::from(arg_str(args, "path").ok_or("path が必要です")?);
            let format = arg_str(args, "format")
                .map(str::to_ascii_lowercase)
                .or_else(|| {
                    path.extension()
                        .and_then(|e| e.to_str())
                        .map(str::to_ascii_lowercase)
                })
                .ok_or("format（svg / png / favicon）を指定してください")?;
            let settings = parse_export_settings(args, 1024, 8192)?;
            match format.as_str() {
                "svg" => export_svg(&session.doc, &path, settings)?,
                "png" => export_png(&session.doc, &path, settings)?,
                "favicon" => {
                    let files = export_favicon(&session.doc, &path, settings)?;
                    return Ok(vec![text(&format!(
                        "favicon 一式（{} ファイル）を書き出しました: {}",
                        files.len(),
                        path.display()
                    ))]);
                }
                other => {
                    return Err(format!(
                        "format {other} には対応していません（svg / png / favicon）"
                    ));
                }
            }
            Ok(vec![text(&format!("書き出しました: {}", path.display()))])
        }
        other => Err(format!("不明なツール: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(session: &mut Session, id: i64, method: &str, params: Value) -> Value {
        handle_message(
            session,
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
        )
        .expect("response")
    }

    #[test]
    fn handshake_list_and_apply() {
        let mut s = Session::new();
        let init = call(
            &mut s,
            1,
            "initialize",
            json!({"protocolVersion": "2025-03-26"}),
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert!(
            handle_message(
                &mut s,
                &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
            )
            .is_none()
        );

        let list = call(&mut s, 2, "tools/list", json!({}));
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"apply_recipe") && names.contains(&"render_preview"));

        let applied = call(
            &mut s,
            3,
            "tools/call",
            json!({"name": "apply_recipe", "arguments": {
                "color": "#ff0000",
                "ops": [{"op": "rect", "from": [0, 0], "to": [0.5, 0.5]}],
                "preview": true
            }}),
        );
        assert_eq!(applied["result"]["isError"], false);
        let content = applied["result"]["content"].as_array().unwrap();
        assert!(content[0]["text"].as_str().unwrap().contains("#ff0000"));
        assert_eq!(content[1]["type"], "image");
        assert_eq!(s.doc.fills.len(), 16);

        let undone = call(
            &mut s,
            4,
            "tools/call",
            json!({"name": "undo", "arguments": {}}),
        );
        assert_eq!(undone["result"]["isError"], false);
        assert!(s.doc.fills.is_empty());

        let redone = call(
            &mut s,
            40,
            "tools/call",
            json!({"name": "redo", "arguments": {}}),
        );
        assert_eq!(redone["result"]["isError"], false);
        assert_eq!(s.doc.fills.len(), 16);

        let undone2 = call(
            &mut s,
            41,
            "tools/call",
            json!({"name": "undo", "arguments": {}}),
        );
        assert_eq!(undone2["result"]["isError"], false);
        assert!(s.doc.fills.is_empty());

        let bad = call(
            &mut s,
            5,
            "tools/call",
            json!({"name": "apply_recipe", "arguments": {"ops": [{"op": "nope"}]}}),
        );
        assert_eq!(bad["result"]["isError"], true);

        let missing = call(&mut s, 6, "no/such", json!({}));
        assert_eq!(missing["error"]["code"], -32601);
    }

    #[test]
    fn integer_and_bool_arguments_are_strict() {
        let a = json!({"n": 16, "f": 16.0, "s": " 24 ", "neg": -1, "frac": 1.5, "word": "abc", "b": true, "bs": "false", "bn": 1});
        assert_eq!(arg_u64(&a, "n").unwrap(), Some(16));
        assert_eq!(arg_u64(&a, "f").unwrap(), Some(16));
        assert_eq!(arg_u64(&a, "s").unwrap(), Some(24));
        assert_eq!(arg_u64(&a, "none").unwrap(), None);
        for k in ["neg", "frac", "word", "b"] {
            assert!(arg_u64(&a, k).is_err(), "{k}");
        }
        assert_eq!(arg_bool(&a, "b").unwrap(), Some(true));
        assert_eq!(arg_bool(&a, "bs").unwrap(), Some(false));
        assert!(arg_bool(&a, "bn").is_err());

        let mut s = Session::new();
        let r = call(&mut s, 1, "tools/call", json!({"name": "new_document", "arguments": {"density": "16"}}));
        assert_eq!(r["result"]["isError"], false);
        assert_eq!(s.doc.grid.density, 16);
        let r = call(&mut s, 2, "tools/call", json!({"name": "new_document", "arguments": {"density": -5}}));
        assert_eq!(r["result"]["isError"], true);
        assert_eq!(s.doc.grid.density, 16, "エラーのときは文書を変えない");
    }

    /// Base64 の画像を受け取ってトレースし、Undo で元に戻せる。
    #[test]
    fn trace_image_from_base64_and_undo() {
        let img = image::RgbaImage::from_fn(40, 40, |x, _| {
            if x < 20 {
                image::Rgba([0, 128, 0, 255])
            } else {
                image::Rgba([255, 255, 255, 255])
            }
        });
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let mut s = Session::new();
        let res = call(
            &mut s,
            1,
            "tools/call",
            json!({"name": "trace_image", "arguments": {
                "data": format!("data:image/png;base64,{}", base64(&png)),
                "grid_type": "square",
                "density": 10,
                "colors": 2
            }}),
        );
        assert_eq!(res["result"]["isError"], false, "{res}");
        let content = res["result"]["content"].as_array().unwrap();
        assert_eq!(content[1]["type"], "image");
        // 白い右半分は塗らず、左半分（10 × 5 マス）だけが緑になる
        assert_eq!(s.doc.grid.density, 10);
        assert_eq!(s.doc.fills.len(), 50);
        assert!(s.doc.fills.values().all(|c| c == "#008000"));

        call(
            &mut s,
            2,
            "tools/call",
            json!({"name": "undo", "arguments": {}}),
        );
        assert!(s.doc.fills.is_empty());
        assert_eq!(s.doc.grid.density, 8);

        let none = call(
            &mut s,
            3,
            "tools/call",
            json!({"name": "trace_image", "arguments": {}}),
        );
        assert_eq!(none["result"]["isError"], true);
    }
}
