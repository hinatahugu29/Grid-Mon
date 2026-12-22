//! 幾何計算・ポリゴン処理・空間インデックス・描画メッシュ生成。

/// 2次元座標（内部は f64 で高精度に保持）。
pub type Point = [f64; 2];

const EPS: f64 = 1e-9;

/// 軸平行バウンディングボックス。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoundingBox {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl BoundingBox {
    pub fn from_points(points: &[Point]) -> Option<Self> {
        let first = *points.first()?;
        let mut bbox = Self {
            min_x: first[0],
            min_y: first[1],
            max_x: first[0],
            max_y: first[1],
        };
        for p in &points[1..] {
            if p[0] < bbox.min_x {
                bbox.min_x = p[0];
            }
            if p[0] > bbox.max_x {
                bbox.max_x = p[0];
            }
            if p[1] < bbox.min_y {
                bbox.min_y = p[1];
            }
            if p[1] > bbox.max_y {
                bbox.max_y = p[1];
            }
        }
        Some(bbox)
    }

    pub fn contains_point(&self, pt: Point) -> bool {
        pt[0] >= self.min_x - EPS
            && pt[0] <= self.max_x + EPS
            && pt[1] >= self.min_y - EPS
            && pt[1] <= self.max_y + EPS
    }

    pub fn intersects(&self, other: &Self) -> bool {
        self.min_x <= other.max_x + EPS
            && self.max_x >= other.min_x - EPS
            && self.min_y <= other.max_y + EPS
            && self.max_y >= other.min_y - EPS
    }
}

/// 点が線分 ab 上にあるかを判定する。
fn point_on_segment(p: Point, a: Point, b: Point) -> bool {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let apx = p[0] - a[0];
    let apy = p[1] - a[1];

    let cross = abx * apy - aby * apx;
    let len_sq = abx * abx + aby * aby;
    if len_sq <= EPS * EPS {
        return (apx * apx + apy * apy) <= EPS * EPS;
    }
    // 線分からの距離が EPS 以内か
    if (cross * cross) > (EPS * EPS) * len_sq {
        return false;
    }
    let dot = apx * abx + apy * aby;
    dot >= -EPS && dot <= len_sq + EPS
}

/// 点がポリゴンの内側または辺上にあるかを判定する（ray casting + 辺上判定）。
pub fn point_in_polygon(pt: Point, poly: &[Point]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }

    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let pi = poly[i];
        let pj = poly[j];

        if point_on_segment(pt, pj, pi) {
            return true;
        }

        let intersects = ((pi[1] > pt[1]) != (pj[1] > pt[1]))
            && (pt[0] < (pj[0] - pi[0]) * (pt[1] - pi[1]) / (pj[1] - pi[1]) + pi[0]);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// ポリゴンの符号付き面積を返す（SVG 座標系 y 下向きでは時計回りが正）。
pub fn polygon_signed_area(poly: &[Point]) -> f64 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    sum * 0.5
}

/// ポリゴンの面積（非負）を返す。
pub fn polygon_area(poly: &[Point]) -> f64 {
    polygon_signed_area(poly).abs()
}

/// ポリゴンの重心を返す（簡易的に頂点平均）。
pub fn polygon_centroid(poly: &[Point]) -> Point {
    if poly.is_empty() {
        return [0.0, 0.0];
    }
    let mut sx = 0.0;
    let mut sy = 0.0;
    for p in poly {
        sx += p[0];
        sy += p[1];
    }
    let inv = 1.0 / poly.len() as f64;
    [sx * inv, sy * inv]
}

/// Sutherland-Hodgman 法によりポリゴンを矩形領域 [min_x, max_x] x [min_y, max_y] でクリップする。
pub fn clip_polygon_to_rect(
    poly: &[Point],
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> Vec<Point> {
    if poly.len() < 3 {
        return Vec::new();
    }

    let mut output = poly.to_vec();

    // 左端: x >= min_x
    output = clip_against_edge(&output, |p| p[0] >= min_x - EPS, |a, b| {
        let t = (min_x - a[0]) / (b[0] - a[0]);
        [min_x, a[1] + t * (b[1] - a[1])]
    });
    // 右端: x <= max_x
    output = clip_against_edge(&output, |p| p[0] <= max_x + EPS, |a, b| {
        let t = (max_x - a[0]) / (b[0] - a[0]);
        [max_x, a[1] + t * (b[1] - a[1])]
    });
    // 上端: y >= min_y
    output = clip_against_edge(&output, |p| p[1] >= min_y - EPS, |a, b| {
        let t = (min_y - a[1]) / (b[1] - a[1]);
        [a[0] + t * (b[0] - a[0]), min_y]
    });
    // 下端: y <= max_y
    output = clip_against_edge(&output, |p| p[1] <= max_y + EPS, |a, b| {
        let t = (max_y - a[1]) / (b[1] - a[1]);
        [a[0] + t * (b[0] - a[0]), max_y]
    });

    // 近接重複頂点を除去
    dedup_polygon(&mut output);
    if output.len() < 3 || polygon_area(&output) < 1e-4 {
        return Vec::new();
    }
    output
}

fn clip_against_edge<FInside, FIntersect>(
    input: &[Point],
    inside: FInside,
    intersect: FIntersect,
) -> Vec<Point>
where
    FInside: Fn(Point) -> bool,
    FIntersect: Fn(Point, Point) -> Point,
{
    let n = input.len();
    if n == 0 {
        return Vec::new();
    }
    let mut output = Vec::with_capacity(n + 1);
    let mut s = input[n - 1];
    let mut s_in = inside(s);

    for &e in input {
        let e_in = inside(e);
        if e_in {
            if !s_in {
                output.push(intersect(s, e));
            }
            output.push(e);
        } else if s_in {
            output.push(intersect(s, e));
        }
        s = e;
        s_in = e_in;
    }
    output
}

fn dedup_polygon(poly: &mut Vec<Point>) {
    if poly.len() < 2 {
        return;
    }
    let mut cleaned: Vec<Point> = Vec::with_capacity(poly.len());
    for &p in poly.iter() {
        if let Some(&last) = cleaned.last() {
            let dx = p[0] - last[0];
            let dy = p[1] - last[1];
            if dx * dx + dy * dy < 1e-10 {
                continue;
            }
        }
        cleaned.push(p);
    }
    if cleaned.len() >= 2 {
        let first = cleaned[0];
        let last = *cleaned.last().unwrap();
        let dx = first[0] - last[0];
        let dy = first[1] - last[1];
        if dx * dx + dy * dy < 1e-10 {
            cleaned.pop();
        }
    }
    *poly = cleaned;
}

/// ポリゴンが凸であるかを判定する。
pub fn is_convex_polygon(poly: &[Point]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut sign = 0.0_f64;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let c = poly[(i + 2) % n];
        let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        if cross.abs() > 1e-9 {
            if sign == 0.0 {
                sign = cross.signum();
            } else if cross.signum() != sign {
                return false;
            }
        }
    }
    true
}

/// ポリゴンを三角形分割する（凸なら扇形分割、凹なら耳切り法）。
/// 戻り値は `poly` の頂点インデックスの組 `[i0, i1, i2]` の配列。
pub fn triangulate_polygon(poly: &[Point]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    if n == 3 {
        return vec![[0, 1, 2]];
    }

    if is_convex_polygon(poly) {
        let mut tris = Vec::with_capacity(n - 2);
        for i in 1..(n - 1) {
            tris.push([0, i, i + 1]);
        }
        return tris;
    }

    // 耳切り法（Ear Clipping）
    let signed_area = polygon_signed_area(poly);
    let orientation = if signed_area >= 0.0 { 1.0 } else { -1.0 };

    let mut indices: Vec<usize> = (0..n).collect();
    let mut tris = Vec::with_capacity(n - 2);

    let mut guard = 0;
    let max_guard = n * n * 2;

    while indices.len() > 3 && guard < max_guard {
        guard += 1;
        let m = indices.len();
        let mut ear_found = false;

        for i in 0..m {
            let prev = indices[(i + m - 1) % m];
            let curr = indices[i];
            let next = indices[(i + 1) % m];

            let a = poly[prev];
            let b = poly[curr];
            let c = poly[next];

            let cross = cross_2d(a, b, c) * orientation;
            if cross <= 1e-12 {
                continue;
            }

            // 他の頂点が三角形 abc の内部に含まれないことを確認
            let mut contains_other = false;
            for &other in &indices {
                if other == prev || other == curr || other == next {
                    continue;
                }
                if point_in_triangle(poly[other], a, b, c, orientation) {
                    contains_other = true;
                    break;
                }
            }

            if !contains_other {
                tris.push([prev, curr, next]);
                indices.remove(i);
                ear_found = true;
                break;
            }
        }

        if !ear_found {
            // 数値誤差で微小な共線頂点が残った場合のフォールバック
            let mut removed = false;
            for i in 0..indices.len() {
                let m = indices.len();
                let prev = indices[(i + m - 1) % m];
                let curr = indices[i];
                let next = indices[(i + 1) % m];
                if cross_2d(poly[prev], poly[curr], poly[next]).abs() <= 1e-9 {
                    indices.remove(i);
                    removed = true;
                    break;
                }
            }
            if !removed {
                break;
            }
        }
    }

    if indices.len() == 3 {
        tris.push([indices[0], indices[1], indices[2]]);
    }

    tris
}

#[inline]
fn cross_2d(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

#[inline]
fn point_in_triangle(p: Point, a: Point, b: Point, c: Point, orientation: f64) -> bool {
    let c1 = cross_2d(a, b, p) * orientation;
    let c2 = cross_2d(b, c, p) * orientation;
    let c3 = cross_2d(c, a, p) * orientation;
    c1 >= -1e-11 && c2 >= -1e-11 && c3 >= -1e-11
}

/// 描画用に事前計算したセル単位のメッシュデータ（GUI非依存）。
#[derive(Debug, Clone)]
pub struct CellRenderMesh {
    /// キャンバス座標系 (0..1000) の f32 頂点列。
    pub vertices: Vec<[f32; 2]>,
    /// `vertices` に対する三角形インデックス（3の倍数）。
    pub indices: Vec<u32>,
    /// バウンディングボックス（当たり判定高速化用）。
    pub bbox: BoundingBox,
}

/// セル配列から描画用メッシュ配列を構築する純粋関数。
pub fn build_cell_meshes(cells: &[crate::grids::Cell]) -> Vec<CellRenderMesh> {
    cells
        .iter()
        .map(|cell| {
            let vertices: Vec<[f32; 2]> = cell
                .points
                .iter()
                .map(|p| [p[0] as f32, p[1] as f32])
                .collect();
            let tris = triangulate_polygon(&cell.points);
            let mut indices = Vec::with_capacity(tris.len() * 3);
            for [a, b, c] in tris {
                indices.push(a as u32);
                indices.push(b as u32);
                indices.push(c as u32);
            }
            let bbox = BoundingBox::from_points(&cell.points).unwrap_or(BoundingBox {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 0.0,
                max_y: 0.0,
            });
            CellRenderMesh {
                vertices,
                indices,
                bbox,
            }
        })
        .collect()
}

/// 一様グリッドによる空間インデックス（大量セルでも高速な当たり判定を実現）。
#[derive(Debug, Clone)]
pub struct SpatialIndex {
    cols: usize,
    rows: usize,
    width: f64,
    height: f64,
    buckets: Vec<Vec<usize>>,
}

impl SpatialIndex {
    /// セル数に応じた推奨グリッド分割数（16〜128）。
    pub fn recommended_dim(cell_count: usize) -> usize {
        ((cell_count as f64).sqrt().ceil() as usize).clamp(16, 128)
    }

    pub fn build(cells: &[crate::grids::Cell], width: f64, height: f64, grid_dim: usize) -> Self {
        let cols = grid_dim.max(1);
        let rows = grid_dim.max(1);
        let mut buckets = vec![Vec::new(); cols * rows];

        for (idx, cell) in cells.iter().enumerate() {
            let Some(bbox) = BoundingBox::from_points(&cell.points) else {
                continue;
            };
            let min_c = ((bbox.min_x / width) * cols as f64)
                .floor()
                .clamp(0.0, (cols - 1) as f64) as usize;
            let max_c = ((bbox.max_x / width) * cols as f64)
                .floor()
                .clamp(0.0, (cols - 1) as f64) as usize;
            let min_r = ((bbox.min_y / height) * rows as f64)
                .floor()
                .clamp(0.0, (rows - 1) as f64) as usize;
            let max_r = ((bbox.max_y / height) * rows as f64)
                .floor()
                .clamp(0.0, (rows - 1) as f64) as usize;

            for r in min_r..=max_r {
                for c in min_c..=max_c {
                    buckets[r * cols + c].push(idx);
                }
            }
        }

        Self {
            cols,
            rows,
            width,
            height,
            buckets,
        }
    }

    /// 指定座標を含むセルのインデックスを返す。
    pub fn hit_test(&self, pt: Point, cells: &[crate::grids::Cell]) -> Option<usize> {
        if pt[0] < 0.0 || pt[0] > self.width || pt[1] < 0.0 || pt[1] > self.height {
            return None;
        }
        let c = ((pt[0] / self.width) * self.cols as f64)
            .floor()
            .clamp(0.0, (self.cols - 1) as f64) as usize;
        let r = ((pt[1] / self.height) * self.rows as f64)
            .floor()
            .clamp(0.0, (self.rows - 1) as f64) as usize;

        self.buckets[r * self.cols + c]
            .iter()
            .find(|&&idx| point_in_polygon(pt, &cells[idx].points))
            .copied()
    }

    /// 指定矩形 `[min_x..=max_x, min_y..=max_y]` と重なるバケット内の候補セル番号を重複なしで昇順に返す。
    pub fn query_rect(&self, min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Vec<usize> {
        if !min_x.is_finite()
            || !min_y.is_finite()
            || !max_x.is_finite()
            || !max_y.is_finite()
            || max_x < 0.0
            || min_x > self.width
            || max_y < 0.0
            || min_y > self.height
        {
            return Vec::new();
        }
        let min_c = ((min_x / self.width) * self.cols as f64)
            .floor()
            .clamp(0.0, (self.cols - 1) as f64) as usize;
        let max_c = ((max_x / self.width) * self.cols as f64)
            .floor()
            .clamp(0.0, (self.cols - 1) as f64) as usize;
        let min_r = ((min_y / self.height) * self.rows as f64)
            .floor()
            .clamp(0.0, (self.rows - 1) as f64) as usize;
        let max_r = ((max_y / self.height) * self.rows as f64)
            .floor()
            .clamp(0.0, (self.rows - 1) as f64) as usize;

        let mut out = Vec::new();
        for r in min_r..=max_r {
            for c in min_c..=max_c {
                out.extend_from_slice(&self.buckets[r * self.cols + c]);
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// `#rrggbb` または `#rrggbbaa` 形式のカラー文字列を `[r, g, b, a]` に変換する。
pub fn parse_hex_color(hex: &str) -> Option<[u8; 4]> {
    let s = hex.strip_prefix('#').unwrap_or(hex);
    if !s.is_ascii() {
        return None;
    }
    match s.len() {
        6 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            Some([r, g, b, 255])
        }
        8 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            let a = u8::from_str_radix(&s[6..8], 16).ok()?;
            Some([r, g, b, a])
        }
        _ => None,
    }
}

/// `[r, g, b]` を `#rrggbb` 文字列に変換する。
pub fn format_hex_color(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// セル同士が辺を共有している隣接リストを構築する（バケツ塗り用）。
///
/// 全セルの辺を量子化した端点の組で表し、並べ替えて同じ辺を持つセルどうしを結ぶ。
/// ハッシュ表を使うより割り当てが少なく、高密度（数万セル）でも速い。
pub fn build_adjacency(cells: &[crate::grids::Cell]) -> Vec<Vec<usize>> {
    #[inline]
    fn quantize(p: Point) -> u64 {
        // 0.01 単位で量子化した x, y を 32bit ずつ詰める（論理座標 0〜1000 の範囲を十分に覆う）
        let x = ((p[0] * 100.0).round() as i64 + (1 << 30)) as u64 & 0xffff_ffff;
        let y = ((p[1] * 100.0).round() as i64 + (1 << 30)) as u64 & 0xffff_ffff;
        (x << 32) | y
    }

    let total: usize = cells.iter().map(|c| c.points.len()).sum();
    let mut edges: Vec<(u64, u64, u32)> = Vec::with_capacity(total);
    for (cell_idx, cell) in cells.iter().enumerate() {
        let n = cell.points.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let a = quantize(cell.points[i]);
            let b = quantize(cell.points[(i + 1) % n]);
            if a == b {
                continue;
            }
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            edges.push((lo, hi, cell_idx as u32));
        }
    }
    edges.sort_unstable();

    let mut adj = vec![Vec::new(); cells.len()];
    let mut start = 0;
    while start < edges.len() {
        let key = (edges[start].0, edges[start].1);
        let mut end = start + 1;
        while end < edges.len() && (edges[end].0, edges[end].1) == key {
            end += 1;
        }
        for i in start..end {
            for j in (i + 1)..end {
                let (u, v) = (edges[i].2 as usize, edges[j].2 as usize);
                if u != v {
                    if !adj[u].contains(&v) {
                        adj[u].push(v);
                    }
                    if !adj[v].contains(&u) {
                        adj[v].push(u);
                    }
                }
            }
        }
        start = end;
    }
    adj
}
