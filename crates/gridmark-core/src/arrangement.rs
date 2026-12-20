//! 線と円で区切られた領域をセルにする「作図線グリッド」の汎用エンジン。
//!
//! 直線・円・線分などの作図線で描画領域を切り分け、切り取られた一つひとつの領域を
//! セルとして返す。重なり合う円（フラワー・オブ・ライフなど）のように、
//! タイルの繰り返しでは表せないグリッドもこれで作れる。

use std::collections::HashSet;
use std::f64::consts::PI;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::solver::Solver;
use i_overlay::float::overlay::OverlayOptions;
use i_overlay::float::slice::FloatSlice;

use crate::geometry::{Point, polygon_area, polygon_centroid, polygon_signed_area};
use crate::grids::Cell;
use crate::{DRAW_MAX, DRAW_MIN};

/// 作図線の集まり。
#[derive(Debug, Default, Clone)]
pub struct Construction {
    paths: Vec<Vec<Point>>,
}

/// これより小さい領域は、計算誤差による細片として捨てる（論理座標の面積）。
const MIN_FACE_AREA: f64 = 0.05;

impl Construction {
    pub fn new() -> Self {
        Self::default()
    }

    /// 線分を加える。
    pub fn segment(&mut self, a: Point, b: Point) {
        self.paths.push(vec![a, b]);
    }

    /// 点 `p` を通り、角度 `angle`（ラジアン）の向きの直線を加える（描画領域より十分長くする）。
    pub fn line(&mut self, p: Point, angle: f64) {
        let len = (DRAW_MAX - DRAW_MIN) * 3.0;
        let (s, c) = angle.sin_cos();
        self.segment([p[0] - c * len, p[1] - s * len], [p[0] + c * len, p[1] + s * len]);
    }

    /// 円を加える。`segments` 角形で近似し、頂点は角度 `phase` から等間隔に置く。
    /// 円どうしの交点が頂点に乗るよう、グリッドごとに分割数と位相を揃えると細片ができにくい。
    pub fn circle(&mut self, center: Point, radius: f64, segments: usize, phase: f64) {
        if radius <= 0.0 {
            return;
        }
        let n = segments.max(8);
        let mut pts: Vec<Point> = (0..n)
            .map(|k| {
                let a = phase + 2.0 * PI * k as f64 / n as f64;
                [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
            })
            .collect();
        pts.push(pts[0]);
        self.paths.push(pts);
    }

    /// 描画領域を作図線で切り分けてセルにする。セル ID は `{prefix}-{重心x10}-{重心y10}`。
    pub fn into_cells(self, prefix: &str) -> Vec<Cell> {
        let frame: Vec<Point> = vec![
            [DRAW_MIN, DRAW_MIN],
            [DRAW_MAX, DRAW_MIN],
            [DRAW_MAX, DRAW_MAX],
            [DRAW_MIN, DRAW_MAX],
        ];
        let mut faces = Vec::new();
        slice_into(&[frame], &self.paths, &mut faces, 0);
        faces_to_cells(faces, prefix)
    }
}

fn slice_options() -> OverlayOptions<f64> {
    let mut options = OverlayOptions::default();
    // 隣の領域と辺の頂点を揃える（バケツ塗りの隣接判定が辺の一致で行われるため）
    options.preserve_output_collinear = true;
    options.min_output_area = MIN_FACE_AREA;
    options
}

/// 図形（外周＋穴）を作図線で切り分け、穴のない領域だけを `out` に集める。
/// 穴の残った領域（円を囲む外側など）は、穴の中心を通る縦線でさらに切って穴をなくす。
fn slice_into(shape: &[Vec<Point>], paths: &[Vec<Point>], out: &mut Vec<Vec<Point>>, depth: u32) {
    let shapes = shape
        .to_vec()
        .slice_custom_by(&paths.to_vec(), FillRule::NonZero, slice_options(), Solver::default());
    for contours in shapes {
        let Some(outer) = contours.first() else {
            continue;
        };
        if contours.len() == 1 || depth >= 4 {
            out.push(outer.clone());
            continue;
        }
        // 穴の中心を通る縦線で切る
        let hole = &contours[1];
        let cx = hole.iter().map(|p| p[0]).sum::<f64>() / hole.len() as f64;
        let cut = vec![vec![[cx, DRAW_MIN - 10.0], [cx, DRAW_MAX + 10.0]]];
        slice_into(&contours, &cut, out, depth + 1);
    }
}

fn faces_to_cells(faces: Vec<Vec<Point>>, prefix: &str) -> Vec<Cell> {
    let mut cells: Vec<(Point, Vec<Point>)> = faces
        .into_iter()
        .filter(|f| f.len() >= 3 && polygon_area(f) >= MIN_FACE_AREA)
        .map(|mut f| {
            // 他のグリッドと同じく時計回り（SVG 座標で正の面積）に揃える
            if polygon_signed_area(&f) < 0.0 {
                f.reverse();
            }
            (polygon_centroid(&f), f)
        })
        .collect();
    // 生成順に依存しないよう、重心の位置（上から下、左から右）で並べる
    cells.sort_by(|a, b| {
        let ka = ((a.0[1] * 10.0).round() as i64, (a.0[0] * 10.0).round() as i64);
        let kb = ((b.0[1] * 10.0).round() as i64, (b.0[0] * 10.0).round() as i64);
        ka.cmp(&kb)
    });
    let mut used = HashSet::new();
    cells
        .into_iter()
        .map(|(c, points)| {
            let base = format!(
                "{prefix}-{}-{}",
                (c[0] * 10.0).round() as i64,
                (c[1] * 10.0).round() as i64
            );
            let mut id = base.clone();
            let mut k = 1;
            while !used.insert(id.clone()) {
                k += 1;
                id = format!("{base}-{k}");
            }
            Cell { id, points }
        })
        .collect()
}
