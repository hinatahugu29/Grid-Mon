//! レシピのスキーマ定義・座標変換・色正規化。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::arrangement::GuideShape;
use crate::document::{Background, Symmetry};
use crate::export_common::{
    CornerStyle, CornerTarget, ExportOptions, MAX_CORNER, MAX_GAP, MAX_PADDING, SmoothMode,
    SmoothScope,
};
use crate::geometry::Point;
use crate::grids::GridType;
use crate::{DRAW_MIN, DRAW_SIZE};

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

impl ExportSpec {
    /// 指定された項目だけを `target` へ反映する（非有限値はエラー）。
    pub fn apply_to(&self, target: &mut ExportOptions) -> Result<(), String> {
        if let Some(v) = self.merge_same_color {
            target.merge_same_color = v;
        }
        if let Some(v) = self.trim {
            target.trim = v;
        }
        if let Some(v) = self.padding {
            if !v.is_finite() {
                return Err("padding は数値で指定してください".into());
            }
            target.padding = v.clamp(0.0, MAX_PADDING);
        }
        if let Some(v) = self.gap {
            if !v.is_finite() {
                return Err("gap は数値で指定してください".into());
            }
            target.gap = v.clamp(0.0, MAX_GAP);
        }
        if let Some(v) = self.corner {
            if !v.is_finite() {
                return Err("corner は数値で指定してください".into());
            }
            target.corner = v.clamp(0.0, MAX_CORNER);
        }
        if let Some(v) = self.corner_style {
            target.corner_style = v;
        }
        if let Some(v) = self.corner_target {
            target.corner_target = v;
        }
        if let Some(v) = self.layer_groups {
            target.layer_groups = v;
        }
        if let Some(v) = self.smooth_mode {
            target.smooth_mode = v;
        }
        if let Some(v) = self.smooth_scope {
            target.smooth_scope = v;
        }
        if let Some(v) = self.smooth_strength {
            if !v.is_finite() {
                return Err("smooth_strength は数値（0〜1）で指定してください".into());
            }
            target.smooth_strength = v.clamp(0.0, 1.0);
        }
        Ok(())
    }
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
    pub(crate) fn to_guide_shape(&self) -> Result<GuideShape, String> {
        match *self {
            GuideSpec::Circle { center, radius } => {
                check_point(center)?;
                if !radius.is_finite() || radius <= 0.0 || radius > 2.0 {
                    return Err(format!(
                        "radius {radius} は 0 より大きく 2 以下で指定してください"
                    ));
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
                    return Err(format!(
                        "radius {radius} は 0 より大きく 2 以下で指定してください"
                    ));
                }
                if !angle_deg.is_finite() {
                    return Err("angle_deg は有限な数値で指定してください".into());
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

pub(crate) fn check_point(p: NPoint) -> Result<(), String> {
    if p.iter().all(|v| v.is_finite() && (-0.5..=1.5).contains(v)) {
        Ok(())
    } else {
        Err(format!("座標 {p:?} が範囲外です（0〜1 の割合で指定）"))
    }
}
