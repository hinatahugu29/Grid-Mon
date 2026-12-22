//! 図形ツール（直線・矩形・楕円）で塗るセルの選択。

use std::collections::BTreeSet;

use crate::document::{Symmetry, symmetry_points};
use crate::geometry::{Point, SpatialIndex, polygon_centroid};
use crate::grids::Cell;
use crate::selection::typical_cell_size;

/// 図形ツールの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    /// 始点から終点までの直線上のセル。
    Line,
    /// 2 点を対角とする矩形に重心が入るセル（塗りつぶし）。
    Rect,
    /// 2 点を対角とする矩形に内接する楕円に重心が入るセル（塗りつぶし）。
    Ellipse,
}

/// 直線サンプリングの間隔（論理座標）。
const LINE_STEP: f64 = 4.0;

/// 図形が覆うセルのインデックスを、対称モードの像も含めて昇順で返す。
pub fn shape_cell_indices(
    kind: ShapeKind,
    a: Point,
    b: Point,
    cells: &[Cell],
    spatial: &SpatialIndex,
    symmetry: Symmetry,
) -> Vec<usize> {
    let mut base: BTreeSet<usize> = BTreeSet::new();

    match kind {
        ShapeKind::Line => {
            let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            // セル幅の 1/4 間隔でサンプリングし、高密度（96〜256）の斜め線でも途切れないようにする
            let step = (typical_cell_size(cells) * 0.25).clamp(0.4, LINE_STEP);
            let steps = (len / step).ceil().max(1.0) as usize;
            for i in 0..=steps {
                let t = i as f64 / steps as f64;
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                if let Some(idx) = spatial.hit_test(p, cells) {
                    base.insert(idx);
                }
            }
        }
        ShapeKind::Rect | ShapeKind::Ellipse => {
            let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
            let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
            let (cx, cy) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
            let (rx, ry) = ((x1 - x0) * 0.5, (y1 - y0) * 0.5);
            let candidates = spatial.query_rect(x0, y0, x1, y1);
            for idx in candidates {
                let Some(cell) = cells.get(idx) else {
                    continue;
                };
                if cell.points.len() < 3 {
                    continue;
                }
                let c = polygon_centroid(&cell.points);
                let inside = if kind == ShapeKind::Rect {
                    c[0] >= x0 && c[0] <= x1 && c[1] >= y0 && c[1] <= y1
                } else if rx > 1e-6 && ry > 1e-6 {
                    let nx = (c[0] - cx) / rx;
                    let ny = (c[1] - cy) / ry;
                    nx * nx + ny * ny <= 1.0
                } else {
                    false
                };
                if inside {
                    base.insert(idx);
                }
            }
            // ドラッグ量が小さく重心を含まない場合でも、始点のセルは塗る
            if base.is_empty()
                && let Some(idx) = spatial.hit_test(a, cells)
            {
                base.insert(idx);
            }
        }
    }

    if symmetry == Symmetry::None {
        return base.into_iter().collect();
    }
    let mut out = base.clone();
    for &idx in &base {
        let c = polygon_centroid(&cells[idx].points);
        for p in symmetry_points(c, symmetry).into_iter().skip(1) {
            if let Some(j) = spatial.hit_test(p, cells) {
                out.insert(j);
            }
        }
    }
    out.into_iter().collect()
}
