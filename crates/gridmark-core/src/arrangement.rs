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
use serde::{Deserialize, Serialize};

use crate::document::{Symmetry, symmetry_points};
use crate::geometry::{
    BoundingBox, Point, polygon_area, polygon_centroid, polygon_signed_area,
};
use crate::grids::Cell;
use crate::{CANVAS_CENTER, DRAW_MAX, DRAW_MIN, DRAW_SIZE};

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
        if hole.is_empty() {
            out.push(outer.clone());
            continue;
        }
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

/// ユーザーがキャンバス上へ自由に配置できる作図ガイド図形（論理座標 0..1000）。
///
/// 複数のガイド図形やベースグリッドが交差して切り分けた領域すべてが、そのまま塗れるセルになる。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GuideShape {
    /// 円（中心と半径）。
    Circle { cx: f64, cy: f64, r: f64 },
    /// 長方形（2 頂点）。
    Rect { x0: f64, y0: f64, x1: f64, y1: f64 },
    /// 線分、または 2 点を通る無限直線（`infinite == true`）。
    Line {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        #[serde(default)]
        infinite: bool,
    },
    /// 正多角形（中心・外接円半径・辺数・回転角［度］）。
    Polygon {
        cx: f64,
        cy: f64,
        r: f64,
        sides: u32,
        #[serde(default)]
        angle_deg: f64,
    },
}

/// 定番のロゴコンストラクション用プリセット。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuidePreset {
    /// 黄金比の同心円（1 : φ : φ² の 3 重円）。
    GoldenCircles,
    /// 三分割グリッド線（縦横 2 本ずつ）。
    RuleOfThirds,
    /// 中心十字＋45° 対角線。
    CrossAndDiagonals,
    /// ヴェシカ・ピスキス（重なり合う 2 つの円）。
    VesicaPiscis,
}

impl GuideShape {
    /// 作図パス（切り分け用の折れ線列）へ変換する。
    pub fn to_paths(&self) -> Vec<Vec<Point>> {
        match *self {
            GuideShape::Circle { cx, cy, r } => {
                if r <= 1.0 {
                    return Vec::new();
                }
                let n = 64usize;
                let mut pts: Vec<Point> = (0..n)
                    .map(|k| {
                        let a = 2.0 * PI * k as f64 / n as f64;
                        [cx + r * a.cos(), cy + r * a.sin()]
                    })
                    .collect();
                pts.push(pts[0]);
                vec![pts]
            }
            GuideShape::Rect { x0, y0, x1, y1 } => {
                let (min_x, max_x) = (x0.min(x1), x0.max(x1));
                let (min_y, max_y) = (y0.min(y1), y0.max(y1));
                if max_x - min_x <= 1.0 || max_y - min_y <= 1.0 {
                    return Vec::new();
                }
                vec![vec![
                    [min_x, min_y],
                    [max_x, min_y],
                    [max_x, max_y],
                    [min_x, max_y],
                    [min_x, min_y],
                ]]
            }
            GuideShape::Line {
                x0,
                y0,
                x1,
                y1,
                infinite,
            } => {
                let dx = x1 - x0;
                let dy = y1 - y0;
                let len = dx.hypot(dy);
                if len <= 1.0 {
                    return Vec::new();
                }
                if infinite {
                    let ext = (DRAW_MAX - DRAW_MIN) * 3.0;
                    let ux = dx / len;
                    let uy = dy / len;
                    vec![vec![
                        [x0 - ux * ext, y0 - uy * ext],
                        [x0 + ux * ext, y0 + uy * ext],
                    ]]
                } else {
                    vec![vec![[x0, y0], [x1, y1]]]
                }
            }
            GuideShape::Polygon {
                cx,
                cy,
                r,
                sides,
                angle_deg,
            } => {
                let n = sides.clamp(3, 24) as usize;
                if r <= 1.0 {
                    return Vec::new();
                }
                let base_angle = angle_deg.to_radians() - PI * 0.5;
                let mut pts: Vec<Point> = (0..n)
                    .map(|k| {
                        let a = base_angle + 2.0 * PI * k as f64 / n as f64;
                        [cx + r * a.cos(), cy + r * a.sin()]
                    })
                    .collect();
                pts.push(pts[0]);
                vec![pts]
            }
        }
    }

    /// 有限図形のバウンディングボックス（無限直線は `None`）。
    pub fn bbox(&self) -> Option<BoundingBox> {
        match *self {
            GuideShape::Circle { cx, cy, r } | GuideShape::Polygon { cx, cy, r, .. } => {
                Some(BoundingBox {
                    min_x: cx - r - 1.0,
                    min_y: cy - r - 1.0,
                    max_x: cx + r + 1.0,
                    max_y: cy + r + 1.0,
                })
            }
            GuideShape::Rect { x0, y0, x1, y1 } => Some(BoundingBox {
                min_x: x0.min(x1) - 1.0,
                min_y: y0.min(y1) - 1.0,
                max_x: x0.max(x1) + 1.0,
                max_y: y0.max(y1) + 1.0,
            }),
            GuideShape::Line {
                x0,
                y0,
                x1,
                y1,
                infinite,
            } => {
                if infinite {
                    None
                } else {
                    Some(BoundingBox {
                        min_x: x0.min(x1) - 1.0,
                        min_y: y0.min(y1) - 1.0,
                        max_x: x0.max(x1) + 1.0,
                        max_y: y0.max(y1) + 1.0,
                    })
                }
            }
        }
    }

    /// スナップ候補となる特徴点（中心・端点・四隅など）。
    pub fn anchor_points(&self) -> Vec<Point> {
        match *self {
            GuideShape::Circle { cx, cy, r } => vec![
                [cx, cy],
                [cx + r, cy],
                [cx - r, cy],
                [cx, cy + r],
                [cx, cy - r],
            ],
            GuideShape::Rect { x0, y0, x1, y1 } => vec![
                [x0, y0],
                [x1, y0],
                [x1, y1],
                [x0, y1],
                [(x0 + x1) * 0.5, (y0 + y1) * 0.5],
            ],
            GuideShape::Line { x0, y0, x1, y1, .. } => {
                vec![[x0, y0], [x1, y1], [(x0 + x1) * 0.5, (y0 + y1) * 0.5]]
            }
            GuideShape::Polygon { cx, cy, .. } => {
                let mut pts = vec![[cx, cy]];
                if let Some(ring) = self.to_paths().into_iter().next() {
                    pts.extend(ring.into_iter().take(12));
                }
                pts
            }
        }
    }

    /// 点 `pt` からガイドの輪郭線までの最短距離（右クリック削除のヒット判定用）。
    pub fn hit_distance(&self, pt: Point) -> f64 {
        let paths = self.to_paths();
        let mut best = f64::INFINITY;
        for path in paths {
            for win in path.windows(2) {
                let d = point_to_segment_dist(pt, win[0], win[1]);
                if d < best {
                    best = d;
                }
            }
        }
        best
    }

    /// パネル一覧用の短い日本語ラベル。
    pub fn label(&self) -> String {
        match *self {
            GuideShape::Circle { r, .. } => format!("円 (R={:.0})", r),
            GuideShape::Rect { x0, y0, x1, y1 } => {
                format!("長方形 ({:.0}×{:.0})", (x1 - x0).abs(), (y1 - y0).abs())
            }
            GuideShape::Line { infinite, .. } => {
                if infinite {
                    "直線".to_string()
                } else {
                    "線分".to_string()
                }
            }
            GuideShape::Polygon { sides, r, .. } => format!("正{sides}角形 (R={:.0})", r),
        }
    }

    fn approx_eq(&self, other: &Self) -> bool {
        let eq = |a: f64, b: f64| (a - b).abs() < 0.5;
        match (self, other) {
            (
                GuideShape::Circle {
                    cx: x1,
                    cy: y1,
                    r: r1,
                },
                GuideShape::Circle {
                    cx: x2,
                    cy: y2,
                    r: r2,
                },
            ) => eq(*x1, *x2) && eq(*y1, *y2) && eq(*r1, *r2),
            (
                GuideShape::Rect {
                    x0: ax0,
                    y0: ay0,
                    x1: ax1,
                    y1: ay1,
                },
                GuideShape::Rect {
                    x0: bx0,
                    y0: by0,
                    x1: bx1,
                    y1: by1,
                },
            ) => {
                eq(ax0.min(*ax1), bx0.min(*bx1))
                    && eq(ax0.max(*ax1), bx0.max(*bx1))
                    && eq(ay0.min(*ay1), by0.min(*by1))
                    && eq(ay0.max(*ay1), by0.max(*by1))
            }
            (
                GuideShape::Line {
                    x0: ax0,
                    y0: ay0,
                    x1: ax1,
                    y1: ay1,
                    infinite: ai,
                },
                GuideShape::Line {
                    x0: bx0,
                    y0: by0,
                    x1: bx1,
                    y1: by1,
                    infinite: bi,
                },
            ) => {
                ai == bi
                    && ((eq(*ax0, *bx0) && eq(*ay0, *by0) && eq(*ax1, *bx1) && eq(*ay1, *by1))
                        || (eq(*ax0, *bx1) && eq(*ay0, *by1) && eq(*ax1, *bx0) && eq(*ay1, *by0)))
            }
            (
                GuideShape::Polygon {
                    cx: x1,
                    cy: y1,
                    r: r1,
                    sides: s1,
                    angle_deg: a1,
                },
                GuideShape::Polygon {
                    cx: x2,
                    cy: y2,
                    r: r2,
                    sides: s2,
                    angle_deg: a2,
                },
            ) => s1 == s2 && eq(*x1, *x2) && eq(*y1, *y2) && eq(*r1, *r2) && eq(*a1, *a2),
            _ => false,
        }
    }
}

fn point_to_segment_dist(p: Point, a: Point, b: Point) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-12 {
        return (p[0] - a[0]).hypot(p[1] - a[1]);
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len_sq).clamp(0.0, 1.0);
    let proj = [a[0] + dx * t, a[1] + dy * t];
    (p[0] - proj[0]).hypot(p[1] - proj[1])
}

fn bboxes_overlap(a: BoundingBox, b: BoundingBox) -> bool {
    a.min_x <= b.max_x && a.max_x >= b.min_x && a.min_y <= b.max_y && a.max_y >= b.min_y
}

/// ベースセル群を作図ガイド図形で切り分ける。
///
/// - `guides` が空なら `base_cells` をそのまま返す。
/// - `guides_only == true` ならベースグリッドを使わず、`guides` だけで描画領域を切り分ける（Logo Grid モード）。
/// - `guides_only == false` なら、ガイドの BBox と交差するベースセルだけを細分化し、無関係なセルはそのまま保持する。
pub fn slice_cells_with_guides(
    base_cells: &[Cell],
    guides: &[GuideShape],
    guides_only: bool,
) -> Vec<Cell> {
    if guides.is_empty() {
        return base_cells.to_vec();
    }

    if guides_only {
        let mut c = Construction::new();
        for g in guides {
            for path in g.to_paths() {
                c.paths.push(path);
            }
        }
        return c.into_cells("guide");
    }

    let prepared: Vec<(Option<BoundingBox>, Vec<Vec<Point>>)> = guides
        .iter()
        .map(|g| (g.bbox(), g.to_paths()))
        .filter(|(_, paths)| !paths.is_empty())
        .collect();
    if prepared.is_empty() {
        return base_cells.to_vec();
    }

    let mut out: Vec<Cell> = Vec::with_capacity(base_cells.len());
    let mut sliced_faces: Vec<Vec<Point>> = Vec::new();
    let mut used_ids: HashSet<String> = HashSet::with_capacity(base_cells.len());

    for cell in base_cells {
        let Some(cb) = BoundingBox::from_points(&cell.points) else {
            continue;
        };
        let mut local_paths: Vec<Vec<Point>> = Vec::new();
        for (gb, paths) in &prepared {
            if gb.is_none_or(|b| bboxes_overlap(cb, b)) {
                local_paths.extend(paths.iter().cloned());
            }
        }
        if local_paths.is_empty() {
            used_ids.insert(cell.id.clone());
            out.push(cell.clone());
        } else {
            let mut poly = cell.points.clone();
            if polygon_signed_area(&poly) < 0.0 {
                poly.reverse();
            }
            slice_into(&[poly], &local_paths, &mut sliced_faces, 0);
        }
    }

    if !sliced_faces.is_empty() {
        for mut c in faces_to_cells(sliced_faces, "guide") {
            let base = c.id.clone();
            let mut k = 1;
            while !used_ids.insert(c.id.clone()) {
                k += 1;
                c.id = format!("{base}-{k}");
            }
            out.push(c);
        }
    }
    out
}

/// 対称モードに応じて作図ガイドの対称コピーを生成する（重複は除去）。
pub fn symmetry_guide_shapes(guide: &GuideShape, symmetry: Symmetry) -> Vec<GuideShape> {
    if symmetry == Symmetry::None {
        return vec![guide.clone()];
    }
    let mut out: Vec<GuideShape> = Vec::new();
    let mut push_unique = |g: GuideShape| {
        if !out.iter().any(|e| e.approx_eq(&g)) {
            out.push(g);
        }
    };

    match *guide {
        GuideShape::Circle { cx, cy, r } => {
            for p in symmetry_points([cx, cy], symmetry) {
                push_unique(GuideShape::Circle {
                    cx: p[0],
                    cy: p[1],
                    r,
                });
            }
        }
        GuideShape::Rect { x0, y0, x1, y1 } => {
            let p0s = symmetry_points([x0, y0], symmetry);
            let p1s = symmetry_points([x1, y1], symmetry);
            for (a, b) in p0s.into_iter().zip(p1s) {
                push_unique(GuideShape::Rect {
                    x0: a[0],
                    y0: a[1],
                    x1: b[0],
                    y1: b[1],
                });
            }
        }
        GuideShape::Line {
            x0,
            y0,
            x1,
            y1,
            infinite,
        } => {
            let p0s = symmetry_points([x0, y0], symmetry);
            let p1s = symmetry_points([x1, y1], symmetry);
            for (a, b) in p0s.into_iter().zip(p1s) {
                push_unique(GuideShape::Line {
                    x0: a[0],
                    y0: a[1],
                    x1: b[0],
                    y1: b[1],
                    infinite,
                });
            }
        }
        GuideShape::Polygon {
            cx,
            cy,
            r,
            sides,
            angle_deg,
        } => {
            let rad = angle_deg.to_radians();
            let dir_pt = [cx + rad.cos() * 10.0, cy + rad.sin() * 10.0];
            let centers = symmetry_points([cx, cy], symmetry);
            let dirs = symmetry_points(dir_pt, symmetry);
            for (p, dp) in centers.into_iter().zip(dirs) {
                let new_angle = (dp[1] - p[1]).atan2(dp[0] - p[0]).to_degrees();
                push_unique(GuideShape::Polygon {
                    cx: p[0],
                    cy: p[1],
                    r,
                    sides,
                    angle_deg: new_angle,
                });
            }
        }
    }
    out
}

/// キャンバス基準点・既存ガイドの特徴点・グリッド頂点へ吸着（スナップ）する。
pub fn snap_guide_point(
    pt: Point,
    cells: &[Cell],
    guides: &[GuideShape],
    snap_radius: f64,
) -> (Point, bool) {
    let mut best = pt;
    let mut best_d2 = snap_radius * snap_radius;
    let mut snapped = false;

    let mut check = |cand: Point| {
        let d2 = (cand[0] - pt[0]).powi(2) + (cand[1] - pt[1]).powi(2);
        if d2 <= best_d2 {
            best_d2 = d2;
            best = cand;
            snapped = true;
        }
    };

    // 1. 描画領域の 3×3 基準点（四隅・各辺の中点・中心）
    for &x in &[DRAW_MIN, CANVAS_CENTER, DRAW_MAX] {
        for &y in &[DRAW_MIN, CANVAS_CENTER, DRAW_MAX] {
            check([x, y]);
        }
    }
    // 2. 既存ガイドの特徴点（中心・端点・四隅）
    for g in guides {
        for p in g.anchor_points() {
            check(p);
        }
    }
    // 3. ベースグリッドの頂点・重心（セル数が多すぎない範囲）
    if cells.len() <= 2048 {
        for c in cells {
            check(polygon_centroid(&c.points));
            for &p in &c.points {
                check(p);
            }
        }
    }

    (best, snapped)
}

/// 定番のロゴコンストラクション用ガイドプリセットを生成する。
pub fn preset_guides(preset: GuidePreset) -> Vec<GuideShape> {
    let r_max = DRAW_SIZE * 0.45;
    // GOLDEN_RATIO is not in every supported toolchain yet, so keep the literal.
    #[allow(clippy::approx_constant)]
    let phi = 1.618_033_988_75;
    match preset {
        GuidePreset::GoldenCircles => vec![
            GuideShape::Circle {
                cx: CANVAS_CENTER,
                cy: CANVAS_CENTER,
                r: r_max,
            },
            GuideShape::Circle {
                cx: CANVAS_CENTER,
                cy: CANVAS_CENTER,
                r: r_max / phi,
            },
            GuideShape::Circle {
                cx: CANVAS_CENTER,
                cy: CANVAS_CENTER,
                r: r_max / (phi * phi),
            },
        ],
        GuidePreset::RuleOfThirds => {
            let t1 = DRAW_MIN + DRAW_SIZE / 3.0;
            let t2 = DRAW_MIN + DRAW_SIZE * 2.0 / 3.0;
            vec![
                GuideShape::Line {
                    x0: t1,
                    y0: DRAW_MIN,
                    x1: t1,
                    y1: DRAW_MAX,
                    infinite: true,
                },
                GuideShape::Line {
                    x0: t2,
                    y0: DRAW_MIN,
                    x1: t2,
                    y1: DRAW_MAX,
                    infinite: true,
                },
                GuideShape::Line {
                    x0: DRAW_MIN,
                    y0: t1,
                    x1: DRAW_MAX,
                    y1: t1,
                    infinite: true,
                },
                GuideShape::Line {
                    x0: DRAW_MIN,
                    y0: t2,
                    x1: DRAW_MAX,
                    y1: t2,
                    infinite: true,
                },
            ]
        }
        GuidePreset::CrossAndDiagonals => vec![
            GuideShape::Line {
                x0: CANVAS_CENTER,
                y0: DRAW_MIN,
                x1: CANVAS_CENTER,
                y1: DRAW_MAX,
                infinite: true,
            },
            GuideShape::Line {
                x0: DRAW_MIN,
                y0: CANVAS_CENTER,
                x1: DRAW_MAX,
                y1: CANVAS_CENTER,
                infinite: true,
            },
            GuideShape::Line {
                x0: DRAW_MIN,
                y0: DRAW_MIN,
                x1: DRAW_MAX,
                y1: DRAW_MAX,
                infinite: true,
            },
            GuideShape::Line {
                x0: DRAW_MAX,
                y0: DRAW_MIN,
                x1: DRAW_MIN,
                y1: DRAW_MAX,
                infinite: true,
            },
        ],
        GuidePreset::VesicaPiscis => {
            let r = DRAW_SIZE * 0.32;
            let dx = r * 0.5;
            vec![
                GuideShape::Circle {
                    cx: CANVAS_CENTER - dx,
                    cy: CANVAS_CENTER,
                    r,
                },
                GuideShape::Circle {
                    cx: CANVAS_CENTER + dx,
                    cy: CANVAS_CENTER,
                    r,
                },
            ]
        }
    }
}
