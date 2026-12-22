//! 塗りの描画メッシュと集計値のキャッシュ。
//!
//! 高密度（数万セル）では、毎フレーム全セルの色を文字列から読み直してメッシュを組むと
//! それだけで数十〜数百 ms かかる。文書のリビジョン（変更回数）とグリッド設定が
//! 変わったときだけ作り直し、変わらないフレームでは同じメッシュ（`Arc`）を使い回す。

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use eframe::egui::{self, Color32, Mesh, Pos2, Rect};
use gridmark_core::CANVAS_SIZE;
use gridmark_core::document::Document;
use gridmark_core::geometry::{CellRenderMesh, parse_hex_color};
use gridmark_core::grids::{Cell, GridParams};

/// キャッシュの作り直しを判定するキー。
/// リビジョンに加え、念のため塗りの件数やレイヤー構成も含める（通知漏れへの備え）。
#[derive(Debug, Clone, PartialEq)]
struct Key {
    rev: u64,
    grid: GridParams,
    guides_sig: (usize, bool),
    active_layer: usize,
    layer_sig: Vec<(usize, bool)>,
    fills_len: usize,
}

impl Key {
    fn of(rev: u64, doc: &Document) -> Self {
        Self {
            rev,
            grid: doc.grid.clone(),
            guides_sig: (doc.guides.len(), doc.guides_only),
            active_layer: doc.active_layer,
            layer_sig: doc
                .layers
                .iter()
                .map(|l| (l.fills.len(), l.visible))
                .collect(),
            fills_len: doc.fills.len(),
        }
    }
}

/// 画面上の矩形と色の上書き指定ごとに変換済みメッシュを持つ。
struct Placed {
    rect: Rect,
    override_color: Option<Color32>,
    mesh: Arc<Mesh>,
}

#[derive(Default)]
pub struct FillRenderCache {
    key: Option<Key>,
    /// キャンバス座標（0〜1000）で組んだ、表示中の全レイヤーを重ねた塗りのメッシュ。
    canvas_mesh: Mesh,
    placed: Vec<Placed>,
    /// 編集中のレイヤーの、現在のグリッドで塗られたセル数。
    pub filled_in_active: usize,
    /// 各レイヤーの、現在のグリッドで塗られたセル数（毎フレーム全セル走査を避けるためのキャッシュ）。
    pub layer_filled_counts: Vec<usize>,
    /// 編集中のレイヤーの使用色（多い順）。
    pub used_colors: Vec<(String, usize)>,
}

impl FillRenderCache {
    /// 次の `ensure` で必ず作り直す（同じフレーム内で塗りが変わったとき）。
    pub fn invalidate(&mut self) {
        self.key = None;
    }

    /// 文書が変わっていれば作り直す。
    pub fn ensure(&mut self, rev: u64, doc: &Document, cells: &[Cell], meshes: &[CellRenderMesh]) {
        let key = Key::of(rev, doc);
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.rebuild(doc, cells, meshes);
        self.key = Some(key);
    }

    fn rebuild(&mut self, doc: &Document, cells: &[Cell], meshes: &[CellRenderMesh]) {
        // 上のレイヤーから順に探す（上が優先）。単一レイヤーなら編集中の塗りだけ。
        let mut sources: Vec<&gridmark_core::document::Fills> = Vec::new();
        if doc.layers.is_empty() {
            sources.push(&doc.fills);
        } else {
            for i in (0..doc.layers.len()).rev() {
                if doc.layers[i].visible {
                    sources.push(doc.layer_fills(i));
                }
            }
        }

        let mut parsed: HashMap<&str, Option<Color32>> = HashMap::new();
        let mut mesh = Mesh::default();
        for (cell, cell_mesh) in cells.iter().zip(meshes.iter()) {
            let Some(hex) = sources.iter().find_map(|f| f.get(&cell.id)) else {
                continue;
            };
            let color = *parsed.entry(hex.as_str()).or_insert_with(|| {
                parse_hex_color(hex).map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a))
            });
            let Some(color) = color else {
                continue;
            };
            if cell_mesh.indices.is_empty() {
                continue;
            }
            let base = mesh.vertices.len() as u32;
            mesh.vertices
                .extend(cell_mesh.vertices.iter().map(|&v| egui::epaint::Vertex {
                    pos: Pos2::new(v[0], v[1]),
                    uv: egui::epaint::WHITE_UV,
                    color,
                }));
            mesh.indices.extend(cell_mesh.indices.iter().map(|&i| base + i));
        }
        self.canvas_mesh = mesh;
        self.placed.clear();

        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut filled = 0;
        let layer_count = doc.layer_count();
        let mut layer_filled = vec![0usize; layer_count];
        for cell in cells {
            if let Some(color) = doc.fills.get(&cell.id) {
                filled += 1;
                *counts.entry(color.to_lowercase()).or_insert(0) += 1;
            }
            for (li, count) in layer_filled.iter_mut().enumerate() {
                if doc.layer_fills(li).contains_key(&cell.id) {
                    *count += 1;
                }
            }
        }
        let mut list: Vec<(String, usize)> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        self.filled_in_active = filled;
        self.layer_filled_counts = layer_filled;
        self.used_colors = list;
    }

    /// キャンバス座標の塗りを画面の `rect`（キャンバス全体が収まる正方形）へ配置したメッシュ。
    /// `override_color` を指定すると全セルをその色で塗る（単色プレビュー用）。
    /// 同じ配置なら前回のメッシュをそのまま返す。
    pub fn placed_mesh(&mut self, rect: Rect, override_color: Option<Color32>) -> Arc<Mesh> {
        if let Some(p) = self
            .placed
            .iter()
            .find(|p| p.rect == rect && p.override_color == override_color)
        {
            return p.mesh.clone();
        }
        let scale = rect.width() / CANVAS_SIZE as f32;
        let mut mesh = self.canvas_mesh.clone();
        for v in &mut mesh.vertices {
            v.pos = Pos2::new(rect.min.x + v.pos.x * scale, rect.min.y + v.pos.y * scale);
            if let Some(c) = override_color {
                v.color = c;
            }
        }
        let mesh = Arc::new(mesh);
        // パン・ズーム中に古い配置がたまらないよう、数を絞る
        if self.placed.len() >= 6 {
            self.placed.remove(0);
        }
        self.placed.push(Placed {
            rect,
            override_color,
            mesh: mesh.clone(),
        });
        mesh
    }
}
