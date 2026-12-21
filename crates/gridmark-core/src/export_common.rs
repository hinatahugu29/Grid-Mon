//! SVG / PNG 共通の書き出し設定（同色結合・余白トリム・パディング・セル間の隙間・フィレット・面取り）。

use std::collections::HashMap;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;
use serde::{Deserialize, Serialize};

use crate::CANVAS_SIZE;
use crate::document::{Document, Fills};
use crate::geometry::{BoundingBox, Point, polygon_centroid, polygon_signed_area};
use crate::grids::Cell;

/// セル間の隙間の上限（セルを重心へ向けて縮める割合）。
pub const MAX_GAP: f64 = 0.4;
/// パディングの上限（内容の一辺に対する割合）。
pub const MAX_PADDING: f64 = 0.5;
/// 角丸・フィレットの上限（代表的なセルの一辺に対する倍率、最大 4 セル分）。
pub const MAX_CORNER: f64 = 4.0;

fn default_true() -> bool {
    true
}

fn default_padding() -> f64 {
    0.1
}

fn default_smooth_strength() -> f64 {
    0.5
}

/// ドット絵・グリッド塗りの外殻スムージング方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmoothMode {
    /// スムージングなし（従来のグリッド輪郭のまま）。
    #[default]
    Off,
    /// 斜めつなぎ（階段状の凹凸を斜め線で滑らかに繋ぐ。長い直線・直角はシャープに維持）。
    Diagonal,
    /// 曲線スムージング（Chaikin コーナーカッティングによる滑らかな曲線化）。
    Curve,
}

impl SmoothMode {
    pub const ALL: [SmoothMode; 3] = [SmoothMode::Off, SmoothMode::Diagonal, SmoothMode::Curve];
}

/// 外殻スムージングの適用範囲（多色ドット絵での色境目の扱い）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmoothScope {
    /// 外殻のみ（背景と接する外周だけを滑らかにし、色同士の境界頂点は固定して隙間を防ぐ）。
    #[default]
    Outer,
    /// 全体（色同士の境界も同期して滑らかにする。3色以上の T 字交差点は固定）。
    All,
}

impl SmoothScope {
    pub const ALL: [SmoothScope; 2] = [SmoothScope::Outer, SmoothScope::All];
}

/// 角の加工形状（フィレット＝真円弧 / チャンファー＝斜め面取り）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CornerStyle {
    #[default]
    Round,
    Chamfer,
}

impl CornerStyle {
    pub const ALL: [CornerStyle; 2] = [CornerStyle::Round, CornerStyle::Chamfer];
}

/// 角丸・フィレットを適用する対象の角。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CornerTarget {
    /// 外角・内角の両方。
    #[default]
    Both,
    /// 外角（凸・出っ張り）のみ。
    Outer,
    /// 内角（凹・くぼみ・穴の角）のみ。
    Inner,
}

impl CornerTarget {
    pub const ALL: [CornerTarget; 3] = [
        CornerTarget::Both,
        CornerTarget::Outer,
        CornerTarget::Inner,
    ];
}

/// 特定の頂点（角）に対する個別フィレット指定（キャンバス論理座標）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CornerOverride {
    pub x: f64,
    pub y: f64,
    /// 代表的なセルの一辺に対するフィレット半径倍率（0.0 は直角固定、最大 `MAX_CORNER`）。
    pub radius: f64,
    /// 個別の形状指定（省略時は文書全体の `corner_style` に従う）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<CornerStyle>,
}

/// 書き出しオプション（文書 JSON にも保存される）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ExportOptions {
    /// true の場合、同色の隣接セルをブーリアンユニオンで 1 形状へ結合する（SVG / PNG 共通）。
    #[serde(default = "default_true")]
    pub merge_same_color: bool,
    /// true の場合、塗られた範囲に合わせて正方形に切り抜く。
    #[serde(default)]
    pub trim: bool,
    /// トリム時に四辺へ足す余白（内容の一辺に対する割合、0.0〜0.5）。
    #[serde(default = "default_padding")]
    pub padding: f64,
    /// セル間の隙間（各セルを重心へ縮める割合、0.0〜0.4）。
    #[serde(default)]
    pub gap: f64,
    /// 角丸・フィレットの半径（代表的なセルの一辺に対する倍率、0.0〜4.0）。
    #[serde(default)]
    pub corner: f64,
    /// 角の加工形状（丸 / 面取り）。
    #[serde(default)]
    pub corner_style: CornerStyle,
    /// 角加工の対象（両方 / 外角のみ / 内角のみ）。
    #[serde(default)]
    pub corner_target: CornerTarget,
    /// SVG 書き出し時に表示中レイヤーごとに `<g>` でグループ分けするか。
    #[serde(default)]
    pub layer_groups: bool,
    /// 外殻スムージング方式（オフ / 斜めつなぎ / 曲線）。
    #[serde(default)]
    pub smooth_mode: SmoothMode,
    /// 外殻スムージングの適用範囲（外殻のみ / 全体）。
    #[serde(default)]
    pub smooth_scope: SmoothScope,
    /// 外殻スムージングの強さ（0.0〜1.0、既定 0.5）。
    #[serde(default = "default_smooth_strength")]
    pub smooth_strength: f64,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            merge_same_color: true,
            trim: false,
            padding: default_padding(),
            gap: 0.0,
            corner: 0.0,
            corner_style: CornerStyle::Round,
            corner_target: CornerTarget::Both,
            layer_groups: false,
            smooth_mode: SmoothMode::Off,
            smooth_scope: SmoothScope::Outer,
            smooth_strength: default_smooth_strength(),
        }
    }
}

impl ExportOptions {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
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

/// 結合後の輪郭（外輪郭 CW・穴 CCW 共通）を図形の内側方向へ `inset` だけ平行オフセットする。
///
/// 同色セル結合 ON かつ `gap > 0` のときに、セルをバラバラにせず結合塊（色ブロック）の輪郭間に
/// 均一な隙間を作るために使用する。
pub fn inset_contour(contour: &[Point], inset: f64) -> Vec<Point> {
    let n = contour.len();
    if inset <= 1e-6 || n < 3 {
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
        // 画面座標系（X右・Y下）では外輪郭が CW、穴が CCW。
        // どちらも (-dy, dx) が「図形を痩せさせる（外周は内側、穴は外側へ広げる）」方向になる。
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

/// 頂点座標を量子化したキー（共有頂点・色境界の判定に使用）。
pub type VertexKey = (i64, i64);

/// 各頂点に接している色の数（1 = 外殻のみ、2 = 2色の境界、3以上 = T字/X字交差点）。
pub type VertexColorCounts = HashMap<VertexKey, usize>;

fn vertex_key(p: Point) -> VertexKey {
    ((p[0] * 100.0).round() as i64, (p[1] * 100.0).round() as i64)
}

/// 点 `q` から線分 `a`–`b` までの距離が `eps` 以下か判定する。
fn point_on_segment(q: Point, a: Point, b: Point, eps: f64) -> bool {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    if len_sq < 1e-12 {
        return (q[0] - a[0]).hypot(q[1] - a[1]) <= eps;
    }
    let t = ((q[0] - a[0]) * abx + (q[1] - a[1]) * aby) / len_sq;
    if !(-1e-6..=1.0 + 1e-6).contains(&t) {
        return false;
    }
    let tc = t.clamp(0.0, 1.0);
    let px = a[0] + abx * tc;
    let py = a[1] + aby * tc;
    (q[0] - px).hypot(q[1] - py) <= eps
}

fn toggle_ray(rays: &mut Vec<[f64; 2]>, dir: [f64; 2]) {
    if let Some(pos) = rays
        .iter()
        .position(|r| r[0] * dir[0] + r[1] * dir[1] > 0.999)
    {
        rays.swap_remove(pos);
    } else {
        rays.push(dir);
    }
}

fn unit_dir(from: Point, to: Point) -> Option<[f64; 2]> {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let len = dx.hypot(dy);
    (len > 1e-9).then(|| [dx / len, dy / len])
}

#[derive(Default)]
struct VertexTopology<'a> {
    color_rays: HashMap<&'a str, Vec<[f64; 2]>>,
    all_rays: Vec<[f64; 2]>,
}

impl<'a> VertexTopology<'a> {
    fn add_cell_rays(&mut self, color: &'a str, r1: Option<[f64; 2]>, r2: Option<[f64; 2]>) {
        let entry = self.color_rays.entry(color).or_default();
        if let Some(d) = r1 {
            toggle_ray(entry, d);
            toggle_ray(&mut self.all_rays, d);
        }
        if let Some(d) = r2 {
            toggle_ray(entry, d);
            toggle_ray(&mut self.all_rays, d);
        }
    }
}

/// 塗り済みセル群から、各頂点に接している色の実効数を集計する。
///
/// T 字接合（辺の途中に乗る頂点）のレイ相殺（mod 2 境界）も行い、
/// `num_colors == 2` の場合でも「未塗り背景／外枠に接する 3 領域 T 字点」や
/// 「同色が対角に分かれた 4 領域 X 字サドル点（市松模様）」は `3`（分岐点）として返す。
pub fn build_vertex_color_counts(fills: &Fills, cells: &[Cell]) -> VertexColorCounts {
    let mut topo_map: HashMap<VertexKey, VertexTopology<'_>> = HashMap::new();
    let mut unique_pts: HashMap<VertexKey, Point> = HashMap::new();
    let mut painted: Vec<(&Cell, &str)> = Vec::new();

    for cell in cells {
        let Some(hex) = fills.get(&cell.id) else {
            continue;
        };
        let pts = &cell.points;
        let m = pts.len();
        if m < 3 {
            continue;
        }
        let color = hex.as_str();
        painted.push((cell, color));
        for i in 0..m {
            let cur = pts[i];
            let prev = pts[(i + m - 1) % m];
            let next = pts[(i + 1) % m];
            let vk = vertex_key(cur);
            topo_map.entry(vk).or_default().add_cell_rays(
                color,
                unit_dir(cur, prev),
                unit_dir(cur, next),
            );
            unique_pts.entry(vk).or_insert(cur);
        }
    }

    // パス 2: brick や任意ガイド等の T 字接合（辺の途中に乗る頂点）をレイ相殺して反映する。
    if !painted.is_empty() && !unique_pts.is_empty() {
        let bucket = typical_cell_size(cells).max(1.0);
        let eps = 0.05_f64;
        let mut grid: HashMap<(i64, i64), Vec<(VertexKey, Point)>> = HashMap::new();
        for (vk, p) in unique_pts {
            let bx = (p[0] / bucket).floor() as i64;
            let by = (p[1] / bucket).floor() as i64;
            grid.entry((bx, by)).or_default().push((vk, p));
        }

        for (cell, color) in painted {
            let pts = &cell.points;
            let m = pts.len();
            let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
            let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
            for &p in pts {
                min_x = min_x.min(p[0]);
                min_y = min_y.min(p[1]);
                max_x = max_x.max(p[0]);
                max_y = max_y.max(p[1]);
            }
            let x0 = ((min_x - eps) / bucket).floor() as i64;
            let x1 = ((max_x + eps) / bucket).floor() as i64;
            let y0 = ((min_y - eps) / bucket).floor() as i64;
            let y1 = ((max_y + eps) / bucket).floor() as i64;

            for by in y0..=y1 {
                for bx in x0..=x1 {
                    let Some(cands) = grid.get(&(bx, by)) else {
                        continue;
                    };
                    for &(vk, q) in cands {
                        if q[0] < min_x - eps
                            || q[0] > max_x + eps
                            || q[1] < min_y - eps
                            || q[1] > max_y + eps
                        {
                            continue;
                        }
                        if pts.iter().any(|&p| vertex_key(p) == vk) {
                            continue;
                        }
                        for i in 0..m {
                            let a = pts[i];
                            let b = pts[(i + 1) % m];
                            let da = (q[0] - a[0]).hypot(q[1] - a[1]);
                            let db = (q[0] - b[0]).hypot(q[1] - b[1]);
                            if da > eps && db > eps && point_on_segment(q, a, b, eps) {
                                topo_map.entry(vk).or_default().add_cell_rays(
                                    color,
                                    unit_dir(q, a),
                                    unit_dir(q, b),
                                );
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    topo_map
        .into_iter()
        .map(|(k, topo)| {
            let num_colors = topo.color_rays.len();
            let effective = if num_colors <= 1 {
                1
            } else if num_colors >= 3 {
                num_colors
            } else {
                let touches_bg = !topo.all_rays.is_empty();
                let is_saddle = topo.color_rays.values().any(|rays| rays.len() > 2);
                if touches_bg || is_saddle { 3 } else { 2 }
            };
            (k, effective)
        })
        .collect()
}

fn is_count_pinned(n: usize, scope: SmoothScope) -> bool {
    match scope {
        SmoothScope::Outer => n >= 2,
        SmoothScope::All => n >= 3,
    }
}

fn is_vertex_pinned(p: Point, counts: &VertexColorCounts, scope: SmoothScope) -> bool {
    let n = counts.get(&vertex_key(p)).copied().unwrap_or(1);
    is_count_pinned(n, scope)
}

/// 各辺の途中（端点以外）に乗っているピン留め対象頂点を挿入して辺を分割する。
/// これにより、T 字接合先の長い辺が隣色と共有する角で分割され、スムージング時の曲率・隙間が完全一致する。
fn split_contour_at_pins(
    contour: &[Point],
    pin_grid: &HashMap<(i64, i64), Vec<Point>>,
    bucket: f64,
) -> Vec<Point> {
    let n = contour.len();
    if n < 3 || pin_grid.is_empty() {
        return contour.to_vec();
    }
    let eps = 0.08_f64;
    let mut out: Vec<Point> = Vec::with_capacity(n);
    for i in 0..n {
        let a = contour[i];
        let b = contour[(i + 1) % n];
        out.push(a);

        let min_x = a[0].min(b[0]) - eps;
        let max_x = a[0].max(b[0]) + eps;
        let min_y = a[1].min(b[1]) - eps;
        let max_y = a[1].max(b[1]) + eps;
        let x0 = (min_x / bucket).floor() as i64;
        let x1 = (max_x / bucket).floor() as i64;
        let y0 = (min_y / bucket).floor() as i64;
        let y1 = (max_y / bucket).floor() as i64;

        let mut mids: Vec<(f64, Point)> = Vec::new();
        for by in y0..=y1 {
            for bx in x0..=x1 {
                let Some(cands) = pin_grid.get(&(bx, by)) else {
                    continue;
                };
                for &q in cands {
                    if q[0] < min_x || q[0] > max_x || q[1] < min_y || q[1] > max_y {
                        continue;
                    }
                    let da = (q[0] - a[0]).hypot(q[1] - a[1]);
                    let db = (q[0] - b[0]).hypot(q[1] - b[1]);
                    if da > eps && db > eps && point_on_segment(q, a, b, eps) {
                        mids.push((da, q));
                    }
                }
            }
        }
        if !mids.is_empty() {
            mids.sort_by(|u, v| u.0.total_cmp(&v.0));
            for (_, q) in mids {
                if out
                    .last()
                    .is_none_or(|&prev| (q[0] - prev[0]).hypot(q[1] - prev[1]) > eps)
                {
                    out.push(q);
                }
            }
        }
    }
    out
}

/// 同一直線上にある冗長な中間頂点を除去する（`pinned` に該当する頂点は保護する）。
fn simplify_collinear_with_pins(
    contour: &[Point],
    counts: Option<(&VertexColorCounts, SmoothScope)>,
) -> Vec<Point> {
    let mut pts: Vec<Point> = Vec::with_capacity(contour.len());
    for &p in contour {
        if pts
            .last()
            .is_none_or(|&prev| (p[0] - prev[0]).hypot(p[1] - prev[1]) > 1e-6)
        {
            pts.push(p);
        }
    }
    while pts.len() >= 2 {
        let a = pts[0];
        let b = *pts.last().unwrap();
        if (a[0] - b[0]).hypot(a[1] - b[1]) <= 1e-6 {
            pts.pop();
        } else {
            break;
        }
    }
    if pts.len() < 3 {
        return pts;
    }

    let mut out = Vec::with_capacity(pts.len());
    let n = pts.len();
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let cur = pts[i];
        let next = pts[(i + 1) % n];
        if let Some((c, scope)) = counts
            && is_vertex_pinned(cur, c, scope)
        {
            out.push(cur);
            continue;
        }
        let u = [cur[0] - prev[0], cur[1] - prev[1]];
        let v = [next[0] - cur[0], next[1] - cur[1]];
        let lu = u[0].hypot(u[1]);
        let lv = v[0].hypot(v[1]);
        if lu < 1e-6 || lv < 1e-6 {
            continue;
        }
        let cross = (u[0] * v[1] - u[1] * v[0]) / (lu * lv);
        let dot = (u[0] * v[0] + u[1] * v[1]) / (lu * lv);
        // ほぼ一直線（角度差 < 約 0.3°）の中間頂点は省略
        if cross.abs() < 5e-3 && dot > 0.0 {
            continue;
        }
        out.push(cur);
    }
    if out.len() >= 3 { out } else { pts }
}

/// 閉じた輪郭に外殻スムージング（斜めつなぎ / 曲線スムージング）を適用する。
pub fn smooth_contour(
    contour: &[Point],
    mode: SmoothMode,
    scope: SmoothScope,
    strength: f64,
    cell_size: f64,
    counts: &VertexColorCounts,
) -> Vec<Point> {
    let strength = strength.clamp(0.0, 1.0);
    if mode == SmoothMode::Off || strength <= 1e-4 || contour.len() < 3 {
        return contour.to_vec();
    }

    match mode {
        SmoothMode::Off => contour.to_vec(),
        SmoothMode::Diagonal => {
            // 階段状の短い凹凸（1〜2マス程度）を検出し、斜め線で繋ぐ（長い直線・直角は残す）
            let n = contour.len();
            let mut edge_len = vec![0.0f64; n];
            for i in 0..n {
                let a = contour[i];
                let b = contour[(i + 1) % n];
                edge_len[i] = (b[0] - a[0]).hypot(b[1] - a[1]);
            }
            let max_step = cell_size * (1.15 + strength * 1.35);
            let mut desired_d = vec![0.0f64; n];
            let mut dir_prevs = vec![[0.0, 0.0]; n];
            let mut dir_nexts = vec![[0.0, 0.0]; n];

            for i in 0..n {
                let prev = contour[(i + n - 1) % n];
                let cur = contour[i];
                let next = contour[(i + 1) % n];
                if is_vertex_pinned(cur, counts, scope) {
                    continue;
                }
                let lp = edge_len[(i + n - 1) % n];
                let ln = edge_len[i];
                if lp < 1e-6 || ln < 1e-6 {
                    continue;
                }
                // 両辺とも短い階段・ドット角であるときだけ斜めカット対象にする
                if lp > max_step || ln > max_step {
                    continue;
                }
                let dp = [(prev[0] - cur[0]) / lp, (prev[1] - cur[1]) / lp];
                let dn = [(next[0] - cur[0]) / ln, (next[1] - cur[1]) / ln];
                let dot = (dp[0] * dn[0] + dp[1] * dn[1]).clamp(-1.0, 1.0);
                let theta = dot.acos();
                // 直角付近（50°〜135°）の階段角のみ対象
                if !(0.85..=2.36).contains(&theta) {
                    continue;
                }
                dir_prevs[i] = dp;
                dir_nexts[i] = dn;
                desired_d[i] = lp.min(ln) * 0.5 * strength.clamp(0.15, 1.0);
            }

            // 隣接頂点のカット距離の合計が辺長を超えないようクランプ
            let mut actual_d = desired_d.clone();
            for i in 0..n {
                let j = (i + 1) % n;
                let sum = desired_d[i] + desired_d[j];
                if sum > edge_len[i] && sum > 1e-9 {
                    let s = edge_len[i] / sum;
                    actual_d[i] = actual_d[i].min(desired_d[i] * s);
                    actual_d[j] = actual_d[j].min(desired_d[j] * s);
                }
            }

            let mut out = Vec::with_capacity(n * 2);
            for i in 0..n {
                let cur = contour[i];
                let d = actual_d[i];
                if d <= 1e-6 {
                    out.push(cur);
                } else {
                    let dp = dir_prevs[i];
                    let dn = dir_nexts[i];
                    out.push([cur[0] + dp[0] * d, cur[1] + dp[1] * d]);
                    out.push([cur[0] + dn[0] * d, cur[1] + dn[1] * d]);
                }
            }
            simplify_collinear_with_pins(&out, Some((counts, scope)))
        }
        SmoothMode::Curve => {
            // セルサイズ基準の上限付き Chaikin コーナーカッティング
            // （ピン留め頂点は不動で色境界の隙間ゼロを維持しつつ、長い直線辺の先端が
            // 過剰に手前から細くすぼまらないよう 1 回あたりの切り込み距離を上限クランプする）
            let iters: usize = if strength <= 0.34 {
                1
            } else if strength <= 0.67 {
                2
            } else {
                3
            };
            let t = 0.14 + 0.11 * strength;
            // 1 セル〜斜め 1 セル（√2）の短い辺は本来の Chaikin 比率そのままに保ち、
            // それより長い辺は端から一定距離だけで曲がるよう反復ごとに半減する上限を設ける
            let base_cut = (cell_size * t * 1.5).max(1e-6);
            let mut cur_pts = contour.to_vec();
            let mut pinned: Vec<bool> = cur_pts
                .iter()
                .map(|&p| is_vertex_pinned(p, counts, scope))
                .collect();

            for iter in 0..iters {
                let n = cur_pts.len();
                if n < 3 {
                    break;
                }
                let max_cut = base_cut * 0.5_f64.powi(iter as i32);
                let mut next_pts = Vec::with_capacity(n * 2);
                let mut next_pinned = Vec::with_capacity(n * 2);
                for i in 0..n {
                    let a = cur_pts[i];
                    let b = cur_pts[(i + 1) % n];
                    let pa = pinned[i];
                    let pb = pinned[(i + 1) % n];
                    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
                    // 辺長のみに依存する対称な係数なので、2色共有辺の逆向き辿りでも完全一致する
                    let t_eff = if len > 1e-9 {
                        t.min(max_cut / len)
                    } else {
                        t
                    };
                    if pa {
                        next_pts.push(a);
                        next_pinned.push(true);
                    } else {
                        next_pts.push([a[0] + (b[0] - a[0]) * t_eff, a[1] + (b[1] - a[1]) * t_eff]);
                        next_pinned.push(false);
                    }
                    if !pb {
                        next_pts.push([b[0] + (a[0] - b[0]) * t_eff, b[1] + (a[1] - b[1]) * t_eff]);
                        next_pinned.push(false);
                    }
                }
                if next_pts.len() < 3 {
                    break;
                }
                cur_pts = next_pts;
                pinned = next_pinned;
            }
            simplify_collinear_with_pins(&cur_pts, Some((counts, scope)))
        }
    }
}

/// 同色セル結合・外殻スムージング・`gap` 内側オフセットを一括適用した輪郭群を返す。
pub fn merged_shapes_for_export(
    group_cells: &[&Cell],
    options: &ExportOptions,
    cell_size: f64,
    counts: &VertexColorCounts,
) -> Vec<Vec<Vec<Point>>> {
    let polys: Vec<Vec<Point>> = group_cells.iter().map(|c| c.points.clone()).collect();
    let mut contours: Vec<Vec<Point>> = Vec::with_capacity(polys.len());
    for mut pts in polys {
        if pts.len() < 3 {
            continue;
        }
        if polygon_signed_area(&pts) < 0.0 {
            pts.reverse();
        }
        contours.push(pts);
    }
    if contours.is_empty() {
        return Vec::new();
    }
    let mut shapes = contours.simplify_shape(FillRule::NonZero);
    let pin_ctx = (options.smooth_mode != SmoothMode::Off)
        .then_some((counts, options.smooth_scope));
    for shape in &mut shapes {
        for contour in shape.iter_mut() {
            *contour = simplify_collinear_with_pins(contour, pin_ctx);
        }
        shape.retain(|c| c.len() >= 3);
    }
    shapes.retain(|s| !s.is_empty());

    // 1. 外殻スムージング（斜めつなぎ / 曲線）
    if options.smooth_mode != SmoothMode::Off && options.smooth_strength > 1e-4 {
        let bucket = cell_size.max(1.0);
        let mut pin_grid: HashMap<(i64, i64), Vec<Point>> = HashMap::new();
        for (&(kx, ky), &n) in counts {
            if is_count_pinned(n, options.smooth_scope) {
                let p = [kx as f64 / 100.0, ky as f64 / 100.0];
                let bx = (p[0] / bucket).floor() as i64;
                let by = (p[1] / bucket).floor() as i64;
                pin_grid.entry((bx, by)).or_default().push(p);
            }
        }
        for shape in &mut shapes {
            for contour in shape.iter_mut() {
                if !pin_grid.is_empty() {
                    *contour = split_contour_at_pins(contour, &pin_grid, bucket);
                }
                let next = smooth_contour(
                    contour,
                    options.smooth_mode,
                    options.smooth_scope,
                    options.smooth_strength,
                    cell_size,
                    counts,
                );
                if next.len() >= 3 {
                    *contour = next;
                }
            }
        }
    }

    // 2. 結合後の隙間オフセット
    let gap = options.gap.clamp(0.0, MAX_GAP);
    if gap > 0.0 {
        let inset = gap * cell_size * 0.5;
        for shape in &mut shapes {
            for contour in shape.iter_mut() {
                let before_sign = polygon_signed_area(contour).signum();
                let next = inset_contour(contour, inset);
                if polygon_signed_area(&next).signum() == before_sign && next.len() >= 3 {
                    *contour = next;
                }
            }
        }
    }
    shapes
}

/// 同色セル結合後に `gap` による内側オフセットを適用した輪郭群を返す（後方互換）。
pub fn merged_shapes_with_gap(
    group_cells: &[&Cell],
    gap: f64,
    cell_size: f64,
) -> Vec<Vec<Vec<Point>>> {
    let opts = ExportOptions {
        gap,
        ..ExportOptions::default()
    };
    merged_shapes_for_export(group_cells, &opts, cell_size, &VertexColorCounts::new())
}

/// 同一直線上にある冗長な中間頂点を除去する（大半径フィレットが長い辺をまたげるようにするため）。
pub fn simplify_collinear(contour: &[Point]) -> Vec<Point> {
    let mut pts: Vec<Point> = Vec::with_capacity(contour.len());
    for &p in contour {
        if pts
            .last()
            .is_none_or(|&prev| (p[0] - prev[0]).hypot(p[1] - prev[1]) > 1e-6)
        {
            pts.push(p);
        }
    }
    while pts.len() >= 2 {
        let a = pts[0];
        let b = *pts.last().unwrap();
        if (a[0] - b[0]).hypot(a[1] - b[1]) <= 1e-6 {
            pts.pop();
        } else {
            break;
        }
    }
    if pts.len() < 3 {
        return pts;
    }

    let mut out = Vec::with_capacity(pts.len());
    let n = pts.len();
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let cur = pts[i];
        let next = pts[(i + 1) % n];
        let u = [cur[0] - prev[0], cur[1] - prev[1]];
        let v = [next[0] - cur[0], next[1] - cur[1]];
        let lu = u[0].hypot(u[1]);
        let lv = v[0].hypot(v[1]);
        if lu < 1e-6 || lv < 1e-6 {
            continue;
        }
        let cross = (u[0] * v[1] - u[1] * v[0]) / (lu * lv);
        let dot = (u[0] * v[0] + u[1] * v[1]) / (lu * lv);
        // ほぼ一直線（角度差 < 約 0.3°）の中間頂点は省略
        if cross.abs() < 5e-3 && dot > 0.0 {
            continue;
        }
        out.push(cur);
    }
    if out.len() >= 3 { out } else { pts }
}

/// 任意のポリゴン群を `i_overlay` でユニオン結合し、輪郭の集合（形状 -> 輪郭 -> 頂点列）を返す。
///
/// 同一直線上の冗長な頂点も除去して返す。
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
    let mut shapes = contours.simplify_shape(FillRule::NonZero);
    for shape in &mut shapes {
        for contour in shape.iter_mut() {
            *contour = simplify_collinear(contour);
        }
        shape.retain(|c| c.len() >= 3);
    }
    shapes.retain(|s| !s.is_empty());
    shapes
}

/// 書き出し用のパス命令。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCmd {
    MoveTo(Point),
    LineTo(Point),
    /// 2 次ベジェ曲線（制御点, 終点）。
    QuadTo(Point, Point),
    /// 3 次ベジェ曲線（制御点1, 制御点2, 終点）。真円フィレットに使用。
    CubicTo(Point, Point, Point),
    Close,
}

/// 代表的なセルの一辺の長さ（平均面積の平方根）。
pub fn typical_cell_size(cells: &[Cell]) -> f64 {
    crate::selection::typical_cell_size(cells)
}

/// 個別頂点オーバーライドのヒット判定距離。
pub fn corner_override_tolerance(cell_size: f64) -> f64 {
    (cell_size * 0.25).clamp(2.0, 24.0)
}

/// 指定座標に最も近い個別オーバーライドを返す。
pub fn find_corner_override(
    overrides: &[CornerOverride],
    pt: Point,
    cell_size: f64,
) -> Option<&CornerOverride> {
    let tol = corner_override_tolerance(cell_size);
    let tol_sq = tol * tol;
    overrides
        .iter()
        .filter_map(|ov| {
            let d2 = (ov.x - pt[0]).powi(2) + (ov.y - pt[1]).powi(2);
            (d2 <= tol_sq).then_some((ov, d2))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(ov, _)| ov)
}

/// 閉じた輪郭を、指定の半径・形状・対象・個別オーバーライドに従ってフィレット／面取りしたパス命令列へ変換する。
///
/// 隣接する2頂点の接線距離の合計が辺の長さを超える場合は比率で自動縮小するため、
/// 大きな半径を指定しても輪郭が自己交差して破綻しない。
pub fn contour_path_styled(
    contour: &[Point],
    default_radius: f64,
    default_style: CornerStyle,
    target: CornerTarget,
    cell_size: f64,
    overrides: &[CornerOverride],
) -> Vec<PathCmd> {
    let n = contour.len();
    if n < 3 {
        return Vec::new();
    }
    let has_any = default_radius > 0.0 || !overrides.is_empty();
    if !has_any {
        let mut cmds = Vec::with_capacity(n + 1);
        cmds.push(PathCmd::MoveTo(contour[0]));
        cmds.extend(contour[1..].iter().map(|&p| PathCmd::LineTo(p)));
        cmds.push(PathCmd::Close);
        return cmds;
    }

    // 各辺の長さ（edge_len[i] = dist(contour[i], contour[i+1])）
    let mut edge_len = vec![0.0f64; n];
    for i in 0..n {
        let a = contour[i];
        let b = contour[(i + 1) % n];
        edge_len[i] = (b[0] - a[0]).hypot(b[1] - a[1]);
    }

    // パス 1: 各頂点の希望接線距離 d、有効ななす角 theta、スタイルを決定
    let mut desired_d = vec![0.0f64; n];
    let mut half_tan = vec![1.0f64; n];
    let mut corner_theta = vec![std::f64::consts::PI; n];
    let mut styles = vec![default_style; n];
    let mut dir_prevs = vec![[0.0, 0.0]; n];
    let mut dir_nexts = vec![[0.0, 0.0]; n];

    for i in 0..n {
        let prev = contour[(i + n - 1) % n];
        let cur = contour[i];
        let next = contour[(i + 1) % n];
        let lp = edge_len[(i + n - 1) % n];
        let ln = edge_len[i];
        if lp < 1e-9 || ln < 1e-9 {
            continue;
        }
        // 画面座標系（X右・Y下）では外輪郭が正面積（CW）、穴が負面積（CCW）。
        // どちらも u = cur - prev, v = next - cur の外積 u×v > 0 が外角（凸）、u×v < 0 が内角（凹）。
        let u = [cur[0] - prev[0], cur[1] - prev[1]];
        let v = [next[0] - cur[0], next[1] - cur[1]];
        let cross = u[0] * v[1] - u[1] * v[0];

        let dp = [(prev[0] - cur[0]) / lp, (prev[1] - cur[1]) / lp];
        let dn = [(next[0] - cur[0]) / ln, (next[1] - cur[1]) / ln];
        dir_prevs[i] = dp;
        dir_nexts[i] = dn;

        let dot = (dp[0] * dn[0] + dp[1] * dn[1]).clamp(-1.0, 1.0);
        let theta = dot.acos();
        // ほぼ直線（178°以上）または折り返し（2°以下）は加工しない
        if theta > std::f64::consts::PI - 0.035 || theta < 0.035 {
            continue;
        }

        let (r, style) = if let Some(ov) = find_corner_override(overrides, cur, cell_size) {
            (
                ov.radius.clamp(0.0, MAX_CORNER) * cell_size,
                ov.style.unwrap_or(default_style),
            )
        } else {
            let is_outer = cross > 0.0;
            let matches_target = match target {
                CornerTarget::Both => true,
                CornerTarget::Outer => is_outer,
                CornerTarget::Inner => !is_outer,
            };
            if !matches_target || default_radius <= 0.0 {
                continue;
            }
            (default_radius, default_style)
        };

        if r <= 1e-6 {
            continue;
        }
        let t = (theta * 0.5).tan();
        if t < 1e-6 {
            continue;
        }
        desired_d[i] = r / t;
        half_tan[i] = t;
        corner_theta[i] = theta;
        styles[i] = style;
    }

    // パス 2: 隣接する2頂点が同じ辺上で重ならないよう各辺ごとに接線距離をクランプ
    let mut actual_d = desired_d.clone();
    for i in 0..n {
        let j = (i + 1) % n;
        let sum = desired_d[i] + desired_d[j];
        let max_len = edge_len[i];
        if sum > max_len && sum > 1e-9 {
            let scale = max_len / sum;
            actual_d[i] = actual_d[i].min(desired_d[i] * scale);
            actual_d[j] = actual_d[j].min(desired_d[j] * scale);
        }
    }

    // パス 3: パス命令列の組み立て
    let mut cmds = Vec::with_capacity(n * 2 + 2);
    for i in 0..n {
        let cur = contour[i];
        let d = actual_d[i];
        if d <= 1e-6 {
            if i == 0 {
                cmds.push(PathCmd::MoveTo(cur));
            } else {
                cmds.push(PathCmd::LineTo(cur));
            }
            continue;
        }
        let dp = dir_prevs[i];
        let dn = dir_nexts[i];
        let a = [cur[0] + dp[0] * d, cur[1] + dp[1] * d];
        let b = [cur[0] + dn[0] * d, cur[1] + dn[1] * d];

        if i == 0 {
            cmds.push(PathCmd::MoveTo(a));
        } else {
            cmds.push(PathCmd::LineTo(a));
        }

        match styles[i] {
            CornerStyle::Chamfer => {
                cmds.push(PathCmd::LineTo(b));
            }
            CornerStyle::Round => {
                // 真円アークの 3 次ベジェ近似: h = r_eff * (4/3) * tan(alpha / 4)
                let alpha = std::f64::consts::PI - corner_theta[i];
                let r_eff = d * half_tan[i];
                let h = (r_eff * (4.0 / 3.0) * (alpha * 0.25).tan()).min(d);
                let c1 = [a[0] - dp[0] * h, a[1] - dp[1] * h];
                let c2 = [b[0] - dn[0] * h, b[1] - dn[1] * h];
                cmds.push(PathCmd::CubicTo(c1, c2, b));
            }
        }
    }
    cmds.push(PathCmd::Close);
    cmds
}

/// 閉じた輪郭を、各頂点で半径 `radius` の角丸にしたパス命令列へ変換する（従来 API 互換）。
pub fn contour_path(contour: &[Point], radius: f64) -> Vec<PathCmd> {
    contour_path_styled(
        contour,
        radius,
        CornerStyle::Round,
        CornerTarget::Both,
        1.0,
        &[],
    )
}

/// フィレットツールでキャンバス上に表示・編集する角（頂点）の情報。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilletCorner {
    pub point: Point,
    pub is_outer: bool,
    /// 現在適用されている半径倍率（セル一辺に対する倍率）。
    pub effective_radius: f64,
    /// 個別オーバーライドが設定されているか。
    pub has_override: bool,
    pub style: CornerStyle,
}

/// 現在の文書の結合輪郭から、フィレット対象となる角の一覧を収集する。
pub fn collect_fillet_corners(
    doc: &Document,
    cells: &[Cell],
    options: &ExportOptions,
) -> Vec<FilletCorner> {
    let fills = doc.visible_fills();
    let cell_size = typical_cell_size(cells);
    let counts = build_vertex_color_counts(fills.as_ref(), cells);
    let mut grouped: std::collections::BTreeMap<&str, Vec<&Cell>> =
        std::collections::BTreeMap::new();
    for cell in cells {
        if let Some(hex) = fills.get(&cell.id) {
            grouped.entry(hex.as_str()).or_default().push(cell);
        }
    }

    let mut out: Vec<FilletCorner> = Vec::new();
    for (_hex, group_cells) in grouped {
        let shapes = if options.merge_same_color {
            merged_shapes_for_export(&group_cells, options, cell_size, &counts)
        } else {
            let polys: Vec<Vec<Point>> = group_cells
                .iter()
                .map(|c| cell_shape(&c.points, options.gap))
                .collect();
            vec![polys]
        };
        for shape in shapes {
            for contour in shape {
                let n = contour.len();
                if n < 3 {
                    continue;
                }
                for i in 0..n {
                    let prev = contour[(i + n - 1) % n];
                    let cur = contour[i];
                    let next = contour[(i + 1) % n];
                    let lp = (prev[0] - cur[0]).hypot(prev[1] - cur[1]);
                    let ln = (next[0] - cur[0]).hypot(next[1] - cur[1]);
                    if lp < 1e-9 || ln < 1e-9 {
                        continue;
                    }
                    let u = [cur[0] - prev[0], cur[1] - prev[1]];
                    let v = [next[0] - cur[0], next[1] - cur[1]];
                    let cross = u[0] * v[1] - u[1] * v[0];
                    let is_outer = cross > 0.0;

                    let ov = find_corner_override(&doc.corner_overrides, cur, cell_size);
                    if ov.is_none() {
                        let dp = [(prev[0] - cur[0]) / lp, (prev[1] - cur[1]) / lp];
                        let dn = [(next[0] - cur[0]) / ln, (next[1] - cur[1]) / ln];
                        let dot = (dp[0] * dn[0] + dp[1] * dn[1]).clamp(-1.0, 1.0);
                        let theta = dot.acos();
                        // 緩やかな曲線上の折れ点（約 165°以上）や折り返し（約 2°以下）はハンドル対象外にする
                        if !(0.035..=2.88).contains(&theta) {
                            continue;
                        }
                    }

                    // 既存の角とほぼ同一点なら重複追加しない
                    if out
                        .iter()
                        .any(|c| (c.point[0] - cur[0]).hypot(c.point[1] - cur[1]) < 1.0)
                    {
                        continue;
                    }
                    let (effective_radius, style, has_override) = if let Some(ov) = ov {
                        (ov.radius, ov.style.unwrap_or(options.corner_style), true)
                    } else {
                        let active = match options.corner_target {
                            CornerTarget::Both => true,
                            CornerTarget::Outer => is_outer,
                            CornerTarget::Inner => !is_outer,
                        };
                        (
                            if active { options.corner } else { 0.0 },
                            options.corner_style,
                            false,
                        )
                    };
                    out.push(FilletCorner {
                        point: cur,
                        is_outer,
                        effective_radius,
                        has_override,
                        style,
                    });
                }
            }
        }
    }
    out
}
