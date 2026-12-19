//! ペン・消しゴムの太さ（ブラシ範囲）と、同じ色のつながり領域の取得。

use std::collections::VecDeque;

use crate::document::Fills;
use crate::geometry::{Point, SpatialIndex, polygon_centroid};
use crate::grids::Cell;

/// ブラシの最小の太さ（1 マス）。
pub const MIN_BRUSH_SIZE: u8 = 1;
/// ブラシの最大の太さ。
pub const MAX_BRUSH_SIZE: u8 = 5;

/// 太さに応じたブラシ半径（論理座標）。太さ 1 は 0（カーソル下の 1 マスのみ）。
///
/// 太さが 1 増えるごとに、代表セル幅 1 つ分ずつ半径が広がる。境界上のセルが
/// 浮動小数点誤差で漏れないよう、わずかに余裕を持たせる。
pub fn brush_radius(size: u8, cell_size: f64) -> f64 {
    let size = size.clamp(MIN_BRUSH_SIZE, MAX_BRUSH_SIZE);
    (size - 1) as f64 * cell_size * 1.02
}

/// `pt` を中心とした太さ `size` のブラシが塗るセルの番号を返す。
///
/// カーソル下のセルは常に含み、そこから隣接セルをたどって重心が半径内にあるセルを集める。
/// 隣接関係でたどるため、正方形・三角形・六角形など格子の種類を問わず使える。
/// カーソルがどのセルにも乗っていなければ空を返す。
pub fn brush_cells(
    pt: Point,
    size: u8,
    cell_size: f64,
    cells: &[Cell],
    spatial: &SpatialIndex,
    adjacency: &[Vec<usize>],
) -> Vec<usize> {
    let Some(start) = spatial.hit_test(pt, cells) else {
        return Vec::new();
    };
    let radius = brush_radius(size, cell_size);
    if radius <= 0.0 || adjacency.len() != cells.len() {
        return vec![start];
    }
    let r2 = radius * radius;
    let within = |idx: usize| {
        let c = polygon_centroid(&cells[idx].points);
        let (dx, dy) = (c[0] - pt[0], c[1] - pt[1]);
        dx * dx + dy * dy <= r2
    };

    let mut visited = vec![false; cells.len()];
    let mut queue = VecDeque::new();
    let mut out = Vec::new();
    visited[start] = true;
    queue.push_back(start);
    while let Some(idx) = queue.pop_front() {
        out.push(idx);
        for &nb in &adjacency[idx] {
            if !visited[nb] {
                visited[nb] = true;
                if within(nb) {
                    queue.push_back(nb);
                }
            }
        }
    }
    out
}

/// `start` と同じ状態（同じ色、または未塗り同士）で隣接してつながるセルの番号を返す。
pub fn connected_region(
    cells: &[Cell],
    adjacency: &[Vec<usize>],
    fills: &Fills,
    start: usize,
) -> Vec<usize> {
    if start >= cells.len() || adjacency.len() != cells.len() {
        return Vec::new();
    }
    let target = fills.get(&cells[start].id);
    let mut visited = vec![false; cells.len()];
    let mut queue = VecDeque::new();
    let mut out = Vec::new();
    visited[start] = true;
    queue.push_back(start);
    while let Some(idx) = queue.pop_front() {
        out.push(idx);
        for &nb in &adjacency[idx] {
            if !visited[nb] && fills.get(&cells[nb].id) == target {
                visited[nb] = true;
                queue.push_back(nb);
            }
        }
    }
    out
}
