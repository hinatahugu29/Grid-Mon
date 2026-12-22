//! 範囲選択したセル群の移動・複製・反転・回転と、コピー＆ペースト用の幾何クリップボード。

use std::collections::BTreeSet;

use crate::document::Fills;
use crate::geometry::{BoundingBox, Point, SpatialIndex, polygon_area, polygon_centroid};
use crate::grids::Cell;

/// 選択範囲に適用する変換。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SelectionTransform {
    /// 平行移動（論理座標）。
    Translate(f64, f64),
    /// 選択範囲の中心を通る縦軸で左右反転。
    FlipHorizontal,
    /// 選択範囲の中心を通る横軸で上下反転。
    FlipVertical,
    /// 時計回りに 90° 回転。
    RotateCw,
    /// 反時計回りに 90° 回転。
    RotateCcw,
}

/// 2 点を対角とする矩形に重心が入るセルを返す（矩形が小さすぎる場合は始点のセル）。
pub fn select_in_rect(cells: &[Cell], spatial: &SpatialIndex, a: Point, b: Point) -> Vec<usize> {
    let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
    let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
    let mut out: Vec<usize> = spatial
        .query_rect(x0, y0, x1, y1)
        .into_iter()
        .filter(|&i| {
            let Some(c) = cells.get(i) else {
                return false;
            };
            if c.points.len() < 3 {
                return false;
            }
            let p = polygon_centroid(&c.points);
            p[0] >= x0 && p[0] <= x1 && p[1] >= y0 && p[1] <= y1
        })
        .collect();
    if out.is_empty()
        && let Some(idx) = spatial.hit_test(a, cells)
    {
        out.push(idx);
    }
    out
}

/// セルの代表的な一辺の長さ（平均面積の平方根）。矢印キーでの 1 セル移動などに使う。
pub fn typical_cell_size(cells: &[Cell]) -> f64 {
    if cells.is_empty() {
        return 1.0;
    }
    let total: f64 = cells.iter().map(|c| polygon_area(&c.points)).sum();
    (total / cells.len() as f64).sqrt().max(1.0)
}

fn selection_bounds(cells: &[Cell], selection: &[usize]) -> Option<BoundingBox> {
    let pts: Vec<Point> = selection
        .iter()
        .filter_map(|&i| cells.get(i))
        .flat_map(|c| c.points.iter().copied())
        .collect();
    BoundingBox::from_points(&pts)
}

/// 変換を点へ適用する関数を作る。
///
/// 回転の中心は、選択範囲中心を含むセルの重心へスナップする。
/// これにより四角グリッドでは回転後の重心がセル境界上に乗らず、形が崩れない。
fn point_mapper(
    cells: &[Cell],
    spatial: &SpatialIndex,
    selection: &[usize],
    transform: SelectionTransform,
) -> Option<impl Fn(Point) -> Point> {
    let bb = selection_bounds(cells, selection)?;
    let center = [(bb.min_x + bb.max_x) * 0.5, (bb.min_y + bb.max_y) * 0.5];
    let pivot = match transform {
        SelectionTransform::RotateCw | SelectionTransform::RotateCcw => spatial
            .hit_test(center, cells)
            .map(|i| polygon_centroid(&cells[i].points))
            .unwrap_or(center),
        _ => center,
    };
    Some(move |p: Point| -> Point {
        let (dx, dy) = (p[0] - pivot[0], p[1] - pivot[1]);
        match transform {
            SelectionTransform::Translate(tx, ty) => [p[0] + tx, p[1] + ty],
            SelectionTransform::FlipHorizontal => [pivot[0] - dx, p[1]],
            SelectionTransform::FlipVertical => [p[0], pivot[1] - dy],
            // 画面座標（y 下向き）での時計回り
            SelectionTransform::RotateCw => [pivot[0] - dy, pivot[1] + dx],
            SelectionTransform::RotateCcw => [pivot[0] + dy, pivot[1] - dx],
        }
    })
}

/// 選択範囲を変換して新しい塗り状態と、変換後の選択範囲を返す。
///
/// 未塗りのセルは透明として扱い、移動先の既存の塗りを消さない。
/// `keep_source` が true なら元の塗りを残す（複製）。
/// 変換先がキャンバス外になるセルは失われる。
pub fn transform_selection(
    cells: &[Cell],
    spatial: &SpatialIndex,
    fills: &Fills,
    selection: &[usize],
    transform: SelectionTransform,
    keep_source: bool,
) -> (Fills, Vec<usize>) {
    let Some(map) = point_mapper(cells, spatial, selection, transform) else {
        return (fills.clone(), selection.to_vec());
    };

    let mut writes: Vec<(usize, String)> = Vec::new();
    let mut new_selection: BTreeSet<usize> = BTreeSet::new();
    for &idx in selection {
        let Some(cell) = cells.get(idx) else {
            continue;
        };
        let Some(target) = spatial.hit_test(map(polygon_centroid(&cell.points)), cells) else {
            continue;
        };
        new_selection.insert(target);
        if let Some(color) = fills.get(&cell.id) {
            writes.push((target, color.clone()));
        }
    }

    let mut out = fills.clone();
    if !keep_source {
        for &idx in selection {
            if let Some(cell) = cells.get(idx) {
                out.remove(&cell.id);
            }
        }
    }
    for (target, color) in writes {
        out.insert(cells[target].id.clone(), color);
    }
    (out, new_selection.into_iter().collect())
}

/// 選択範囲のうち塗られているセルを消去し、変更があれば true を返す。
pub fn erase_selection(cells: &[Cell], fills: &mut Fills, selection: &[usize]) -> bool {
    let mut changed = false;
    for &idx in selection {
        if let Some(cell) = cells.get(idx) {
            changed |= fills.remove(&cell.id).is_some();
        }
    }
    changed
}

/// コピーした内容。グリッドに依存しない「重心座標と色」の組で持つため、
/// 別のグリッド種別・密度へも貼り付けられる。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SelectionClipboard {
    /// 選択範囲に含まれていたセルの重心（未塗りも含む）。
    pub points: Vec<Point>,
    /// 塗られていたセルの重心と色。
    pub colored: Vec<(Point, String)>,
}

impl SelectionClipboard {
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}

/// 選択範囲をクリップボード形式へ変換する。
pub fn copy_selection(cells: &[Cell], fills: &Fills, selection: &[usize]) -> SelectionClipboard {
    let mut clip = SelectionClipboard::default();
    for &idx in selection {
        let Some(cell) = cells.get(idx) else {
            continue;
        };
        let c = polygon_centroid(&cell.points);
        clip.points.push(c);
        if let Some(color) = fills.get(&cell.id) {
            clip.colored.push((c, color.clone()));
        }
    }
    clip
}

/// クリップボードの内容を元の位置へ貼り付け、新しい塗り状態と貼り付け範囲（選択範囲）を返す。
pub fn paste_clipboard(
    cells: &[Cell],
    spatial: &SpatialIndex,
    fills: &Fills,
    clip: &SelectionClipboard,
) -> (Fills, Vec<usize>) {
    let mut out = fills.clone();
    let mut selection: BTreeSet<usize> = BTreeSet::new();
    for &p in &clip.points {
        if let Some(idx) = spatial.hit_test(p, cells) {
            selection.insert(idx);
        }
    }
    for (p, color) in &clip.colored {
        if let Some(idx) = spatial.hit_test(*p, cells) {
            out.insert(cells[idx].id.clone(), color.clone());
        }
    }
    (out, selection.into_iter().collect())
}
