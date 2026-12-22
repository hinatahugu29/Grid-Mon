//! MCP ツール一覧の JSON Schema 定義。

use gridmark_core::document::{Background, Symmetry};
use gridmark_core::export_common::{CornerStyle, CornerTarget, SmoothMode, SmoothScope};
use gridmark_core::grids::{GridParams, GridType};
use serde_json::{Map, Value, json};

use crate::common::MAX_EXPORT_SIZE;

fn enum_values<T: serde::Serialize>(all: &[T]) -> Vec<Value> {
    all.iter()
        .filter_map(|v| serde_json::to_value(v).ok())
        .collect()
}

/// `render_preview` と `export` で共通の書き出しオプション項目を構築する。
fn export_option_properties(include_layer_groups: bool) -> Map<String, Value> {
    let corner_styles = enum_values(&CornerStyle::ALL);
    let corner_targets = enum_values(&CornerTarget::ALL);
    let smooth_modes = enum_values(&SmoothMode::ALL);
    let smooth_scopes = enum_values(&SmoothScope::ALL);

    let mut props = Map::new();
    props.insert(
        "trim".into(),
        json!({"type": "boolean", "description": "塗った範囲に合わせて切り抜く"}),
    );
    props.insert(
        "padding".into(),
        json!({"type": "number", "minimum": 0.0, "maximum": 0.5, "description": "トリム時の余白割合"}),
    );
    props.insert(
        "corner".into(),
        json!({"type": "number", "minimum": 0.0, "maximum": 4.0, "description": "角丸・フィレット半径（セル一辺に対する倍率）"}),
    );
    props.insert(
        "corner_style".into(),
        json!({"type": "string", "enum": corner_styles, "description": "角の形状（round / chamfer）"}),
    );
    props.insert(
        "corner_target".into(),
        json!({"type": "string", "enum": corner_targets, "description": "角の対象（both / outer / inner）"}),
    );
    props.insert(
        "gap".into(),
        json!({"type": "number", "minimum": 0.0, "maximum": 0.4, "description": "セル間の隙間割合"}),
    );
    props.insert(
        "merge_same_color".into(),
        json!({"type": "boolean", "description": "同色の隣接セルを結合して角丸するか"}),
    );
    if include_layer_groups {
        props.insert(
            "layer_groups".into(),
            json!({"type": "boolean", "description": "SVG をレイヤーごとに <g> で分ける"}),
        );
    }
    props.insert(
        "smooth_mode".into(),
        json!({"type": "string", "enum": smooth_modes, "description": "外殻スムージング方式（off / diagonal / curve）"}),
    );
    props.insert(
        "smooth_scope".into(),
        json!({"type": "string", "enum": smooth_scopes, "description": "スムージング範囲（outer / all）"}),
    );
    props.insert(
        "smooth_strength".into(),
        json!({"type": "number", "minimum": 0.0, "maximum": 1.0, "description": "スムージング強さ（既定 0.5）"}),
    );
    props
}

pub(crate) fn tool_list() -> Value {
    let grid_types = enum_values(&GridType::ALL);
    let symmetries = enum_values(&Symmetry::ALL);
    let backgrounds = enum_values(&Background::ALL);

    let mut preview_props = Map::new();
    preview_props.insert(
        "size".into(),
        json!({"type": "integer", "minimum": 16, "maximum": 2048, "description": "一辺のピクセル数（既定 512）"}),
    );
    preview_props.extend(export_option_properties(false));

    let mut export_props = Map::new();
    export_props.insert(
        "path".into(),
        json!({"type": "string", "description": "出力先ファイルパス（format が favicon・kit のときは出力先ディレクトリ）"}),
    );
    export_props.insert(
        "format".into(),
        json!({"type": "string", "enum": ["svg", "png", "favicon", "kit"], "description": "省略時は拡張子から判断。kit はロゴのバリエーション一式（カラー・白地・単色の黒・単色の白・黒地に白の SVG / PNG）"}),
    );
    export_props.insert(
        "size".into(),
        json!({"type": "integer", "minimum": 16, "maximum": MAX_EXPORT_SIZE, "description": "PNG の一辺のピクセル数（既定 1024）"}),
    );
    export_props.extend(export_option_properties(true));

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
            "description": "作業中の文書にレシピを適用する（差分として描き足す。Undo で戻せる）。引数はレシピそのもの（ops は必須、grid / symmetry / background / color は任意）。座標は描画領域に対する 0〜1 の割合（左上 [0,0]、右下 [1,1]）。主な op: rect {from,to}、ellipse {from,to}、circle {center,radius}、line {points}、point {at,size}、bucket {at}、text {rows,legend,region}、erase は各 op に \"erase\": true。どの op にも color（#rrggbb）を付けられる。palette で色に名前を付けると \"$名前\" で使える。詳しくは get_guide。結果の要約と文字の図を返し、警告があれば書き方を見直す。preview を true にするとプレビュー画像も返す。",
            "inputSchema": {"type": "object", "properties": {
                "ops": {"type": "array", "items": {"type": "object"}, "description": "操作の配列。各要素は {\"op\": \"rect\", ...} の形。書き方は get_guide を参照"},
                "grid": {"type": "object", "properties": {
                    "type": {"type": "string", "enum": grid_types},
                    "density": {"type": "integer", "minimum": GridParams::MIN_DENSITY, "maximum": GridParams::MAX_DENSITY}
                }},
                "symmetry": {"type": "string", "enum": symmetries},
                "background": {"type": "string", "enum": backgrounds},
                "color": {"type": "string", "description": "最初の描画色 #rrggbb"},
                "palette": {"type": "object", "additionalProperties": {"type": "string"}, "description": "色に名前を付ける（例 {\"main\": \"#1e3a8a\"}）。レシピ内のどこでも \"$main\" と書くとその色になる。配色だけ変えた案を作るときに便利"},
                "export": {"type": "object", "description": "書き出し設定（smooth_mode, smooth_scope, smooth_strength, corner, corner_style, corner_target, gap, trim, padding, merge_same_color, layer_groups）"},
                "guides": {"type": "array", "items": {"type": "object"}, "description": "作図ガイド図形（kind: circle/rect/line/polygon、0〜1 座標）。交差領域がそのまま塗れるセルになる"},
                "guides_only": {"type": "boolean", "description": "true にするとベースグリッドを使わず作図ガイドだけで分割する（Logo Grid モード）"},
                "preview": {"type": "boolean", "description": "true ならプレビュー画像も返す"}
            }, "required": ["ops"]}
        },
        {
            "name": "compare_recipes",
            "description": "複数の案（レシピ）を、作業中の文書にそれぞれ試しに適用した結果を 1 枚の比較画像にして返す。作業中の文書は変えない。画像の各案には左上に番号（1〜）が付く。気に入った案は、同じレシピを apply_recipe で適用する。配色・密度・形の違う案を並べてユーザーに選んでもらうときに使う。",
            "inputSchema": {"type": "object", "properties": {
                "variants": {"type": "array", "minItems": 1, "maxItems": 6, "items": {"type": "object"}, "description": "案の配列（1〜6 個）。各要素は apply_recipe と同じ形のレシピ（ops は必須）"},
                "size": {"type": "integer", "minimum": 64, "maximum": 512, "description": "各案の画像の一辺のピクセル数（既定 256）"}
            }, "required": ["variants"]}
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
            "inputSchema": {"type": "object", "properties": Value::Object(preview_props)}
        },
        {
            "name": "describe",
            "description": "作業中の文書の要約（グリッド・対称・使用色・塗りの範囲・レイヤー）と文字の図を返す。",
            "inputSchema": {"type": "object", "properties": {
                "text_size": {"type": "integer", "minimum": 0, "maximum": 96, "description": "文字の図の一辺の文字数（0 で既定）"}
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
            "description": "作業中の文書を SVG / PNG / favicon 一式 / バリエーション一式（kit）に書き出す。",
            "inputSchema": {"type": "object", "properties": Value::Object(export_props), "required": ["path"]}
        }
    ])
}
