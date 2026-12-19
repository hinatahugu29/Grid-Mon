//! SVG / PNG 共通の書き出し設定（同色結合・余白トリム・パディング・セル間の隙間）。

use crate::CANVAS_SIZE;
use crate::document::Document;
use crate::geometry::{BoundingBox, Point, polygon_centroid};
use crate::grids::Cell;

/// セル間の隙間の上限（セルを重心へ向けて縮める割合）。
pub const MAX_GAP: f64 = 0.4;
/// パディングの上限（内容の一辺に対する割合）。
pub const MAX_PADDING: f64 = 0.5;

/// 書き出しオプション。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExportOptions {
    /// true の場合、同色の隣接セルをブーリアンユニオンで 1 形状（`<path>`）へ結合する（SVG のみ）。
    pub merge_same_color: bool,
    /// true の場合、塗られた範囲に合わせて正方形に切り抜く。
    pub trim: bool,
    /// トリム時に四辺へ足す余白（内容の一辺に対する割合、0.0〜0.5）。
    pub padding: f64,
    /// セル間の隙間（各セルを重心へ縮める割合、0.0〜0.4）。
    pub gap: f64,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            merge_same_color: true,
            trim: false,
            padding: 0.1,
            gap: 0.0,
        }
    }
}

/// 書き出し範囲（論理座標、正方形）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewBox {
    pub x: f64,
    pub y: f64,
    pub side: f64,
}

impl ViewBox {
    pub const FULL: ViewBox = ViewBox {
        x: 0.0,
        y: 0.0,
        side: CANVAS_SIZE,
    };
}

/// 現在のグリッドで塗られているセル全体のバウンディングボックス。
pub fn filled_bounds(doc: &Document, cells: &[Cell]) -> Option<BoundingBox> {
    let pts: Vec<Point> = cells
        .iter()
        .filter(|c| doc.fills.contains_key(&c.id))
        .flat_map(|c| c.points.iter().copied())
        .collect();
    BoundingBox::from_points(&pts)
}

/// オプションに応じた書き出し範囲を返す（トリム無効・塗りなしならキャンバス全体）。
pub fn export_view_box(doc: &Document, cells: &[Cell], options: &ExportOptions) -> ViewBox {
    if !options.trim {
        return ViewBox::FULL;
    }
    let Some(bb) = filled_bounds(doc, cells) else {
        return ViewBox::FULL;
    };
    let content = (bb.max_x - bb.min_x).max(bb.max_y - bb.min_y).max(1.0);
    let side = content * (1.0 + 2.0 * options.padding.clamp(0.0, MAX_PADDING));
    let cx = (bb.min_x + bb.max_x) * 0.5;
    let cy = (bb.min_y + bb.max_y) * 0.5;
    ViewBox {
        x: cx - side * 0.5,
        y: cy - side * 0.5,
        side,
    }
}

/// 隙間を反映したセル形状（重心へ向けた相似縮小）を返す。
pub fn cell_shape(points: &[Point], gap: f64) -> Vec<Point> {
    let gap = gap.clamp(0.0, MAX_GAP);
    if gap <= 0.0 || points.len() < 3 {
        return points.to_vec();
    }
    let c = polygon_centroid(points);
    let k = 1.0 - gap;
    points
        .iter()
        .map(|p| [c[0] + (p[0] - c[0]) * k, c[1] + (p[1] - c[1]) * k])
        .collect()
}
