//! SVG / PNG 共通の書き出し設定（同色結合・余白トリム・パディング・セル間の隙間）。

use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;

use crate::CANVAS_SIZE;
use crate::document::Document;
use crate::geometry::{BoundingBox, Point, polygon_centroid, polygon_signed_area};
use crate::grids::Cell;

/// セル間の隙間の上限（セルを重心へ向けて縮める割合）。
pub const MAX_GAP: f64 = 0.4;
/// パディングの上限（内容の一辺に対する割合）。
pub const MAX_PADDING: f64 = 0.5;
/// 角丸の上限（代表的なセルの一辺に対する割合）。
pub const MAX_CORNER: f64 = 0.5;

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
    /// 角丸の半径（代表的なセルの一辺に対する割合、0.0〜0.5）。結合後の輪郭の角を丸める。
    pub corner: f64,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            merge_same_color: true,
            trim: false,
            padding: 0.1,
            gap: 0.0,
            corner: 0.0,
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

/// 任意のポリゴン群を `i_overlay` でユニオン結合し、輪郭の集合（形状 -> 輪郭 -> 頂点列）を返す。
pub fn union_polygons(polys: Vec<Vec<Point>>) -> Vec<Vec<Vec<Point>>> {
    let mut contours: Vec<Vec<Point>> = Vec::with_capacity(polys.len());
    for mut pts in polys {
        if pts.len() < 3 {
            continue;
        }
        // FillRule::NonZero で確実に和集合になるよう、巻き順を統一（正の符号付き面積）
        if polygon_signed_area(&pts) < 0.0 {
            pts.reverse();
        }
        contours.push(pts);
    }
    if contours.is_empty() {
        return Vec::new();
    }
    contours.simplify_shape(FillRule::NonZero)
}

/// 書き出し用のパス命令。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCmd {
    MoveTo(Point),
    LineTo(Point),
    /// 2 次ベジェ曲線（制御点, 終点）。
    QuadTo(Point, Point),
    Close,
}

/// 代表的なセルの一辺の長さ（平均面積の平方根）。
pub fn typical_cell_size(cells: &[Cell]) -> f64 {
    crate::selection::typical_cell_size(cells)
}

/// 閉じた輪郭を、各頂点で半径 `radius` の角丸にしたパス命令列へ変換する。
///
/// 丸めの長さは隣接辺の半分までに制限するため、短い辺が多い輪郭でも破綻しない。
/// `radius` が 0 以下なら折れ線のまま返す。
pub fn contour_path(contour: &[Point], radius: f64) -> Vec<PathCmd> {
    let n = contour.len();
    if n < 3 {
        return Vec::new();
    }
    if radius <= 0.0 {
        let mut cmds = Vec::with_capacity(n + 1);
        cmds.push(PathCmd::MoveTo(contour[0]));
        cmds.extend(contour[1..].iter().map(|&p| PathCmd::LineTo(p)));
        cmds.push(PathCmd::Close);
        return cmds;
    }

    let toward = |from: Point, to: Point, dist: f64| -> Point {
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-12 {
            return from;
        }
        let t = (dist / len).min(0.5);
        [from[0] + dx * t, from[1] + dy * t]
    };

    let mut cmds = Vec::with_capacity(n * 2 + 2);
    for i in 0..n {
        let prev = contour[(i + n - 1) % n];
        let cur = contour[i];
        let next = contour[(i + 1) % n];
        let a = toward(cur, prev, radius);
        let b = toward(cur, next, radius);
        if i == 0 {
            cmds.push(PathCmd::MoveTo(a));
        } else {
            cmds.push(PathCmd::LineTo(a));
        }
        cmds.push(PathCmd::QuadTo(cur, b));
    }
    cmds.push(PathCmd::Close);
    cmds
}
