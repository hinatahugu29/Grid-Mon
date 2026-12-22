//! ドキュメント状態、対称座標計算、Undo/Redo 履歴、JSON 保存/読込。

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::arrangement::{GuideShape, slice_cells_with_guides};
use crate::export_common::{CornerOverride, CornerStyle, ExportOptions, MAX_CORNER, corner_override_tolerance};
use crate::geometry::{Point, SpatialIndex, polygon_centroid};
use crate::grids::{Cell, GridParams, GridType, generate_cells};
use crate::{CANVAS_CENTER, CANVAS_SIZE};

/// セル ID -> "#rrggbb" 形式の色文字列。
pub type Fills = HashMap<String, String>;

/// 背景種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Background {
    #[default]
    Transparent,
    White,
    Black,
}

impl Background {
    pub const ALL: [Background; 3] = [
        Background::Transparent,
        Background::White,
        Background::Black,
    ];
}

/// 対称塗りモード。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Symmetry {
    #[default]
    None,
    Horizontal,
    Vertical,
    Both,
    Rotate180,
    /// 中心まわり 90° 刻みの 4 回回転対称。
    Rotate4,
    /// 中心まわり 60° 刻みの 6 回回転対称（六角形・放射グリッド向け）。
    Rotate6,
    /// 中心まわり 45° 刻みの 8 回回転対称（放射グリッド向け）。
    Rotate8,
    /// 4 回回転＋鏡映（上下左右＋対角線、万華鏡）。
    Kaleido4,
    /// 6 回回転＋鏡映（雪の結晶型の万華鏡）。
    Kaleido6,
}

impl Symmetry {
    pub const ALL: [Symmetry; 10] = [
        Symmetry::None,
        Symmetry::Horizontal,
        Symmetry::Vertical,
        Symmetry::Both,
        Symmetry::Rotate180,
        Symmetry::Rotate4,
        Symmetry::Rotate6,
        Symmetry::Rotate8,
        Symmetry::Kaleido4,
        Symmetry::Kaleido6,
    ];
}

/// 中心まわりの n 回回転（mirror が true なら鏡映も加えた二面体群）の像を返す。
fn rotational_points(pt: Point, n: u32, mirror: bool) -> Vec<Point> {
    let dx = pt[0] - CANVAS_CENTER;
    let dy = pt[1] - CANVAS_CENTER;
    let mut out = Vec::with_capacity(n as usize * if mirror { 2 } else { 1 });
    let step = std::f64::consts::TAU / n as f64;
    let bases: &[(f64, f64)] = if mirror {
        &[(dx, dy), (-dx, dy)]
    } else {
        &[(dx, dy)]
    };
    for &(bx, by) in bases {
        for k in 0..n {
            let (s, c) = (step * k as f64).sin_cos();
            out.push([
                CANVAS_CENTER + bx * c - by * s,
                CANVAS_CENTER + bx * s + by * c,
            ]);
        }
    }
    out
}

/// 指定座標に対して、対称モードに応じた反転・回転座標のリストを返す（先頭は元の座標）。
pub fn symmetry_points(pt: Point, symmetry: Symmetry) -> Vec<Point> {
    let mx = 2.0 * CANVAS_CENTER - pt[0];
    let my = 2.0 * CANVAS_CENTER - pt[1];
    match symmetry {
        Symmetry::None => vec![pt],
        Symmetry::Horizontal => vec![pt, [mx, pt[1]]],
        Symmetry::Vertical => vec![pt, [pt[0], my]],
        Symmetry::Both => vec![pt, [mx, pt[1]], [pt[0], my], [mx, my]],
        Symmetry::Rotate180 => vec![pt, [mx, my]],
        Symmetry::Rotate4 => rotational_points(pt, 4, false),
        Symmetry::Rotate6 => rotational_points(pt, 6, false),
        Symmetry::Rotate8 => rotational_points(pt, 8, false),
        Symmetry::Kaleido4 => rotational_points(pt, 4, true),
        Symmetry::Kaleido6 => rotational_points(pt, 6, true),
    }
}

/// 旧グリッドのセル群に塗られた色を、新グリッドのセル群へ幾何的に写し替える。
///
/// 新セルごとに重心と内側の複数サンプル点で旧グリッドの色を多数決し、
/// 最多の状態（未塗りを含む・同数なら重心の状態）を採用する。
/// `to` に属する既存の塗りは置き換えられる。`keep_source` が false なら `from` の塗りは取り除く
/// （密度変更時）。true なら残す（別グリッドへ写す場合）。その他のグリッドの塗りは保持する。
pub fn remap_fills(fills: &Fills, from: &[Cell], to: &[Cell], keep_source: bool) -> Fills {
    let mut out = fills.clone();
    if !keep_source {
        for cell in from {
            out.remove(&cell.id);
        }
    }
    for cell in to {
        out.remove(&cell.id);
    }
    if !from.iter().any(|c| fills.contains_key(&c.id)) {
        return out;
    }

    let index = SpatialIndex::build(
        from,
        CANVAS_SIZE,
        CANVAS_SIZE,
        SpatialIndex::recommended_dim(from.len()),
    );
    let sample_color = |pt: Point| -> Option<&String> {
        index
            .hit_test(pt, from)
            .and_then(|idx| fills.get(&from[idx].id))
    };

    for cell in to {
        if cell.points.len() < 3 {
            continue;
        }
        let center = polygon_centroid(&cell.points);
        let mut samples: Vec<Option<&String>> = Vec::with_capacity(cell.points.len() + 1);
        samples.push(sample_color(center));
        for p in &cell.points {
            samples.push(sample_color([
                center[0] + (p[0] - center[0]) * 0.6,
                center[1] + (p[1] - center[1]) * 0.6,
            ]));
        }
        let mut votes: Vec<(Option<&String>, usize)> = Vec::with_capacity(4);
        for color in samples {
            if let Some(entry) = votes.iter_mut().find(|(c, _)| *c == color) {
                entry.1 += 1;
            } else {
                votes.push((color, 1));
            }
        }
        // 同数の場合は先に登録された（重心の）状態を優先する
        let mut best: Option<(Option<&String>, usize)> = None;
        for &(color, count) in &votes {
            if best.is_none_or(|(_, b)| count > b) {
                best = Some((color, count));
            }
        }
        if let Some((Some(color), _)) = best {
            out.insert(cell.id.clone(), color.clone());
        }
    }
    out
}

fn default_app_name() -> String {
    "grid-mon".to_string()
}

/// 保存形式の版。
///
/// - 1: 作図ガイドで切り分けたセルの ID が `g-`（三つの輪グリッドと共通）
/// - 2: 同じく `guide-`
pub const DOCUMENT_VERSION: u32 = 2;

/// `version` のない保存ファイルは最初の版とみなす。
fn default_version() -> u32 {
    1
}

/// レイヤー数の上限。
pub const MAX_LAYERS: usize = 3;

fn default_true() -> bool {
    true
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// レイヤー。編集中（アクティブ）のレイヤーの塗りは [`Document::fills`] 側に置き、
/// ここの `fills` は空にしておく（既存のツールが `fills` をそのまま編集できるようにするため）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub fills: Fills,
}

impl Layer {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            visible: true,
            fills: Fills::new(),
        }
    }
}

/// ドキュメント JSON スキーマ。
///
/// `layers` が空の場合は `fills` だけを持つ単一レイヤーの文書として扱う（旧形式との互換）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    #[serde(default = "default_app_name")]
    pub app: String,
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub grid: GridParams,
    #[serde(default)]
    pub background: Background,
    #[serde(default)]
    pub symmetry: Symmetry,
    /// 編集中のレイヤーの塗り。
    #[serde(default)]
    pub fills: Fills,
    /// 全レイヤー（下から上の順）。空なら単一レイヤー。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    /// 編集中のレイヤー番号。
    #[serde(default)]
    pub active_layer: usize,
    /// 書き出し設定（角丸・フィレット・隙間・トリム・レイヤー別 SVG など）。
    #[serde(default, skip_serializing_if = "ExportOptions::is_default")]
    pub export: ExportOptions,
    /// 特定の頂点（角）に対する個別フィレット設定。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corner_overrides: Vec<CornerOverride>,
    /// ユーザーが配置した任意の作図ガイド図形（円・長方形・直線・正多角形）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<GuideShape>,
    /// true のときベースグリッドを使わず、作図ガイドだけで描画領域を切り分ける（Logo Grid モード）。
    #[serde(default, skip_serializing_if = "is_false")]
    pub guides_only: bool,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            app: default_app_name(),
            version: DOCUMENT_VERSION,
            grid: GridParams::default(),
            background: Background::Transparent,
            symmetry: Symmetry::None,
            fills: Fills::new(),
            layers: Vec::new(),
            active_layer: 0,
            export: ExportOptions::default(),
            corner_overrides: Vec::new(),
            guides: Vec::new(),
            guides_only: false,
        }
    }
}

impl Document {
    /// 文書のグリッド設定と作図ガイド（`guides` / `guides_only`）から最終的なセル一覧を生成する。
    pub fn generate_cells(&self) -> Vec<Cell> {
        if self.guides.is_empty() {
            return generate_cells(&self.grid);
        }
        if self.guides_only {
            return slice_cells_with_guides(&[], &self.guides, true);
        }
        let base = generate_cells(&self.grid);
        slice_cells_with_guides(&base, &self.guides, false)
    }

    // ---- レイヤー ----

    /// 単一レイヤーの文書を、明示的なレイヤー 1 枚の形にする。
    fn ensure_layers(&mut self) {
        if self.layers.is_empty() {
            self.layers.push(Layer::new("レイヤー 1"));
            self.active_layer = 0;
        }
        self.active_layer = self.active_layer.min(self.layers.len() - 1);
    }

    /// レイヤー数（単一レイヤー文書は 1）。
    pub fn layer_count(&self) -> usize {
        self.layers.len().max(1)
    }

    /// 編集中のレイヤーが表示されているか。
    pub fn active_layer_visible(&self) -> bool {
        self.layers
            .get(self.active_layer)
            .is_none_or(|l| l.visible)
    }

    /// 表示中の全レイヤーを下から重ねた塗り（上のレイヤーが優先）。単一レイヤーなら複製しない。
    pub fn visible_fills(&self) -> Cow<'_, Fills> {
        if self.layers.is_empty() {
            return Cow::Borrowed(&self.fills);
        }
        let mut out = Fills::new();
        for (i, layer) in self.layers.iter().enumerate() {
            if !layer.visible {
                continue;
            }
            let src = if i == self.active_layer {
                &self.fills
            } else {
                &layer.fills
            };
            out.extend(src.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        Cow::Owned(out)
    }

    /// 指定レイヤーの塗り（編集中のレイヤーなら `fills`）。範囲外インデックス時は安全に `fills` を返す。
    pub fn layer_fills(&self, index: usize) -> &Fills {
        if self.layers.is_empty() || index == self.active_layer {
            &self.fills
        } else {
            self.layers
                .get(index)
                .map(|l| &l.fills)
                .unwrap_or(&self.fills)
        }
    }

    /// 編集中の塗りだけを `fills` に差し替えた複製を作る（塗りを二重に複製しない）。
    /// 高密度では塗りの複製が重いため、ストローク前の状態を履歴に積むときに使う。
    pub fn clone_with_fills(&self, fills: Fills) -> Self {
        Self {
            app: self.app.clone(),
            version: self.version,
            grid: self.grid.clone(),
            background: self.background,
            symmetry: self.symmetry,
            fills,
            layers: self.layers.clone(),
            active_layer: self.active_layer,
            export: self.export,
            corner_overrides: self.corner_overrides.clone(),
            guides: self.guides.clone(),
            guides_only: self.guides_only,
        }
    }

    /// 編集するレイヤーを切り替える。
    pub fn select_layer(&mut self, index: usize) -> bool {
        self.ensure_layers();
        if index >= self.layers.len() || index == self.active_layer {
            return false;
        }
        self.layers[self.active_layer].fills = std::mem::take(&mut self.fills);
        self.fills = std::mem::take(&mut self.layers[index].fills);
        self.active_layer = index;
        true
    }

    /// 編集中のレイヤーの上に新しいレイヤーを追加して選択する（上限に達していれば false）。
    pub fn add_layer(&mut self) -> bool {
        self.ensure_layers();
        if self.layers.len() >= MAX_LAYERS {
            return false;
        }
        let used: Vec<&str> = self.layers.iter().map(|l| l.name.as_str()).collect();
        let name = (1..)
            .map(|n| format!("レイヤー {n}"))
            .find(|n| !used.contains(&n.as_str()))
            .unwrap_or_default();
        self.layers[self.active_layer].fills = std::mem::take(&mut self.fills);
        let index = self.active_layer + 1;
        self.layers.insert(index, Layer::new(name));
        self.active_layer = index;
        true
    }

    /// 編集中のレイヤーを削除する（最後の 1 枚は削除できない）。
    pub fn remove_layer(&mut self) -> bool {
        if self.layers.len() <= 1 || self.active_layer >= self.layers.len() {
            return false;
        }
        self.layers.remove(self.active_layer);
        self.active_layer = self.active_layer.min(self.layers.len() - 1);
        self.fills = std::mem::take(&mut self.layers[self.active_layer].fills);
        true
    }

    /// 編集中のレイヤーを上（+1）または下（-1）へ移動する。
    pub fn move_layer(&mut self, delta: isize) -> bool {
        if self.layers.len() <= 1 || self.active_layer >= self.layers.len() {
            return false;
        }
        let target = self.active_layer as isize + delta;
        if target < 0 || target as usize >= self.layers.len() {
            return false;
        }
        let target = target as usize;
        self.layers.swap(self.active_layer, target);
        self.active_layer = target;
        true
    }

    /// 編集中のレイヤーを 1 つ下のレイヤーへ統合する（上のレイヤーの色が優先）。
    pub fn merge_layer_down(&mut self) -> bool {
        if self.layers.len() <= 1
            || self.active_layer == 0
            || self.active_layer >= self.layers.len()
        {
            return false;
        }
        let below = self.active_layer - 1;
        let mut merged = std::mem::take(&mut self.layers[below].fills);
        merged.extend(std::mem::take(&mut self.fills));
        self.layers.remove(self.active_layer);
        self.active_layer = below;
        self.fills = merged;
        true
    }

    /// レイヤーの表示・非表示を切り替える。
    pub fn set_layer_visible(&mut self, index: usize, visible: bool) -> bool {
        self.ensure_layers();
        match self.layers.get_mut(index) {
            Some(layer) if layer.visible != visible => {
                layer.visible = visible;
                true
            }
            _ => false,
        }
    }

    /// 全レイヤーの塗りを関数で写し替える（密度変更時など）。`base` は同じレイヤー構成の文書。
    pub fn remap_layers_from(&mut self, base: &Document, from: &[Cell], to: &[Cell]) {
        self.fills = remap_fills(&base.fills, from, to, false);
        for (layer, base_layer) in self.layers.iter_mut().zip(base.layers.iter()) {
            layer.fills = remap_fills(&base_layer.fills, from, to, false);
        }
    }

    /// 全レイヤーの塗りを元のグリッド分を残したまま新しいグリッドへ写し替える（グリッド種別切替時）。
    /// いずれかのレイヤーに元の塗りがあれば true を返す。
    pub fn remap_layers_keep_source(&mut self, from: &[Cell], to: &[Cell]) -> bool {
        let has_any = from.iter().any(|c| {
            self.fills.contains_key(&c.id)
                || self.layers.iter().any(|l| l.fills.contains_key(&c.id))
        });
        if !has_any {
            return false;
        }
        self.fills = remap_fills(&self.fills, from, to, true);
        for layer in &mut self.layers {
            layer.fills = remap_fills(&layer.fills, from, to, true);
        }
        true
    }

    // ---- 塗り ----

    /// 指定座標の個別フィレット設定を追加・更新する（近傍に既存があれば置換）。
    pub fn set_corner_override(
        &mut self,
        pt: Point,
        radius: f64,
        style: Option<CornerStyle>,
        cell_size: f64,
    ) {
        if !pt[0].is_finite() || !pt[1].is_finite() || !radius.is_finite() {
            return;
        }
        let radius = radius.clamp(0.0, MAX_CORNER);
        let tol_sq = corner_override_tolerance(cell_size).powi(2);
        if let Some(ov) = self
            .corner_overrides
            .iter_mut()
            .find(|ov| (ov.x - pt[0]).powi(2) + (ov.y - pt[1]).powi(2) <= tol_sq)
        {
            ov.x = pt[0];
            ov.y = pt[1];
            ov.radius = radius;
            ov.style = style;
        } else {
            self.corner_overrides.push(CornerOverride {
                x: pt[0],
                y: pt[1],
                radius,
                style,
            });
        }
    }

    /// 指定座標付近の個別フィレット設定を削除する。削除できたら true。
    pub fn remove_corner_override(&mut self, pt: Point, cell_size: f64) -> bool {
        let tol_sq = corner_override_tolerance(cell_size).powi(2);
        let before = self.corner_overrides.len();
        self.corner_overrides
            .retain(|ov| (ov.x - pt[0]).powi(2) + (ov.y - pt[1]).powi(2) > tol_sq);
        self.corner_overrides.len() != before
    }

    /// 現在のグリッド種別（および作図ガイド分割セル）に属する塗りだけを全消去する。
    pub fn clear_current_grid_fills(&mut self) {
        let prefix = format!("{}-", self.grid.grid_type.id_prefix());
        let clear_guide_cells = !self.guides.is_empty() || self.guides_only;
        self.fills.retain(|k, _| {
            !k.starts_with(&prefix) && !(clear_guide_cells && k.starts_with("guide-"))
        });
    }

    /// 現在のグリッドで使われている色と使用セル数を返す（使用数降順）。
    pub fn used_colors_in_grid(&self, cells: &[Cell]) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for cell in cells {
            if let Some(color) = self.fills.get(&cell.id) {
                *counts.entry(color.to_lowercase()).or_insert(0) += 1;
            }
        }
        let mut list: Vec<(String, usize)> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        list
    }

    /// 現在のグリッド内の指定色を別色へ一括置換し、変更されたセル数を返す。
    pub fn replace_color_in_grid(&mut self, cells: &[Cell], from_hex: &str, to_hex: &str) -> usize {
        if from_hex.eq_ignore_ascii_case(to_hex) {
            return 0;
        }
        let mut changed = 0usize;
        for cell in cells {
            if let Some(color) = self.fills.get_mut(&cell.id)
                && color.eq_ignore_ascii_case(from_hex)
            {
                *color = to_hex.to_string();
                changed += 1;
            }
        }
        changed
    }

    /// JSON 文字列へシリアライズする。
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// JSON 文字列からデシリアライズする（未知フィールドは無視、欠落は既定値補完）。
    pub fn from_json_str(json: &str) -> Result<Self, serde_json::Error> {
        use serde::de::Error as _;
        // 項目がすべて省略可能なため、別の JSON（レシピなど）も空の文書として読めてしまう。
        // 保存ファイルの項目が 1 つもないものは、取り違えとして断る
        let value: serde_json::Value = serde_json::from_str(json)?;
        let is_document = value
            .as_object()
            .is_some_and(|o| ["grid", "fills", "layers", "guides"].iter().any(|k| o.contains_key(*k)));
        if !is_document {
            let is_recipe = value.is_array() || value.get("ops").is_some();
            return Err(serde_json::Error::custom(if is_recipe {
                "これはレシピ（操作スクリプト）で、保存ファイルではありません（レシピとして適用してください）"
            } else {
                "Grid-Mon の保存ファイルではありません（grid / fills / layers がありません）"
            }));
        }
        let mut doc: Document = serde_json::from_value(value)?;
        doc.grid.density = doc.grid.clamped_density();
        // 非有限値（NaN/Inf）や範囲外値をサニタイズ
        doc.export.sanitize();
        doc.corner_overrides.retain(|ov| {
            ov.x.is_finite() && ov.y.is_finite() && ov.radius.is_finite()
        });
        for ov in &mut doc.corner_overrides {
            ov.radius = ov.radius.clamp(0.0, MAX_CORNER);
        }
        if doc.layers.is_empty() {
            doc.active_layer = 0;
        } else {
            doc.layers.truncate(MAX_LAYERS);
            doc.active_layer = doc.active_layer.min(doc.layers.len() - 1);
            // 編集中のレイヤーの実体は `fills` 側に集める
            let slot = std::mem::take(&mut doc.layers[doc.active_layer].fills);
            for (k, v) in slot {
                doc.fills.entry(k).or_insert(v);
            }
        }
        if doc.version < 2 {
            doc.migrate_guide_cell_ids();
        }
        doc.version = doc.version.max(DOCUMENT_VERSION);
        Ok(doc)
    }

    /// 版 1 の保存ファイルで `g-` だったガイド分割セルの塗りを、今の `guide-` の ID へ移す。
    fn migrate_guide_cell_ids(&mut self) {
        let has_old_ids = |fills: &Fills| fills.keys().any(|k| k.starts_with("g-"));
        if self.guides.is_empty()
            || !(has_old_ids(&self.fills) || self.layers.iter().any(|l| has_old_ids(&l.fills)))
        {
            return;
        }
        let cells = self.generate_cells();
        // 版 1 と同じ順・同じ規則で ID を振り直し、旧 ID と新 ID の対応を作る
        // （三つの輪グリッドでは、切り分けられていないセルの `g-` と重なると連番が付いていた）
        let mut used: HashSet<String> = cells
            .iter()
            .filter(|c| !c.id.starts_with("guide-"))
            .map(|c| c.id.clone())
            .collect();
        let mut renames: Vec<(String, &str)> = Vec::new();
        for cell in &cells {
            let Some(rest) = cell.id.strip_prefix("guide-") else {
                continue;
            };
            let base = format!("g-{rest}");
            let mut old_id = base.clone();
            let mut k = 1;
            while !used.insert(old_id.clone()) {
                k += 1;
                old_id = format!("{base}-{k}");
            }
            renames.push((old_id, &cell.id));
        }
        for fills in std::iter::once(&mut self.fills)
            .chain(self.layers.iter_mut().map(|l| &mut l.fills))
        {
            for (old_id, new_id) in &renames {
                if let Some(color) = fills.remove(old_id) {
                    fills.entry((*new_id).to_string()).or_insert(color);
                }
            }
        }
    }

    /// 指定パスへ JSON をアトミックに保存する（一時ファイルへ書き出してからリネーム置換）。
    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        let json = self
            .to_json_pretty()
            .map_err(|e| format!("JSON シリアライズに失敗しました: {e}"))?;
        write_atomic(path, json.as_bytes())
            .map_err(|e| format!("ファイルの書き込みに失敗しました: {e}"))
    }

    /// 指定パスから JSON を読み込む。
    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("ファイルの読み込みに失敗しました: {e}"))?;
        Self::from_json_str(&text).map_err(|e| format!("JSON の解析に失敗しました: {e}"))
    }
}

/// 同一ディレクトリの一時ファイルへ書き込んでからリネーム置換する安全な書き込み。
/// ライブリロード監視中（CLI / MCP からの保存時）に書き込み途中のファイルを読まないようにする。
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("gridmon");
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let tmp_path = path.with_file_name(format!(".{file_name}.{pid}.{seq}.tmp"));

    let write_res = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp_path)?;
        f.write_all(data)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    let mut last_err = None;
    for attempt in 0..5u32 {
        match fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(e) if attempt < 4 && e.kind() == std::io::ErrorKind::PermissionDenied => {
                last_err = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(15 * (attempt as u64 + 1)));
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(e);
            }
        }
    }
    let _ = fs::remove_file(&tmp_path);
    Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

/// 履歴に積む状態のおおよそのメモリ量（バイト）。履歴のメモリ上限の判定に使う。
pub trait ApproxSize {
    fn approx_size(&self) -> usize;
}

/// HashMap 1 要素あたりの管理領域の目安（String 2 つ分のヘッダ＋ハッシュ表の空き）。
const FILL_ENTRY_OVERHEAD: usize = 64;

impl ApproxSize for Fills {
    fn approx_size(&self) -> usize {
        self.iter()
            .map(|(k, v)| k.len() + v.len() + FILL_ENTRY_OVERHEAD)
            .sum::<usize>()
            + 48
    }
}

impl ApproxSize for Document {
    fn approx_size(&self) -> usize {
        std::mem::size_of::<Document>()
            + self.fills.approx_size()
            + self
                .layers
                .iter()
                .map(|l| l.name.len() + l.fills.approx_size())
                .sum::<usize>()
            + self.corner_overrides.len() * std::mem::size_of::<CornerOverride>()
            + self.guides.len() * std::mem::size_of::<GuideShape>()
    }
}

/// Undo / Redo 履歴管理（既定は塗り状態のみ、アプリでは文書全体のスナップショットを保持）。
///
/// 件数（`max_entries`）に加えて、積んだ状態の合計メモリ量（`max_bytes`）でも上限を設ける。
/// 高解像度・複数レイヤーで全面を塗った文書でも、メモリを使い過ぎないようにするため。
/// 上限を超えたら古いものから捨てる（直前の 1 件は必ず残す）。
#[derive(Debug, Clone)]
pub struct History<T = Fills> {
    undo_stack: VecDeque<(T, usize)>,
    redo_stack: Vec<(T, usize)>,
    max_entries: usize,
    max_bytes: usize,
    total_bytes: usize,
}

/// 履歴のメモリ上限の既定値（128 MiB。密度 256 を全面に塗った文書でも 20 回以上戻せる）。
pub const DEFAULT_HISTORY_BYTES: usize = 128 * 1024 * 1024;

impl<T: PartialEq + ApproxSize> Default for History<T> {
    fn default() -> Self {
        Self::new(100)
    }
}

impl<T: PartialEq + ApproxSize> History<T> {
    pub fn new(max_entries: usize) -> Self {
        Self::with_limits(max_entries, DEFAULT_HISTORY_BYTES)
    }

    pub fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            max_entries: max_entries.max(1),
            max_bytes,
            total_bytes: 0,
        }
    }

    /// 変更前のスナップショットを積む（直前と同一なら無視）。
    pub fn push(&mut self, snapshot: T) {
        if self.undo_stack.back().map(|(s, _)| s) == Some(&snapshot) {
            return;
        }
        for (_, size) in self.redo_stack.drain(..) {
            self.total_bytes -= size;
        }
        let size = snapshot.approx_size();
        self.total_bytes += size;
        self.undo_stack.push_back((snapshot, size));
        self.trim();
    }

    /// 件数・メモリ量の上限を超えた分を古いものから捨てる。
    fn trim(&mut self) {
        while self.undo_stack.len() > 1
            && (self.undo_stack.len() > self.max_entries || self.total_bytes > self.max_bytes)
        {
            if let Some((_, size)) = self.undo_stack.pop_front() {
                self.total_bytes -= size;
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// 元に戻せる回数。
    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    /// 履歴が使っているおおよそのメモリ量（バイト）。
    pub fn approx_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Undo を実行し、復元すべき状態を返す。
    pub fn undo(&mut self, current: T) -> Option<T> {
        let (prev, prev_size) = self.undo_stack.pop_back()?;
        self.total_bytes -= prev_size;
        let size = current.approx_size();
        self.total_bytes += size;
        self.redo_stack.push((current, size));
        Some(prev)
    }

    /// Redo を実行し、復元すべき状態を返す。
    pub fn redo(&mut self, current: T) -> Option<T> {
        let (next, next_size) = self.redo_stack.pop()?;
        self.total_bytes -= next_size;
        let size = current.approx_size();
        self.total_bytes += size;
        self.undo_stack.push_back((current, size));
        self.trim();
        Some(next)
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.total_bytes = 0;
    }
}

/// 開始セルと同じ状態（未塗り or 同色）の連結領域を一括で塗りつぶす／消去する。
/// 1セルでも変更があれば true を返す。
pub fn flood_fill(
    cells: &[Cell],
    adjacency: &[Vec<usize>],
    fills: &mut Fills,
    start_idx: usize,
    new_color: Option<&str>,
) -> bool {
    if start_idx >= cells.len() || start_idx >= adjacency.len() {
        return false;
    }

    let target_color = fills.get(&cells[start_idx].id).cloned();
    if target_color.as_deref() == new_color {
        return false;
    }

    let mut visited = vec![false; cells.len()];
    let mut queue = VecDeque::new();
    visited[start_idx] = true;
    queue.push_back(start_idx);

    let mut changed = false;
    while let Some(idx) = queue.pop_front() {
        let cell_id = &cells[idx].id;
        match new_color {
            Some(hex) => {
                fills.insert(cell_id.clone(), hex.to_string());
            }
            None => {
                fills.remove(cell_id);
            }
        }
        changed = true;

        for &nb in &adjacency[idx] {
            if visited[nb] {
                continue;
            }
            if fills.get(&cells[nb].id) == target_color.as_ref() {
                visited[nb] = true;
                queue.push_back(nb);
            }
        }
    }

    changed
}

/// 初回起動時に表示する幾何学的なサンプルマーク。
pub fn sample_document() -> Document {
    let mut doc = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 8,
        },
        background: Background::Transparent,
        symmetry: Symmetry::Both,
        ..Document::default()
    };

    // 幾何学的な「G / ダイヤ」風の対称マーク（8x8）
    let teal = "#2dd4bf";
    let indigo = "#6366f1";
    let amber = "#f59e0b";

    let teal_cells = [
        (1, 2),
        (1, 3),
        (1, 4),
        (1, 5),
        (2, 1),
        (2, 6),
        (3, 1),
        (3, 6),
        (4, 1),
        (4, 6),
        (5, 1),
        (5, 6),
        (6, 2),
        (6, 3),
        (6, 4),
        (6, 5),
    ];
    for (r, c) in teal_cells {
        doc.fills.insert(format!("s-{r}-{c}"), teal.to_string());
    }

    let indigo_cells = [
        (2, 3),
        (2, 4),
        (3, 2),
        (3, 5),
        (4, 2),
        (4, 5),
        (5, 3),
        (5, 4),
    ];
    for (r, c) in indigo_cells {
        doc.fills.insert(format!("s-{r}-{c}"), indigo.to_string());
    }

    let amber_cells = [(3, 3), (3, 4), (4, 3), (4, 4)];
    for (r, c) in amber_cells {
        doc.fills.insert(format!("s-{r}-{c}"), amber.to_string());
    }

    doc
}
