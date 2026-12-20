//! SVG / PNG 共通の書き出し設定（同色結合・余白トリム・パディング・セル間の隙間・フィレット・面取り）。

use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;
use serde::{Deserialize, Serialize};

use crate::CANVAS_SIZE;
use crate::document::Document;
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

/// 同色セル結合後に `gap` による内側オフセットを適用した輪郭群を返す。
pub fn merged_shapes_with_gap(
    group_cells: &[&Cell],
    gap: f64,
    cell_size: f64,
) -> Vec<Vec<Vec<Point>>> {
    let polys: Vec<Vec<Point>> = group_cells.iter().map(|c| c.points.clone()).collect();
    let mut shapes = union_polygons(polys);
    let gap = gap.clamp(0.0, MAX_GAP);
    if gap <= 0.0 || shapes.is_empty() {
        return shapes;
    }
    let inset = gap * cell_size * 0.5;
    for shape in &mut shapes {
        for contour in shape.iter_mut() {
            let before_sign = polygon_signed_area(contour).signum();
            let next = inset_contour(contour, inset);
            // オフセットで輪郭が裏返って潰れた場合は元の輪郭を少し縮小して残す
            if polygon_signed_area(&next).signum() == before_sign && next.len() >= 3 {
                *contour = next;
            }
        }
    }
    shapes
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
            merged_shapes_with_gap(&group_cells, options.gap, cell_size)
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
                    let u = [cur[0] - prev[0], cur[1] - prev[1]];
                    let v = [next[0] - cur[0], next[1] - cur[1]];
                    let cross = u[0] * v[1] - u[1] * v[0];
                    let is_outer = cross > 0.0;

                    // 既存の角とほぼ同一点なら重複追加しない
                    if out
                        .iter()
                        .any(|c| (c.point[0] - cur[0]).hypot(c.point[1] - cur[1]) < 1.0)
                    {
                        continue;
                    }
                    let ov = find_corner_override(&doc.corner_overrides, cur, cell_size);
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
