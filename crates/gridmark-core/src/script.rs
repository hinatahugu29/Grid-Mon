//! AI やスクリプトから図を組み立てるための「操作スクリプト（レシピ）」。
//!
//! 座標はすべて **描画領域に対する 0〜1 の割合**（左上が `[0, 0]`、右下が `[1, 1]`）で指定する。
//! グリッドの種類や密度に依存しないため、同じレシピを別のグリッドにもそのまま適用できる。
//! 塗る操作は文書の対称モードに従う。

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::arrangement::{GuideShape, symmetry_guide_shapes};
use crate::brush::{MAX_BRUSH_SIZE, MIN_BRUSH_SIZE, brush_cells};
use crate::document::{Background, Document, Fills, Symmetry, flood_fill, symmetry_points};
use crate::export_common::{
    CornerStyle, CornerTarget, MAX_CORNER, MAX_GAP, MAX_PADDING, SmoothMode, SmoothScope,
};
use crate::geometry::{Point, SpatialIndex, build_adjacency, polygon_centroid};
use crate::grids::{Cell, GridParams, GridType, generate_cells};
use crate::selection::{
    SelectionTransform, select_in_rect, transform_selection, typical_cell_size,
};
use crate::shapes::{ShapeKind, shape_cell_indices};
use crate::{CANVAS_SIZE, DRAW_MIN, DRAW_SIZE, document::MAX_LAYERS};

/// 色が指定されていないときに使う色。
pub const DEFAULT_COLOR: &str = "#111827";

/// 0〜1 の割合で表した点 `[x, y]`。
pub type NPoint = [f64; 2];

/// 操作スクリプト全体。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    /// 最初に設定するグリッド（省略時は元の文書のまま。type と density はどちらか片方でもよい）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<GridSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symmetry: Option<Symmetry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
    /// 最初の描画色。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// 書き出し設定（角丸・面取り・隙間・トリムなど。指定された項目だけ上書き）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export: Option<ExportSpec>,
    /// 作図ガイド図形（0〜1 正規化座標）。指定すると追加される。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<GuideSpec>,
    /// true にするとベースグリッドを使わず作図ガイドだけで分割する（Logo Grid モード）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guides_only: Option<bool>,
    #[serde(default)]
    pub ops: Vec<Op>,
    /// 読み込み時に見つけた注意（不明な項目など）。適用時に警告として報告する。
    #[serde(skip)]
    pub notes: Vec<String>,
}

/// JSON の文字列の外にあるコメント（`//`・`/* */`）と、`}`・`]` の直前のカンマを取り除く。
fn strip_json_comments_and_trailing_commas(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let (mut i, mut in_str, mut escaped) = (0, false, false);
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match (c, chars.get(i + 1)) {
            ('"', _) => {
                in_str = true;
                out.push(c);
                i += 1;
            }
            ('/', Some('/')) => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            ('/', Some('*')) => {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i += 2;
            }
            (',', _) => {
                let next = chars[i + 1..].iter().find(|ch| !ch.is_whitespace());
                if !matches!(next, Some('}') | Some(']')) {
                    out.push(c);
                }
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// レシピの `grid`（種類・密度のどちらか片方だけでもよい）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct GridSpec {
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub grid_type: Option<GridType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density: Option<u32>,
}

/// レシピの `export`（指定された項目だけ文書の書き出し設定へ上書きする）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ExportSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_same_color: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_style: Option<CornerStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_target: Option<CornerTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_groups: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smooth_mode: Option<SmoothMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smooth_scope: Option<SmoothScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smooth_strength: Option<f64>,
}

/// レシピ用の作図ガイド図形（座標は 0〜1 の正規化割合）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GuideSpec {
    Circle {
        center: NPoint,
        radius: f64,
    },
    Rect {
        from: NPoint,
        to: NPoint,
    },
    Line {
        from: NPoint,
        to: NPoint,
        #[serde(default)]
        infinite: bool,
    },
    Polygon {
        center: NPoint,
        radius: f64,
        #[serde(default = "default_hex_sides")]
        sides: u32,
        #[serde(default)]
        angle_deg: f64,
    },
}

fn default_hex_sides() -> u32 {
    6
}

impl GuideSpec {
    fn to_guide_shape(&self) -> Result<GuideShape, String> {
        match *self {
            GuideSpec::Circle { center, radius } => {
                check_point(center)?;
                if !radius.is_finite() || radius <= 0.0 || radius > 2.0 {
                    return Err(format!("radius {radius} は 0 より大きく 2 以下で指定してください"));
                }
                let p = to_canvas(center);
                Ok(GuideShape::Circle {
                    cx: p[0],
                    cy: p[1],
                    r: radius * DRAW_SIZE,
                })
            }
            GuideSpec::Rect { from, to } => {
                check_point(from)?;
                check_point(to)?;
                let a = to_canvas(from);
                let b = to_canvas(to);
                Ok(GuideShape::Rect {
                    x0: a[0],
                    y0: a[1],
                    x1: b[0],
                    y1: b[1],
                })
            }
            GuideSpec::Line { from, to, infinite } => {
                check_point(from)?;
                check_point(to)?;
                let a = to_canvas(from);
                let b = to_canvas(to);
                Ok(GuideShape::Line {
                    x0: a[0],
                    y0: a[1],
                    x1: b[0],
                    y1: b[1],
                    infinite,
                })
            }
            GuideSpec::Polygon {
                center,
                radius,
                sides,
                angle_deg,
            } => {
                check_point(center)?;
                if !radius.is_finite() || radius <= 0.0 || radius > 2.0 {
                    return Err(format!("radius {radius} は 0 より大きく 2 以下で指定してください"));
                }
                let p = to_canvas(center);
                Ok(GuideShape::Polygon {
                    cx: p[0],
                    cy: p[1],
                    r: radius * DRAW_SIZE,
                    sides: sides.clamp(3, 24),
                    angle_deg,
                })
            }
        }
    }
}

/// レシピの一番外側で使える項目。
const RECIPE_KEYS: &[&str] = &[
    "grid",
    "symmetry",
    "background",
    "color",
    "export",
    "guides",
    "guides_only",
    "ops",
];

/// 操作ごとに使える項目（`op` 以外）。塗る操作は共通で `color` と `erase` も使える。
fn op_keys(op: &str) -> Option<&'static [&'static str]> {
    Some(match op {
        "grid" => &["type", "density", "carry"],
        "symmetry" => &["mode"],
        "background" | "color" => &["value"],
        "export" => &[
            "merge_same_color",
            "trim",
            "padding",
            "gap",
            "corner",
            "corner_style",
            "corner_target",
            "layer_groups",
            "smooth_mode",
            "smooth_scope",
            "smooth_strength",
        ],
        "add_guide" => &[
            "kind",
            "center",
            "radius",
            "from",
            "to",
            "infinite",
            "sides",
            "angle_deg",
            "symmetry",
        ],
        "clear_guides" => &[],
        "guides_only" => &["value"],
        "point" => &["at", "size", "color", "erase"],
        "line" => &["points", "color", "erase"],
        "rect" | "ellipse" => &["from", "to", "color", "erase"],
        "circle" => &["center", "radius", "color", "erase"],
        "bucket" => &["at", "color", "erase"],
        "text" => &["rows", "legend", "region"],
        "replace_color" => &["from", "to"],
        "clear" => &[],
        "transform" => &["region", "action", "dx", "dy", "copy"],
        "add_layer" => &["name"],
        "select_layer" => &["index"],
        "layer_visible" => &["index", "visible"],
        _ => return None,
    })
}

/// 綴り間違いなどで無視される項目を見つける（AI が書いたレシピの誤りに気づけるように）。
fn unknown_key_notes(value: &serde_json::Value) -> Vec<String> {
    let mut notes = Vec::new();
    let Some(obj) = value.as_object() else {
        return notes;
    };
    for k in obj.keys().filter(|k| !RECIPE_KEYS.contains(&k.as_str())) {
        notes.push(format!(
            "不明な項目 {k:?} は無視しました（使えるのは {}）",
            RECIPE_KEYS.join(" / ")
        ));
    }
    if let Some(grid) = obj.get("grid").and_then(|g| g.as_object()) {
        for k in grid.keys().filter(|k| !["type", "density"].contains(&k.as_str())) {
            notes.push(format!("grid: 不明な項目 {k:?} は無視しました（使えるのは type / density）"));
        }
    }
    if let Some(ops) = obj.get("ops").and_then(|o| o.as_array()) {
        for (i, op) in ops.iter().enumerate() {
            let (Some(o), Some(name)) = (op.as_object(), op.get("op").and_then(|n| n.as_str()))
            else {
                continue;
            };
            let Some(allowed) = op_keys(name) else {
                continue;
            };
            for k in o.keys().filter(|k| *k != "op" && !allowed.contains(&k.as_str())) {
                let hint = if allowed.is_empty() {
                    "この操作に項目はありません".to_string()
                } else {
                    format!("使えるのは {}", allowed.join(" / "))
                };
                notes.push(format!("ops[{i}] {name}: 不明な項目 {k:?} は無視しました（{hint}）"));
            }
        }
    }
    notes
}

impl Recipe {
    /// JSON からレシピを読む。`ops` の配列だけを書いた JSON も受け付ける。
    pub fn from_json_str(json: &str) -> Result<Self, String> {
        match serde_json::from_str::<serde_json::Value>(json) {
            Ok(value) => Self::from_value(value),
            Err(e) => {
                // AI はコメント（// …）や末尾のカンマを書きがちなので、取り除いて読み直す
                let relaxed = strip_json_comments_and_trailing_commas(json);
                match serde_json::from_str::<serde_json::Value>(&relaxed) {
                    Ok(value) if relaxed != json => {
                        let mut r = Self::from_value(value)?;
                        r.notes.insert(
                            0,
                            "JSON にコメントか末尾のカンマがあったため、取り除いて読みました（JSON では使えません）"
                                .to_string(),
                        );
                        Ok(r)
                    }
                    _ => Err(format!("JSON として読めません: {e}")),
                }
            }
        }
    }

    /// AI の返答などからレシピを読む。
    ///
    /// 説明文やコードブロック（```json … ```）に囲まれていても、中の JSON を取り出して読む。
    /// 候補は「コードブロックの中身 → 全文 → 最初の `{`/`[` から最後の `}`/`]` まで」の順に試す。
    pub fn from_ai_text(text: &str) -> Result<Self, String> {
        let text = text.trim_start_matches('\u{feff}');
        let mut candidates: Vec<&str> = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find("```") {
            let after = &rest[start + 3..];
            // 言語名（json など）の行を飛ばす
            let body_start = after.find('\n').map_or(after.len(), |i| i + 1);
            let body = &after[body_start..];
            let Some(end) = body.find("```") else {
                candidates.push(body);
                break;
            };
            candidates.push(&body[..end]);
            rest = &body[end + 3..];
        }
        candidates.push(text);
        let open = text.find(['{', '[']);
        let close = text.rfind(['}', ']']);
        if let (Some(a), Some(b)) = (open, close)
            && a < b
        {
            candidates.push(&text[a..=b]);
        }

        let mut first_error: Option<String> = None;
        for c in candidates {
            let c = c.trim();
            if c.is_empty() {
                continue;
            }
            match Self::from_json_str(c) {
                Ok(r) => return Ok(r),
                Err(e) => {
                    if first_error.is_none() && c.starts_with(['{', '[']) {
                        first_error = Some(e);
                    }
                }
            }
        }
        Err(first_error.unwrap_or_else(|| "レシピの JSON が見つかりません".to_string()))
    }

    /// JSON 値からレシピを読む。`ops` の配列だけでもよい。
    pub fn from_value(value: serde_json::Value) -> Result<Self, String> {
        let value = if value.is_array() {
            serde_json::json!({ "ops": value })
        } else {
            value
        };
        if let Some(obj) = value.as_object()
            && !obj.contains_key("ops")
        {
            let keys: Vec<&str> = obj.keys().map(String::as_str).collect();
            return Err(format!(
                "ops がありません。レシピは {{\"ops\": [...]}} の形です（受け取った項目: {}）",
                if keys.is_empty() { "なし".to_string() } else { keys.join(", ") }
            ));
        }
        if let Some(ops) = value.get("ops").and_then(|o| o.as_array()) {
            for (i, op) in ops.iter().enumerate() {
                if op.is_object() && op.get("op").is_none() {
                    let hint = if op.get("type").is_some() {
                        "。操作の種類は \"type\" ではなく \"op\" に書きます（例: {\"op\": \"rect\", ...}）"
                    } else {
                        "（例: {\"op\": \"rect\", \"from\": [0, 0], \"to\": [1, 1]}）"
                    };
                    return Err(format!("ops[{i}] に \"op\"（操作の種類）がありません{hint}"));
                }
            }
        }
        let notes = unknown_key_notes(&value);
        let mut recipe: Recipe = serde_json::from_value(value)
            .map_err(|e| format!("レシピの書式が正しくありません: {e}"))?;
        recipe.notes = notes;
        Ok(recipe)
    }
}

/// 塗り方の共通指定。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Paint {
    /// この操作だけで使う色（省略時は現在の色）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// true なら塗る代わりに消す。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub erase: bool,
}

/// 選択範囲の変換。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransformAction {
    FlipH,
    FlipV,
    RotateCw,
    RotateCcw,
    /// `dx`, `dy`（0〜1 の割合）だけ移動する。
    Move,
}

/// 1 つの操作。JSON では `{"op": "rect", ...}` の形で書く。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// グリッドを変更する。`carry`（既定 true）なら今の絵を新しいグリッドへ写す。
    Grid {
        #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
        grid_type: Option<GridType>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        density: Option<u32>,
        #[serde(default = "default_true")]
        carry: bool,
    },
    Symmetry {
        mode: Symmetry,
    },
    Background {
        value: Background,
    },
    /// 以降の描画色を設定する。
    Color {
        value: String,
    },
    /// 1 点を塗る（`size` はブラシの太さ 1〜5）。
    Point {
        at: NPoint,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<u8>,
        #[serde(flatten)]
        paint: Paint,
    },
    /// 折れ線（2 点以上）を塗る。
    Line {
        points: Vec<NPoint>,
        #[serde(flatten)]
        paint: Paint,
    },
    /// 2 点を対角とする矩形を塗りつぶす。
    Rect {
        from: NPoint,
        to: NPoint,
        #[serde(flatten)]
        paint: Paint,
    },
    /// 2 点を対角とする矩形に内接する楕円を塗りつぶす。
    Ellipse {
        from: NPoint,
        to: NPoint,
        #[serde(flatten)]
        paint: Paint,
    },
    /// 中心と半径（描画領域の一辺に対する割合）で円を塗りつぶす。
    Circle {
        center: NPoint,
        radius: f64,
        #[serde(flatten)]
        paint: Paint,
    },
    /// 同じ状態でつながったセルを塗りつぶす（バケツ）。
    Bucket {
        at: NPoint,
        #[serde(flatten)]
        paint: Paint,
    },
    /// 文字で描いた図を塗る。`legend` は文字→色（`"erase"` で消去）。
    /// `.` と空白は「何もしない」。`region` は `[x0, y0, x1, y1]`（既定は全体）。
    Text {
        rows: Vec<String>,
        #[serde(default)]
        legend: BTreeMap<String, String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        region: Option<[f64; 4]>,
    },
    /// 色を一括で置き換える（編集中のレイヤー）。
    ReplaceColor {
        from: String,
        to: String,
    },
    /// 編集中のレイヤーの、今のグリッドの塗りをすべて消す。
    Clear,
    /// `region` 内のセルを反転・回転・移動する。`copy` なら元を残す。
    Transform {
        region: [f64; 4],
        action: TransformAction,
        #[serde(default)]
        dx: f64,
        #[serde(default)]
        dy: f64,
        #[serde(default)]
        copy: bool,
    },
    /// 編集中のレイヤーの上にレイヤーを追加して、そこを編集対象にする（最大 3 枚）。
    AddLayer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// 編集するレイヤーを選ぶ（0 が一番下）。
    SelectLayer {
        index: usize,
    },
    /// レイヤーの表示・非表示を切り替える。
    LayerVisible {
        index: usize,
        visible: bool,
    },
    /// 書き出し設定（角丸・面取り・隙間・トリムなど）を更新する。
    Export(ExportSpec),
    /// 作図ガイド図形を追加する（`symmetry` が true なら対称モードに従って配置）。
    AddGuide {
        #[serde(flatten)]
        guide: GuideSpec,
        #[serde(default)]
        symmetry: bool,
    },
    /// すべての作図ガイドを削除する。
    ClearGuides,
    /// ガイドのみで分割するモード（Logo Grid モード）を切り替える。
    GuidesOnly { value: bool },
}

fn default_true() -> bool {
    true
}

impl Op {
    /// 報告用の操作名。
    pub fn name(&self) -> &'static str {
        match self {
            Op::Grid { .. } => "grid",
            Op::Symmetry { .. } => "symmetry",
            Op::Background { .. } => "background",
            Op::Color { .. } => "color",
            Op::Point { .. } => "point",
            Op::Line { .. } => "line",
            Op::Rect { .. } => "rect",
            Op::Ellipse { .. } => "ellipse",
            Op::Circle { .. } => "circle",
            Op::Bucket { .. } => "bucket",
            Op::Text { .. } => "text",
            Op::ReplaceColor { .. } => "replace_color",
            Op::Clear => "clear",
            Op::Transform { .. } => "transform",
            Op::AddLayer { .. } => "add_layer",
            Op::SelectLayer { .. } => "select_layer",
            Op::LayerVisible { .. } => "layer_visible",
            Op::Export(_) => "export",
            Op::AddGuide { .. } => "add_guide",
            Op::ClearGuides => "clear_guides",
            Op::GuidesOnly { .. } => "guides_only",
        }
    }
}

/// グリッドから作るセル・検索用データ一式。
pub struct GridContext {
    pub params: GridParams,
    pub cells: Vec<Cell>,
    pub spatial: SpatialIndex,
    pub adjacency: Vec<Vec<usize>>,
    pub cell_size: f64,
}

impl GridContext {
    pub fn new(params: &GridParams) -> Self {
        Self::from_cells(params.clone(), generate_cells(params))
    }

    pub fn for_document(doc: &Document) -> Self {
        Self::from_cells(doc.grid.clone(), doc.generate_cells())
    }

    fn from_cells(params: GridParams, cells: Vec<Cell>) -> Self {
        let grid_dim = SpatialIndex::recommended_dim(cells.len());
        let spatial = SpatialIndex::build(&cells, CANVAS_SIZE, CANVAS_SIZE, grid_dim);
        let adjacency = build_adjacency(&cells);
        let cell_size = typical_cell_size(&cells);
        Self {
            params,
            cells,
            spatial,
            adjacency,
            cell_size,
        }
    }
}

/// 適用結果の報告。
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ApplyReport {
    /// 実行した操作の数。
    pub ops_applied: usize,
    /// 塗り・消去で状態が変わったセルの延べ数。
    pub cells_changed: usize,
    /// 問題のあった操作の説明（その操作は可能な範囲で実行またはスキップされる）。
    pub warnings: Vec<String>,
}

/// 0〜1 の割合を論理座標へ変換する。
pub fn to_canvas(p: NPoint) -> Point {
    [DRAW_MIN + p[0] * DRAW_SIZE, DRAW_MIN + p[1] * DRAW_SIZE]
}

/// 論理座標を 0〜1 の割合へ変換する。
pub fn to_normalized(p: Point) -> NPoint {
    [(p[0] - DRAW_MIN) / DRAW_SIZE, (p[1] - DRAW_MIN) / DRAW_SIZE]
}

/// `#rgb` / `#rrggbb`（`#` は省略可）を `#rrggbb` の小文字へ正規化する。
pub fn normalize_color(s: &str) -> Option<String> {
    let h = s.trim().trim_start_matches('#');
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        6 => Some(format!("#{}", h.to_ascii_lowercase())),
        3 => {
            let expanded: String = h.chars().flat_map(|c| [c, c]).collect();
            Some(format!("#{}", expanded.to_ascii_lowercase()))
        }
        _ => None,
    }
}

/// レシピを文書に適用する。
///
/// 書式の誤り（未知の操作など）は JSON の読み込み時に検出される。ここでの問題
/// （不正な色、範囲外の点、存在しないレイヤーなど）は警告として報告し、処理は続ける。
pub fn apply_recipe(doc: &mut Document, recipe: &Recipe) -> ApplyReport {
    let mut report = ApplyReport::default();
    report.warnings.extend(recipe.notes.iter().cloned());
    let mut ctx = GridContext::for_document(doc);
    let mut color = DEFAULT_COLOR.to_string();

    let mut head: Vec<Op> = Vec::new();
    if let Some(g) = &recipe.grid
        && (g.grid_type.is_some() || g.density.is_some())
    {
        head.push(Op::Grid {
            grid_type: g.grid_type,
            density: g.density,
            carry: true,
        });
    }
    if let Some(mode) = recipe.symmetry {
        head.push(Op::Symmetry { mode });
    }
    if let Some(value) = recipe.background {
        head.push(Op::Background { value });
    }
    if let Some(c) = &recipe.color {
        head.push(Op::Color { value: c.clone() });
    }
    if let Some(spec) = recipe.export {
        head.push(Op::Export(spec));
    }
    if let Some(v) = recipe.guides_only {
        head.push(Op::GuidesOnly { value: v });
    }
    for g in &recipe.guides {
        head.push(Op::AddGuide {
            guide: g.clone(),
            symmetry: false,
        });
    }

    for (i, op) in head.iter().chain(recipe.ops.iter()).enumerate() {
        let label = if i < head.len() {
            format!("初期設定 {}", op.name())
        } else {
            format!("ops[{}] {}", i - head.len(), op.name())
        };
        let before = doc.fills.clone();
        if let Err(msg) = apply_op(doc, &mut ctx, &mut color, op) {
            report.warnings.push(format!("{label}: {msg}"));
        }
        report.cells_changed += count_changes(&before, &doc.fills);
        if i >= head.len() {
            report.ops_applied += 1;
        }
    }
    if doc.guides_only && doc.guides.is_empty() {
        report.warnings.push(
            "guides_only が true ですが作図ガイドが空のため、ベースグリッドを使用しています"
                .into(),
        );
    }
    if !doc.export.merge_same_color && doc.export.smooth_mode != SmoothMode::Off {
        report.warnings.push(
            "merge_same_color が false のため、外殻スムージング（smooth_mode）は適用されません"
                .into(),
        );
    }
    report
}

fn count_changes(a: &Fills, b: &Fills) -> usize {
    let changed_or_removed = a.iter().filter(|(k, v)| b.get(*k) != Some(*v)).count();
    let added = b.keys().filter(|k| !a.contains_key(*k)).count();
    changed_or_removed + added
}

fn resolve_paint(paint: &Paint, current: &str) -> Result<Option<String>, String> {
    if paint.erase {
        return Ok(None);
    }
    match &paint.color {
        Some(c) => normalize_color(c)
            .map(Some)
            .ok_or_else(|| format!("色 \"{c}\" を読めません（#rrggbb 形式で指定）")),
        None => Ok(Some(current.to_string())),
    }
}

fn write_cells(fills: &mut Fills, cells: &[Cell], indices: &[usize], color: Option<&str>) {
    for &idx in indices {
        let id = &cells[idx].id;
        match color {
            Some(c) => {
                fills.insert(id.clone(), c.to_string());
            }
            None => {
                fills.remove(id);
            }
        }
    }
}

fn check_point(p: NPoint) -> Result<(), String> {
    if p.iter().all(|v| v.is_finite() && (-0.5..=1.5).contains(v)) {
        Ok(())
    } else {
        Err(format!("座標 {p:?} が範囲外です（0〜1 の割合で指定）"))
    }
}

fn apply_op(
    doc: &mut Document,
    ctx: &mut GridContext,
    color: &mut String,
    op: &Op,
) -> Result<(), String> {
    match op {
        Op::Grid {
            grid_type,
            density,
            carry,
        } => {
            let mut params = doc.grid.clone();
            if let Some(t) = grid_type {
                params.grid_type = *t;
            }
            if let Some(d) = density {
                params.density = *d;
            }
            let clamped = params.clamped_density();
            let note = (clamped != params.density).then(|| {
                format!(
                    "密度 {} は範囲外のため {} にしました（{}〜{}）",
                    params.density,
                    clamped,
                    GridParams::MIN_DENSITY,
                    params.max_density()
                )
            });
            params.density = clamped;
            if params != doc.grid {
                let base = doc.clone();
                doc.grid = params;
                let next = GridContext::for_document(doc);
                if *carry {
                    doc.remap_layers_from(&base, &ctx.cells, &next.cells);
                }
                *ctx = next;
            }
            note.map_or(Ok(()), Err)
        }
        Op::Symmetry { mode } => {
            doc.symmetry = *mode;
            Ok(())
        }
        Op::Background { value } => {
            doc.background = *value;
            Ok(())
        }
        Op::Color { value } => {
            *color = normalize_color(value)
                .ok_or_else(|| format!("色 \"{value}\" を読めません（#rrggbb 形式で指定）"))?;
            Ok(())
        }
        Op::Point { at, size, paint } => {
            check_point(*at)?;
            let c = resolve_paint(paint, color)?;
            let size = size.unwrap_or(1).clamp(MIN_BRUSH_SIZE, MAX_BRUSH_SIZE);
            let mut hit = false;
            for sp in symmetry_points(to_canvas(*at), doc.symmetry) {
                let idx = brush_cells(
                    sp,
                    size,
                    ctx.cell_size,
                    &ctx.cells,
                    &ctx.spatial,
                    &ctx.adjacency,
                );
                hit |= !idx.is_empty();
                write_cells(&mut doc.fills, &ctx.cells, &idx, c.as_deref());
            }
            if hit {
                Ok(())
            } else {
                Err(format!("点 {at:?} にセルがありません"))
            }
        }
        Op::Line { points, paint } => {
            if points.len() < 2 {
                return Err("points には 2 点以上が必要です".into());
            }
            points.iter().try_for_each(|p| check_point(*p))?;
            let c = resolve_paint(paint, color)?;
            for w in points.windows(2) {
                let idx = shape_cell_indices(
                    ShapeKind::Line,
                    to_canvas(w[0]),
                    to_canvas(w[1]),
                    &ctx.cells,
                    &ctx.spatial,
                    doc.symmetry,
                );
                write_cells(&mut doc.fills, &ctx.cells, &idx, c.as_deref());
            }
            Ok(())
        }
        Op::Rect { from, to, paint } | Op::Ellipse { from, to, paint } => {
            check_point(*from)?;
            check_point(*to)?;
            let kind = if matches!(op, Op::Rect { .. }) {
                ShapeKind::Rect
            } else {
                ShapeKind::Ellipse
            };
            let c = resolve_paint(paint, color)?;
            let idx = shape_cell_indices(
                kind,
                to_canvas(*from),
                to_canvas(*to),
                &ctx.cells,
                &ctx.spatial,
                doc.symmetry,
            );
            write_cells(&mut doc.fills, &ctx.cells, &idx, c.as_deref());
            if idx.is_empty() {
                Err("範囲に重心が入るセルがありません（範囲を広げてください）".into())
            } else {
                Ok(())
            }
        }
        Op::Circle {
            center,
            radius,
            paint,
        } => {
            check_point(*center)?;
            if !(radius.is_finite() && *radius > 0.0) {
                return Err("radius は正の数で指定してください".into());
            }
            let c = resolve_paint(paint, color)?;
            let a = to_canvas([center[0] - radius, center[1] - radius]);
            let b = to_canvas([center[0] + radius, center[1] + radius]);
            let idx = shape_cell_indices(
                ShapeKind::Ellipse,
                a,
                b,
                &ctx.cells,
                &ctx.spatial,
                doc.symmetry,
            );
            write_cells(&mut doc.fills, &ctx.cells, &idx, c.as_deref());
            if idx.is_empty() {
                Err("円に重心が入るセルがありません（半径を大きくしてください）".into())
            } else {
                Ok(())
            }
        }
        Op::Bucket { at, paint } => {
            check_point(*at)?;
            let c = resolve_paint(paint, color)?;
            let mut hit = false;
            if doc.guides_only && !doc.guides.is_empty() {
                // ガイドのみモードでは 1 領域 = 1 セルのため、隣接未塗り領域へ溢れさせず該当領域だけを塗る
                let mut indices = Vec::new();
                for sp in symmetry_points(to_canvas(*at), doc.symmetry) {
                    if let Some(idx) = ctx.spatial.hit_test(sp, &ctx.cells) {
                        hit = true;
                        indices.push(idx);
                    }
                }
                write_cells(&mut doc.fills, &ctx.cells, &indices, c.as_deref());
            } else {
                for sp in symmetry_points(to_canvas(*at), doc.symmetry) {
                    if let Some(idx) = ctx.spatial.hit_test(sp, &ctx.cells) {
                        hit = true;
                        flood_fill(
                            &ctx.cells,
                            &ctx.adjacency,
                            &mut doc.fills,
                            idx,
                            c.as_deref(),
                        );
                    }
                }
            }
            if hit {
                Ok(())
            } else {
                Err(format!("点 {at:?} にセルがありません"))
            }
        }
        Op::Text {
            rows,
            legend,
            region,
        } => apply_text(
            doc,
            ctx,
            color,
            rows,
            legend,
            region.unwrap_or([0.0, 0.0, 1.0, 1.0]),
        ),
        Op::ReplaceColor { from, to } => {
            let f = normalize_color(from).ok_or_else(|| format!("色 \"{from}\" を読めません"))?;
            let t = normalize_color(to).ok_or_else(|| format!("色 \"{to}\" を読めません"))?;
            if doc.replace_color_in_grid(&ctx.cells, &f, &t) == 0 && f != t {
                return Err(format!("{f} は使われていません"));
            }
            Ok(())
        }
        Op::Clear => {
            doc.clear_current_grid_fills();
            doc.corner_overrides.clear();
            Ok(())
        }
        Op::Transform {
            region,
            action,
            dx,
            dy,
            copy,
        } => {
            let a = to_canvas([region[0], region[1]]);
            let b = to_canvas([region[2], region[3]]);
            let selection = select_in_rect(&ctx.cells, &ctx.spatial, a, b);
            if selection.is_empty() {
                return Err("region に入るセルがありません".into());
            }
            let has_shift = *action != TransformAction::Move
                && (dx.abs() > 1e-9 || dy.abs() > 1e-9);
            let tf = match action {
                TransformAction::FlipH => SelectionTransform::FlipHorizontal,
                TransformAction::FlipV => SelectionTransform::FlipVertical,
                TransformAction::RotateCw => SelectionTransform::RotateCw,
                TransformAction::RotateCcw => SelectionTransform::RotateCcw,
                TransformAction::Move => {
                    SelectionTransform::Translate(dx * DRAW_SIZE, dy * DRAW_SIZE)
                }
            };
            if has_shift {
                // 反転・回転と同時に dx/dy が指定された場合は、選択セルを変換してから移動して合成する
                let mut isolated = Fills::new();
                for &idx in &selection {
                    let id = &ctx.cells[idx].id;
                    if let Some(c) = doc.fills.get(id) {
                        isolated.insert(id.clone(), c.clone());
                    }
                }
                let (step1_fills, step1_sel) = transform_selection(
                    &ctx.cells,
                    &ctx.spatial,
                    &isolated,
                    &selection,
                    tf,
                    false,
                );
                let (step2_fills, _) = transform_selection(
                    &ctx.cells,
                    &ctx.spatial,
                    &step1_fills,
                    &step1_sel,
                    SelectionTransform::Translate(dx * DRAW_SIZE, dy * DRAW_SIZE),
                    false,
                );
                if !*copy {
                    for &idx in &selection {
                        doc.fills.remove(&ctx.cells[idx].id);
                    }
                }
                for (k, v) in step2_fills {
                    doc.fills.insert(k, v);
                }
            } else {
                let (fills, _) =
                    transform_selection(&ctx.cells, &ctx.spatial, &doc.fills, &selection, tf, *copy);
                doc.fills = fills;
            }
            Ok(())
        }
        Op::AddLayer { name } => {
            if !doc.add_layer() {
                return Err(format!("レイヤーは最大 {MAX_LAYERS} 枚です"));
            }
            if let Some(n) = name {
                let i = doc.active_layer;
                doc.layers[i].name = n.clone();
            }
            Ok(())
        }
        Op::SelectLayer { index } => {
            if *index >= doc.layer_count() {
                return Err(format!(
                    "レイヤー {index} はありません（0〜{}）",
                    doc.layer_count() - 1
                ));
            }
            doc.select_layer(*index);
            Ok(())
        }
        Op::LayerVisible { index, visible } => {
            if *index >= doc.layer_count() {
                return Err(format!("レイヤー {index} はありません"));
            }
            doc.set_layer_visible(*index, *visible);
            Ok(())
        }
        Op::Export(spec) => {
            if let Some(v) = spec.merge_same_color {
                doc.export.merge_same_color = v;
            }
            if let Some(v) = spec.trim {
                doc.export.trim = v;
            }
            if let Some(v) = spec.padding {
                if !v.is_finite() {
                    return Err("padding は数値で指定してください".into());
                }
                doc.export.padding = v.clamp(0.0, MAX_PADDING);
            }
            if let Some(v) = spec.gap {
                if !v.is_finite() {
                    return Err("gap は数値で指定してください".into());
                }
                doc.export.gap = v.clamp(0.0, MAX_GAP);
            }
            if let Some(v) = spec.corner {
                if !v.is_finite() {
                    return Err("corner は数値で指定してください".into());
                }
                doc.export.corner = v.clamp(0.0, MAX_CORNER);
            }
            if let Some(v) = spec.corner_style {
                doc.export.corner_style = v;
            }
            if let Some(v) = spec.corner_target {
                doc.export.corner_target = v;
            }
            if let Some(v) = spec.layer_groups {
                doc.export.layer_groups = v;
            }
            if let Some(v) = spec.smooth_mode {
                doc.export.smooth_mode = v;
            }
            if let Some(v) = spec.smooth_scope {
                doc.export.smooth_scope = v;
            }
            if let Some(v) = spec.smooth_strength {
                if !v.is_finite() {
                    return Err("smooth_strength は数値（0〜1）で指定してください".into());
                }
                doc.export.smooth_strength = v.clamp(0.0, 1.0);
            }
            Ok(())
        }
        Op::AddGuide { guide, symmetry } => {
            let shape = guide.to_guide_shape()?;
            let prev = doc.clone();
            let old_cells = ctx.cells.clone();
            if *symmetry {
                doc.guides.extend(symmetry_guide_shapes(&shape, doc.symmetry));
            } else {
                doc.guides.push(shape);
            }
            *ctx = GridContext::for_document(doc);
            doc.remap_layers_from(&prev, &old_cells, &ctx.cells);
            Ok(())
        }
        Op::ClearGuides => {
            if !doc.guides.is_empty() {
                let prev = doc.clone();
                let old_cells = ctx.cells.clone();
                doc.guides.clear();
                *ctx = GridContext::for_document(doc);
                doc.remap_layers_from(&prev, &old_cells, &ctx.cells);
            }
            Ok(())
        }
        Op::GuidesOnly { value } => {
            if doc.guides_only != *value {
                let prev = doc.clone();
                let old_cells = ctx.cells.clone();
                doc.guides_only = *value;
                *ctx = GridContext::for_document(doc);
                doc.remap_layers_from(&prev, &old_cells, &ctx.cells);
            }
            Ok(())
        }
    }
}

fn apply_text(
    doc: &mut Document,
    ctx: &GridContext,
    color: &str,
    rows: &[String],
    legend: &BTreeMap<String, String>,
    region: [f64; 4],
) -> Result<(), String> {
    let grid: Vec<Vec<char>> = rows.iter().map(|r| r.chars().collect()).collect();
    let n_rows = grid.len();
    let n_cols = grid.iter().map(Vec::len).max().unwrap_or(0);
    if n_rows == 0 || n_cols == 0 {
        return Err("rows が空です".into());
    }
    // 文字 → 色（None は消去）
    let mut map: HashMap<char, Option<String>> = HashMap::new();
    let mut problems: Vec<String> = Vec::new();
    for (k, v) in legend {
        let mut chars = k.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else {
            problems.push(format!("legend のキー \"{k}\" は 1 文字にしてください"));
            continue;
        };
        let value = v.trim();
        if value.eq_ignore_ascii_case("erase") || value.is_empty() {
            map.insert(ch, None);
        } else if let Some(c) = normalize_color(value) {
            map.insert(ch, Some(c));
        } else {
            problems.push(format!("legend の色 \"{v}\" を読めません"));
        }
    }

    let [x0, y0, x1, y1] = region;
    let (w, h) = (x1 - x0, y1 - y0);
    let mut unknown: Vec<char> = Vec::new();
    for (r, line) in grid.iter().enumerate() {
        for (c, ch) in line.iter().enumerate() {
            if matches!(ch, '.' | ' ' | '　') {
                continue;
            }
            let target = match map.get(ch) {
                Some(t) => t.clone(),
                // 凡例にない文字は現在の色で塗る
                None => {
                    if !unknown.contains(ch) {
                        unknown.push(*ch);
                    }
                    Some(color.to_string())
                }
            };
            let p = [
                x0 + (c as f64 + 0.5) / n_cols as f64 * w,
                y0 + (r as f64 + 0.5) / n_rows as f64 * h,
            ];
            for sp in symmetry_points(to_canvas(p), doc.symmetry) {
                if let Some(idx) = ctx.spatial.hit_test(sp, &ctx.cells) {
                    write_cells(&mut doc.fills, &ctx.cells, &[idx], target.as_deref());
                }
            }
        }
    }
    if !unknown.is_empty() {
        let list: String = unknown.iter().collect();
        problems.push(format!(
            "legend にない文字 \"{list}\" は現在の色 {color} で塗りました"
        ));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join(" / "))
    }
}

/// 表示中の絵を文字の図にする（`.` は未塗り、色ごとに a, b, c… を割り当てる）。
///
/// 各文字は描画領域を `cols` × `rows` に分けた区画の中心点のセルの色を表す。
/// 四角グリッドで `cols = rows = 密度` にすると 1 文字 = 1 マスになる。
pub fn render_text(
    doc: &Document,
    ctx: &GridContext,
    cols: usize,
    rows: usize,
) -> (Vec<String>, BTreeMap<char, String>) {
    let fills = doc.visible_fills();
    let mut legend: BTreeMap<char, String> = BTreeMap::new();
    let mut by_color: HashMap<String, char> = HashMap::new();
    let symbols: Vec<char> = ('a'..='z').chain('A'..='Z').chain('0'..='9').collect();
    let mut out = Vec::with_capacity(rows);
    for r in 0..rows {
        let mut line = String::with_capacity(cols);
        for c in 0..cols {
            let p = to_canvas([
                (c as f64 + 0.5) / cols as f64,
                (r as f64 + 0.5) / rows as f64,
            ]);
            let ch = ctx
                .spatial
                .hit_test(p, &ctx.cells)
                .and_then(|i| fills.get(&ctx.cells[i].id))
                .map(|hex| {
                    let hex = hex.to_ascii_lowercase();
                    if let Some(ch) = by_color.get(&hex) {
                        return *ch;
                    }
                    let ch = symbols.get(by_color.len()).copied().unwrap_or('#');
                    by_color.insert(hex.clone(), ch);
                    legend.insert(ch, hex);
                    ch
                })
                .unwrap_or('.');
            line.push(ch);
        }
        out.push(line);
    }
    (out, legend)
}

/// 文書の状態を AI が読みやすい文章で要約する。
pub fn describe_document(doc: &Document, ctx: &GridContext) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    let fills = doc.visible_fills();
    let filled: Vec<&Cell> = ctx
        .cells
        .iter()
        .filter(|c| fills.contains_key(&c.id))
        .collect();
    let _ = writeln!(
        s,
        "グリッド: {} / 密度 {} / セル数 {}",
        serde_plain(&doc.grid.grid_type),
        doc.grid.density,
        ctx.cells.len()
    );
    let _ = writeln!(
        s,
        "対称: {} / 背景: {}",
        serde_plain(&doc.symmetry),
        serde_plain(&doc.background)
    );
    let _ = writeln!(
        s,
        "塗られたセル（表示中のレイヤーの合成）: {}",
        filled.len()
    );

    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for c in &filled {
        if let Some(hex) = fills.get(&c.id) {
            *counts.entry(hex.to_ascii_lowercase()).or_default() += 1;
        }
    }
    if !counts.is_empty() {
        let mut list: Vec<_> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let parts: Vec<String> = list.iter().map(|(c, n)| format!("{c}×{n}")).collect();
        let _ = writeln!(s, "使用色: {}", parts.join(", "));

        let (mut min, mut max) = ([f64::MAX; 2], [f64::MIN; 2]);
        for c in &filled {
            let p = to_normalized(polygon_centroid(&c.points));
            for k in 0..2 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        let _ = writeln!(
            s,
            "塗りの範囲（セル重心, 0〜1）: x {:.2}〜{:.2}, y {:.2}〜{:.2}",
            min[0], max[0], min[1], max[1]
        );
    }

    let count = doc.layer_count();
    if count > 1 {
        let _ = writeln!(s, "レイヤー（0 が一番下）:");
        for i in 0..count {
            let layer = &doc.layers[i];
            let n = ctx
                .cells
                .iter()
                .filter(|c| doc.layer_fills(i).contains_key(&c.id))
                .count();
            let _ = writeln!(
                s,
                "  [{i}] {}{}{} — {n} セル",
                layer.name,
                if layer.visible { "" } else { "（非表示）" },
                if i == doc.active_layer {
                    "（編集中）"
                } else {
                    ""
                },
            );
        }
    }
    if !doc.guides.is_empty() || doc.guides_only {
        let mode_note = if doc.guides_only {
            "（ガイドのみモード）"
        } else {
            ""
        };
        let _ = writeln!(s, "作図ガイド: {} 件{mode_note}", doc.guides.len());
    }
    if !doc.export.is_default() {
        let mut items: Vec<String> = Vec::new();
        if !doc.export.merge_same_color {
            items.push("結合=オフ".into());
        }
        if doc.export.smooth_mode != SmoothMode::Off {
            let mode = serde_plain(&doc.export.smooth_mode);
            let scope = serde_plain(&doc.export.smooth_scope);
            let pct = (doc.export.smooth_strength * 100.0).round() as i32;
            items.push(format!("外殻={mode}({scope}, {pct}%)"));
        }
        if doc.export.corner > 0.0 {
            let pct = (doc.export.corner * 100.0).round() as i32;
            let style = serde_plain(&doc.export.corner_style);
            let target = serde_plain(&doc.export.corner_target);
            items.push(format!("角丸={pct}%({style}/{target})"));
        }
        if doc.export.gap > 0.0 {
            let pct = (doc.export.gap * 100.0).round() as i32;
            items.push(format!("隙間={pct}%"));
        }
        if doc.export.trim {
            let pct = (doc.export.padding * 100.0).round() as i32;
            items.push(format!("トリム(余白{pct}%)"));
        }
        if doc.export.layer_groups {
            items.push("レイヤー別SVG".into());
        }
        if !items.is_empty() {
            let _ = writeln!(s, "書き出し設定: {}", items.join(", "));
        }
    }
    let _ = writeln!(
        s,
        "代表的なセルの一辺（0〜1）: {:.3}",
        ctx.cell_size / DRAW_SIZE
    );
    s
}

fn serde_plain<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// 文字の図の既定の大きさ。四角系は 1 文字 = 1 マス（最大 48）、その他は密度の 2 倍（最大 48）。
pub fn default_text_size(doc: &Document) -> usize {
    let d = doc.grid.clamped_density() as usize;
    match doc.grid.grid_type {
        GridType::Square | GridType::CircleInSquare | GridType::Octagon => d.min(48),
        GridType::Brick => (d * 2).min(48),
        gt if gt.is_construction() => 48,
        _ => (d * 2).min(48),
    }
}

/// 文書の要約と、文字の図（`text_size` が 0 なら既定の大きさ）を返す。
pub fn summary_text(doc: &Document, text_size: usize) -> String {
    use std::fmt::Write;
    let ctx = GridContext::for_document(doc);
    let mut s = describe_document(doc, &ctx);
    let n = if text_size == 0 {
        default_text_size(doc)
    } else {
        text_size.clamp(4, 96)
    };
    let (rows, legend) = render_text(doc, &ctx, n, n);
    let _ = writeln!(s, "\n文字の図（{n}×{n}、`.` は未塗り）:");
    for r in rows {
        let _ = writeln!(s, "  {r}");
    }
    if !legend.is_empty() {
        let parts: Vec<String> = legend.iter().map(|(c, hex)| format!("{c}={hex}")).collect();
        let _ = writeln!(s, "凡例: {}", parts.join(", "));
    }
    let d = doc.grid.clamped_density() as usize;
    if doc.grid.grid_type == GridType::Square && n < d {
        // AI が文字の図を text 操作へそのまま写して「再現」しようとすると粗くなるため明記する
        let _ = writeln!(
            s,
            "注: 密度 {d} を {n}×{n} に縮めた図です（1 文字 = 1 マスではありません）。\
             text 操作へそのまま写すと細部が失われます。"
        );
    }
    s
}

/// 適用結果の報告を文章にする。
pub fn report_text(report: &ApplyReport) -> String {
    use std::fmt::Write;
    let mut s = format!(
        "{} 件の操作を実行し、延べ {} セルが変わりました。\n",
        report.ops_applied, report.cells_changed
    );
    if !report.warnings.is_empty() {
        s.push_str("警告:\n");
        for w in &report.warnings {
            let _ = writeln!(s, "  - {w}");
        }
    }
    s
}
