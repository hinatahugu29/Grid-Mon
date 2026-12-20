//! 各種グリッドの決定的なセル生成。

use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

use crate::geometry::{BoundingBox, Point, clip_polygon_to_rect};
use crate::{CANVAS_CENTER, CANVAS_SIZE, DRAW_MAX, DRAW_MIN, DRAW_SIZE};

/// グリッド種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GridType {
    Square,
    Diag,
    Tri,
    Hex,
    Polar,
    Iso,
    Diamond,
    CircleInSquare,
}

impl GridType {
    pub const ALL: [GridType; 8] = [
        GridType::Square,
        GridType::Diag,
        GridType::Tri,
        GridType::Hex,
        GridType::Polar,
        GridType::Iso,
        GridType::Diamond,
        GridType::CircleInSquare,
    ];

    pub fn id_prefix(self) -> &'static str {
        match self {
            GridType::Square => "s",
            GridType::Diag => "d",
            GridType::Tri => "t",
            GridType::Hex => "h",
            GridType::Polar => "p",
            GridType::Iso => "i",
            GridType::Diamond => "m",
            GridType::CircleInSquare => "c",
        }
    }
}

/// グリッド生成パラメータ。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GridParams {
    #[serde(rename = "type")]
    pub grid_type: GridType,
    pub density: u32,
}

impl Default for GridParams {
    fn default() -> Self {
        Self {
            grid_type: GridType::Square,
            density: 8,
        }
    }
}

impl GridParams {
    pub const MIN_DENSITY: u32 = 3;
    pub const MAX_DENSITY: u32 = 96;

    pub fn clamped_density(&self) -> u32 {
        self.density.clamp(Self::MIN_DENSITY, Self::MAX_DENSITY)
    }
}

/// 塗りの最小単位となるセル。
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub id: String,
    pub points: Vec<Point>,
}

/// パラメータからセル配列を決定的に生成する純粋関数。
pub fn generate_cells(params: &GridParams) -> Vec<Cell> {
    let density = params.clamped_density();
    match params.grid_type {
        GridType::Square => generate_square(density),
        GridType::Diag => generate_diag(density),
        GridType::Tri => generate_tri(density),
        GridType::Hex => generate_hex(density),
        GridType::Polar => generate_polar(density),
        GridType::Iso => generate_iso(density),
        GridType::Diamond => generate_diamond(density),
        GridType::CircleInSquare => generate_circle_in_square(density),
    }
}

/// 1. 四角グリッド: n x n
fn generate_square(n: u32) -> Vec<Cell> {
    let step = DRAW_SIZE / n as f64;
    let mut cells = Vec::with_capacity((n * n) as usize);
    for r in 0..n {
        let y0 = DRAW_MIN + r as f64 * step;
        let y1 = DRAW_MIN + (r + 1) as f64 * step;
        for c in 0..n {
            let x0 = DRAW_MIN + c as f64 * step;
            let x1 = DRAW_MIN + (c + 1) as f64 * step;
            cells.push(Cell {
                id: format!("s-{r}-{c}"),
                points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
            });
        }
    }
    cells
}

/// 2. 四角＋対角線グリッド: 各正方形を両対角線で 4 分割
fn generate_diag(n: u32) -> Vec<Cell> {
    let step = DRAW_SIZE / n as f64;
    let mut cells = Vec::with_capacity((n * n * 4) as usize);
    for r in 0..n {
        let y0 = DRAW_MIN + r as f64 * step;
        let y1 = DRAW_MIN + (r + 1) as f64 * step;
        let ym = (y0 + y1) * 0.5;
        for c in 0..n {
            let x0 = DRAW_MIN + c as f64 * step;
            let x1 = DRAW_MIN + (c + 1) as f64 * step;
            let xm = (x0 + x1) * 0.5;

            let tl = [x0, y0];
            let tr = [x1, y0];
            let br = [x1, y1];
            let bl = [x0, y1];
            let mid = [xm, ym];

            // 0: 上, 1: 右, 2: 下, 3: 左
            cells.push(Cell {
                id: format!("d-{r}-{c}-0"),
                points: vec![tl, tr, mid],
            });
            cells.push(Cell {
                id: format!("d-{r}-{c}-1"),
                points: vec![tr, br, mid],
            });
            cells.push(Cell {
                id: format!("d-{r}-{c}-2"),
                points: vec![br, bl, mid],
            });
            cells.push(Cell {
                id: format!("d-{r}-{c}-3"),
                points: vec![bl, tl, mid],
            });
        }
    }
    cells
}

/// 3. 三角形グリッド（正三角形格子、キャンバス中心対称）
fn generate_tri(n: u32) -> Vec<Cell> {
    let side = DRAW_SIZE / n as f64;
    let h = side * 3.0_f64.sqrt() * 0.5;
    let half = side * 0.5;

    let draw_bbox = BoundingBox {
        min_x: DRAW_MIN,
        min_y: DRAW_MIN,
        max_x: DRAW_MAX,
        max_y: DRAW_MAX,
    };

    let max_rows = ((DRAW_SIZE * 0.5) / h).ceil() as i32 + 1;
    let max_cols = ((DRAW_SIZE * 0.5) / half).ceil() as i32 + 2;

    let mut cells = Vec::new();
    for r in -max_rows..max_rows {
        let y_top = CANVAS_CENTER + r as f64 * h;
        let y_bot = y_top + h;
        for c in -max_cols..max_cols {
            let x_center = CANVAS_CENTER + c as f64 * half;
            // (r + c) の偶奇で上向き・下向きを交互に配置し、中心対称を保つ
            let up = (r + c).rem_euclid(2) == 0;
            let raw = if up {
                vec![
                    [x_center, y_top],
                    [x_center + half, y_bot],
                    [x_center - half, y_bot],
                ]
            } else {
                vec![
                    [x_center - half, y_top],
                    [x_center + half, y_top],
                    [x_center, y_bot],
                ]
            };

            let Some(bbox) = BoundingBox::from_points(&raw) else {
                continue;
            };
            if !bbox.intersects(&draw_bbox) {
                continue;
            }
            let clipped = clip_polygon_to_rect(&raw, 0.0, 0.0, CANVAS_SIZE, CANVAS_SIZE);
            if clipped.len() >= 3 {
                let dir = if up { "u" } else { "d" };
                cells.push(Cell {
                    id: format!("t-{r}-{c}-{dir}"),
                    points: clipped,
                });
            }
        }
    }
    cells
}

/// 4. 六角形グリッド（flat-top ハニカム、中心 (q=0, r=0) をキャンバス中心に配置）
fn generate_hex(n: u32) -> Vec<Cell> {
    // 密度 n に応じて外接円半径を決定
    let radius = DRAW_SIZE / (n as f64 * 1.5 + 0.5);
    let sqrt3 = 3.0_f64.sqrt();

    let draw_bbox = BoundingBox {
        min_x: DRAW_MIN,
        min_y: DRAW_MIN,
        max_x: DRAW_MAX,
        max_y: DRAW_MAX,
    };

    let q_range = ((DRAW_SIZE * 0.5) / (1.5 * radius)).ceil() as i32 + 2;
    let r_range = ((DRAW_SIZE * 0.5) / (sqrt3 * radius)).ceil() as i32 + q_range + 2;

    let mut cells = Vec::new();
    for q in -q_range..=q_range {
        for r in -r_range..=r_range {
            let cx = CANVAS_CENTER + radius * 1.5 * q as f64;
            let cy = CANVAS_CENTER + radius * sqrt3 * (r as f64 + q as f64 * 0.5);

            // 粗い範囲チェック
            if cx + radius < DRAW_MIN
                || cx - radius > DRAW_MAX
                || cy + radius < DRAW_MIN
                || cy - radius > DRAW_MAX
            {
                continue;
            }

            let mut raw = Vec::with_capacity(6);
            for k in 0..6 {
                let angle = (k as f64) * PI / 3.0; // flat-top: 0, 60, 120, 180, 240, 300 deg
                raw.push([cx + radius * angle.cos(), cy + radius * angle.sin()]);
            }

            let Some(bbox) = BoundingBox::from_points(&raw) else {
                continue;
            };
            if !bbox.intersects(&draw_bbox) {
                continue;
            }

            let clipped = clip_polygon_to_rect(&raw, 0.0, 0.0, CANVAS_SIZE, CANVAS_SIZE);
            if clipped.len() >= 3 {
                cells.push(Cell {
                    id: format!("h-{q}-{r}"),
                    points: clipped,
                });
            }
        }
    }
    cells
}

/// 5. 放射・同心円グリッド: リング x セクター（円弧は固定分割数でポリゴン近似）
fn generate_polar(density: u32) -> Vec<Cell> {
    let sectors = density * 2;
    let rings = (density / 2).max(2);
    let max_r = DRAW_SIZE * 0.5;
    let arc_steps: usize = if density > 48 {
        2
    } else if density > 24 {
        4
    } else {
        8
    };

    let mut cells = Vec::with_capacity((rings * sectors) as usize);
    let sector_angle = 2.0 * PI / sectors as f64;
    let start_offset = -PI * 0.5; // 12時方向を境界線にして対称性を確保

    for ring in 0..rings {
        let r0 = max_r * (ring as f64) / (rings as f64);
        let r1 = max_r * ((ring + 1) as f64) / (rings as f64);

        for sector in 0..sectors {
            let a0 = start_offset + (sector as f64) * sector_angle;
            let a1 = a0 + sector_angle;

            let mut points = Vec::with_capacity(if ring == 0 {
                arc_steps + 2
            } else {
                (arc_steps + 1) * 2
            });

            if ring == 0 {
                // 最内リングは中心を含む扇形
                points.push([CANVAS_CENTER, CANVAS_CENTER]);
                for s in 0..=arc_steps {
                    let t = s as f64 / arc_steps as f64;
                    let a = a0 + (a1 - a0) * t;
                    points.push([CANVAS_CENTER + r1 * a.cos(), CANVAS_CENTER + r1 * a.sin()]);
                }
            } else {
                // 外側円弧 (a0 -> a1)
                for s in 0..=arc_steps {
                    let t = s as f64 / arc_steps as f64;
                    let a = a0 + (a1 - a0) * t;
                    points.push([CANVAS_CENTER + r1 * a.cos(), CANVAS_CENTER + r1 * a.sin()]);
                }
                // 内側円弧 (a1 -> a0)
                for s in (0..=arc_steps).rev() {
                    let t = s as f64 / arc_steps as f64;
                    let a = a0 + (a1 - a0) * t;
                    points.push([CANVAS_CENTER + r0 * a.cos(), CANVAS_CENTER + r0 * a.sin()]);
                }
            }

            cells.push(Cell {
                id: format!("p-{ring}-{sector}"),
                points,
            });
        }
    }
    cells
}

/// 6. アイソメトリックグリッド（縦線＋±30°斜線の正三角形格子、中心対称）
fn generate_iso(n: u32) -> Vec<Cell> {
    let side = DRAW_SIZE / n as f64;
    let half_s = side * 0.5;
    let col_w = side * 3.0_f64.sqrt() * 0.5;

    let draw_bbox = BoundingBox {
        min_x: DRAW_MIN,
        min_y: DRAW_MIN,
        max_x: DRAW_MAX,
        max_y: DRAW_MAX,
    };

    let max_cols = ((DRAW_SIZE * 0.5) / col_w).ceil() as i32 + 1;
    let max_rows = ((DRAW_SIZE * 0.5) / side).ceil() as i32 + 2;

    let mut cells = Vec::new();
    for c in -max_cols..max_cols {
        let x0 = CANVAS_CENTER + c as f64 * col_w;
        let x1 = x0 + col_w;
        let y_shift = if c.rem_euclid(2) != 0 { half_s } else { 0.0 };

        for r in -max_rows..=max_rows {
            let y0 = CANVAS_CENTER + r as f64 * side + y_shift;

            // 右向き三角形
            let right_tri = vec![[x0, y0], [x1, y0 + half_s], [x0, y0 + side]];
            if let Some(bbox) = BoundingBox::from_points(&right_tri)
                && bbox.intersects(&draw_bbox)
            {
                let clipped = clip_polygon_to_rect(&right_tri, 0.0, 0.0, CANVAS_SIZE, CANVAS_SIZE);
                if clipped.len() >= 3 {
                    cells.push(Cell {
                        id: format!("i-{r}-{c}-r"),
                        points: clipped,
                    });
                }
            }

            // 左向き三角形
            let left_tri = vec![[x1, y0 - half_s], [x1, y0 + half_s], [x0, y0]];
            if let Some(bbox) = BoundingBox::from_points(&left_tri)
                && bbox.intersects(&draw_bbox)
            {
                let clipped = clip_polygon_to_rect(&left_tri, 0.0, 0.0, CANVAS_SIZE, CANVAS_SIZE);
                if clipped.len() >= 3 {
                    cells.push(Cell {
                        id: format!("i-{r}-{c}-l"),
                        points: clipped,
                    });
                }
            }
        }
    }
    cells
}

/// 7. ダイヤモンドグリッド（45°回転スクエア格子、中心 (0,0) 対称）
fn generate_diamond(n: u32) -> Vec<Cell> {
    let step = DRAW_SIZE / n as f64;
    let half = step * 0.5;

    let draw_bbox = BoundingBox {
        min_x: DRAW_MIN,
        min_y: DRAW_MIN,
        max_x: DRAW_MAX,
        max_y: DRAW_MAX,
    };

    let range = ((DRAW_SIZE * 0.5) / half).ceil() as i32 + 2;
    let mut cells = Vec::new();
    for r in -range..=range {
        for c in -range..=range {
            if (r + c).rem_euclid(2) != 0 {
                continue;
            }
            let cx = CANVAS_CENTER + c as f64 * half;
            let cy = CANVAS_CENTER + r as f64 * half;

            let raw = vec![
                [cx, cy - half],
                [cx + half, cy],
                [cx, cy + half],
                [cx - half, cy],
            ];
            if let Some(bbox) = BoundingBox::from_points(&raw)
                && bbox.intersects(&draw_bbox)
            {
                let clipped = clip_polygon_to_rect(&raw, 0.0, 0.0, CANVAS_SIZE, CANVAS_SIZE);
                if clipped.len() >= 3 {
                    cells.push(Cell {
                        id: format!("m-{r}-{c}"),
                        points: clipped,
                    });
                }
            }
        }
    }
    cells
}

/// 8. 円 in 四角グリッド（各正方形を内接円＋4隅のスパンドレルに5分割、バウハウス系）
fn generate_circle_in_square(n: u32) -> Vec<Cell> {
    let step = DRAW_SIZE / n as f64;
    let rad = step * 0.5;
    let arc_steps: usize = if n > 48 {
        2
    } else if n > 24 {
        4
    } else {
        6
    }; // 90度あたり分割数（低〜中密度は全周24頂点）

    let mut cells = Vec::with_capacity((n * n * 5) as usize);

    for r in 0..n {
        let y0 = DRAW_MIN + r as f64 * step;
        let y1 = y0 + step;
        let cy = y0 + rad;

        for c in 0..n {
            let x0 = DRAW_MIN + c as f64 * step;
            let x1 = x0 + step;
            let cx = x0 + rad;

            // 1) 内接円（時計回り: 0 -> 2PI）
            let circle_pts: Vec<Point> = (0..(arc_steps * 4))
                .map(|k| {
                    let a = (k as f64) * (2.0 * PI) / ((arc_steps * 4) as f64);
                    [cx + rad * a.cos(), cy + rad * a.sin()]
                })
                .collect();
            cells.push(Cell {
                id: format!("c-{r}-{c}-in"),
                points: circle_pts,
            });

            // 2) 4隅のスパンドレル（各角 + 90度円弧）
            // SVG座標系（y下向き）での角度: 0=右, PI/2=下, PI=左, 3PI/2=上
            let corners = [
                ("tl", [x0, y0], PI, 1.5 * PI),       // 左上: 左中点 -> 上中点
                ("tr", [x1, y0], 1.5 * PI, 2.0 * PI), // 右上: 上中点 -> 右中点
                ("br", [x1, y1], 0.0, 0.5 * PI),      // 右下: 右中点 -> 下中点
                ("bl", [x0, y1], 0.5 * PI, PI),       // 左下: 下中点 -> 左中点
            ];

            for (tag, corner_pt, a_start, a_end) in corners {
                let mut pts = Vec::with_capacity(arc_steps + 2);
                pts.push(corner_pt);
                for s in 0..=arc_steps {
                    let t = s as f64 / arc_steps as f64;
                    let a = a_start + (a_end - a_start) * t;
                    pts.push([cx + rad * a.cos(), cy + rad * a.sin()]);
                }
                cells.push(Cell {
                    id: format!("c-{r}-{c}-{tag}"),
                    points: pts,
                });
            }
        }
    }
    cells
}
