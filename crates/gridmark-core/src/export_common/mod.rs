//! SVG / PNG 共通の書き出し設定・結合・スムージング・フィレット処理。

mod fillet;
mod options;
mod smooth;
mod topology;

use std::collections::BTreeMap;

use crate::CANVAS_SIZE;
use crate::document::{Document, Fills};
use crate::geometry::{BoundingBox, Point, polygon_centroid};
use crate::grids::Cell;

pub use fillet::{
    FilletCorner, PathCmd, collect_fillet_corners, contour_path, contour_path_styled,
    corner_override_tolerance, find_corner_override,
};
pub use options::{
    CornerOverride, CornerStyle, CornerTarget, ExportOptions, MAX_CORNER, MAX_GAP, MAX_PADDING,
    SmoothMode, SmoothScope,
};
pub use smooth::{
    merged_shapes_for_export, merged_shapes_with_gap, simplify_collinear, smooth_contour,
    union_polygons,
};
pub use topology::{VertexColorCounts, VertexKey, build_vertex_color_counts};

use options::clamp_finite;
use smooth::merged_shapes_for_export_with_pins;
use topology::PinGrid;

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

/// 代表的なセルの一辺の長さ（平均面積の平方根）。
pub fn typical_cell_size(cells: &[Cell]) -> f64 {
    crate::selection::typical_cell_size(cells)
}

/// 現在のグリッドで塗られているセル全体のバウンディングボックス。
pub fn filled_bounds(doc: &Document, cells: &[Cell]) -> Option<BoundingBox> {
    let fills = doc.visible_fills();
    let pts: Vec<Point> = cells
        .iter()
        .filter(|c| fills.contains_key(&c.id))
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
    let padding = clamp_finite(options.padding, 0.0, MAX_PADDING, 0.1);
    let side = content * (1.0 + 2.0 * padding);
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
    let gap = clamp_finite(gap, 0.0, MAX_GAP, 0.0);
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

/// 結合後の輪郭（外輪郭 CW・穴 CCW 共通）を図形の内側方向へ `inset` だけ平行オフセットする。
pub fn inset_contour(contour: &[Point], inset: f64) -> Vec<Point> {
    let n = contour.len();
    if !inset.is_finite() || inset <= 1e-6 || n < 3 {
        return contour.to_vec();
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let prev = contour[(i + n - 1) % n];
        let cur = contour[i];
        let next = contour[(i + 1) % n];
        let u = [cur[0] - prev[0], cur[1] - prev[1]];
        let v = [next[0] - cur[0], next[1] - cur[1]];
        let lu = u[0].hypot(u[1]);
        let lv = v[0].hypot(v[1]);
        if lu < 1e-9 || lv < 1e-9 {
            out.push(cur);
            continue;
        }
        let n1 = [-u[1] / lu, u[0] / lu];
        let n2 = [-v[1] / lv, v[0] / lv];
        let bx = n1[0] + n2[0];
        let by = n1[1] + n2[1];
        let denom = bx * n1[0] + by * n1[1];
        if denom.abs() < 1e-4 {
            out.push([cur[0] + n1[0] * inset, cur[1] + n1[1] * inset]);
        } else {
            let scale = (inset / denom).clamp(-inset * 2.5, inset * 2.5);
            out.push([cur[0] + bx * scale, cur[1] + by * scale]);
        }
    }
    out
}

/// 塗り済みセルを小文字正規化した色文字列ごとにグルーピングする。
pub(crate) fn group_cells_by_color<'a>(
    fills: &Fills,
    cells: &'a [Cell],
) -> BTreeMap<String, Vec<&'a Cell>> {
    let mut grouped: BTreeMap<String, Vec<&'a Cell>> = BTreeMap::new();
    for cell in cells {
        if let Some(color) = fills.get(&cell.id) {
            grouped
                .entry(color.to_ascii_lowercase())
                .or_default()
                .push(cell);
        }
    }
    grouped
}

/// 同色結合パイプラインを全色まとめて 1 回で実行する（`SmoothMode::Off` 時はトポロジ解析をスキップし、
/// `On` 時も `PinGrid` を 1 回だけ構築して色グループ間で共有する）。
pub(crate) fn build_merged_color_shapes(
    fills: &Fills,
    cells: &[Cell],
    options: &ExportOptions,
    cell_size: f64,
) -> Vec<(String, Vec<Vec<Vec<Point>>>)> {
    let grouped = group_cells_by_color(fills, cells);
    let smooth_on = options.smoothing_active();
    let counts = if smooth_on {
        build_vertex_color_counts(fills, cells)
    } else {
        VertexColorCounts::new()
    };
    let pin_grid = smooth_on.then(|| PinGrid::build(&counts, options.smooth_scope, cell_size));

    let mut out = Vec::with_capacity(grouped.len());
    for (color, group_cells) in grouped {
        let shapes = merged_shapes_for_export_with_pins(
            &group_cells,
            options,
            cell_size,
            &counts,
            pin_grid.as_ref(),
        );
        if !shapes.is_empty() {
            out.push((color, shapes));
        }
    }
    out
}
