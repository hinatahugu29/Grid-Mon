//! アプリケーション状態・画面遷移・ファイル操作・キーボードショートカット。

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use gridmark_core::CANVAS_SIZE;
use gridmark_core::arrangement::{GuideShape, preset_guides};
use gridmark_core::color::{ColorVariation, apply_variation};
use gridmark_core::document::{
    Background, Document, Fills, History, Symmetry, sample_document,
};
use gridmark_core::export_common::SmoothMode;
use gridmark_core::export_png::{
    DEFAULT_PNG_SIZE, export_favicon_set, export_png_to_file_with_options,
    render_png_bytes_with_options,
};
use gridmark_core::export_svg::{
    SvgExportOptions, export_svg_to_file_with_options, render_svg_from_cells_with_options,
};
use gridmark_core::geometry::{
    CellRenderMesh, Point, SpatialIndex, build_adjacency, build_cell_meshes, format_hex_color,
    parse_hex_color,
};
use gridmark_core::grids::{Cell, GridParams};
use gridmark_core::script::{Recipe, apply_recipe, report_text, summary_text};
use gridmark_core::selection::{
    SelectionClipboard, SelectionTransform, copy_selection, erase_selection, paste_clipboard,
    transform_selection, typical_cell_size,
};
use gridmark_core::trace::{TraceOptions, trace_rgba_to_fills};

use crate::autosave;
use crate::canvas::{
    CanvasState, CanvasView, FilletDrag, GuideDrag, GuideToolKind, PaintTool, SelectDrag,
    UnderlayView, show_canvas,
};
use crate::gallery::{GalleryWindow, show_gallery_window};
use crate::generator_window::{GeneratorWindow, show_generator_window};
use crate::i18n;
use crate::panel::{PALETTE_PRESETS, PanelState, show_panel};
use crate::preview_window::{ExportPreviewCache, PreviewWindow, show_preview_window};
use crate::render_cache::FillRenderCache;
use crate::recipe_window::{CHAT_PROMPT, RecipeAction, RecipeWindow, show_recipe_window};
use crate::settings::AppSettings;
use crate::snapshots::{MAX_SNAPSHOTS, Snapshot, SnapshotAction, show_snapshots_window};
use crate::underlay::Underlay;
use crate::variations::show_variations_window;

/// 未保存確認ダイアログ後に実行する保留アクション。
#[derive(Debug, Clone, PartialEq, Eq)]
enum PendingAction {
    NewDocument,
    LoadSample,
    OpenDocument,
    OpenPath(PathBuf),
    CloseApp,
}

/// グリッド生成・メッシュ・空間インデックス・隣接グラフのキャッシュ。
struct GridCache {
    params: GridParams,
    guides: Vec<GuideShape>,
    guides_only: bool,
    cells: Vec<Cell>,
    meshes: Vec<CellRenderMesh>,
    spatial: SpatialIndex,
    adjacency: Vec<Vec<usize>>,
    /// 代表的なセルの一辺（ブラシ半径の基準）。
    cell_size: f64,
}

impl GridCache {
    fn build(doc: &Document) -> Self {
        let cells = doc.generate_cells();
        let meshes = build_cell_meshes(&cells);
        let grid_dim = SpatialIndex::recommended_dim(cells.len());
        let spatial = SpatialIndex::build(&cells, CANVAS_SIZE, CANVAS_SIZE, grid_dim);
        let adjacency = build_adjacency(&cells);
        let cell_size = typical_cell_size(&cells);
        Self {
            params: doc.grid.clone(),
            guides: doc.guides.clone(),
            guides_only: doc.guides_only,
            cells,
            meshes,
            spatial,
            adjacency,
            cell_size,
        }
    }

    fn ensure_up_to_date(&mut self, doc: &Document) {
        if self.params != doc.grid
            || self.guides != doc.guides
            || self.guides_only != doc.guides_only
        {
            *self = Self::build(doc);
        }
    }
}

/// スライダーのドラッグのような連続変更を、1 回の Undo にまとめるための状態。
#[derive(Debug, Default)]
struct EditSession {
    active: bool,
}

impl EditSession {
    /// 1 フレーム分の結果を受け取り、変更前の状態を履歴に積むべきなら true を返す。
    /// ボタンを押している間（離したフレームを含む）の変更は、最初の 1 回だけ積む。
    fn frame(&mut self, changed: bool, pointer_down: bool) -> bool {
        let push = changed && !self.active;
        self.active = pointer_down && (self.active || changed);
        push
    }
}

pub struct GridMarkApp {
    doc: Document,
    cache: GridCache,
    /// 文書のリビジョン（変更のたびに増える。描画キャッシュの作り直し判定に使う）。
    doc_rev: u64,
    fill_cache: FillRenderCache,
    density_drag: Option<u32>,
    /// 文書全体（グリッド・対称・背景・塗り）のスナップショット履歴。
    history: History<Document>,
    /// 密度変更の連続操作中に、劣化なく写し直すための基準スナップショット。
    density_session: Option<Document>,
    /// 書き出し設定（角丸・隙間など）のスライダー操作を 1 回の Undo にまとめる。
    export_session: EditSession,
    carry_over_on_grid_switch: bool,
    view: CanvasView,
    active_color_rgb: [u8; 3],
    palette_preset_idx: usize,
    tool: PaintTool,
    show_grid_lines: bool,
    show_fillet_preview: bool,
    png_size: u32,

    // ストローク中の Undo スナップショットと補間用座標
    stroke_snapshot: Option<Fills>,
    stroke_changed: bool,
    last_paint_pos: Option<Point>,
    shape_start: Option<(Point, bool)>,

    // 範囲選択
    selection: Vec<usize>,
    selection_grid: GridParams,
    select_drag: Option<SelectDrag>,
    fillet_drag: Option<FilletDrag>,
    fillet_doc_snapshot: Option<Document>,
    guide_kind: GuideToolKind,
    guide_snap: bool,
    guide_symmetry: bool,
    guide_drag: Option<GuideDrag>,
    clipboard: SelectionClipboard,

    // 設定・下絵・ウィンドウ
    settings: AppSettings,
    custom_palette_name: String,
    underlay: Option<Underlay>,
    trace_max_colors: usize,
    trace_ignore_white: bool,
    trace_use_palette: bool,
    show_variations: bool,
    recipe_window: RecipeWindow,
    gallery_window: GalleryWindow,
    generator_window: GeneratorWindow,
    preview_window: PreviewWindow,
    export_preview_cache: ExportPreviewCache,
    canvas_finish_cache: ExportPreviewCache,
    snapshots: Vec<Snapshot>,
    show_snapshots: bool,

    // ファイル・未保存・自動保存・外部変更監視
    current_path: Option<PathBuf>,
    watch_current_file: bool,
    last_file_mtime: Option<SystemTime>,
    /// 未保存の編集があるときに検出した外部変更（確認ダイアログで適用するか選ぶ）。
    external_change: Option<Document>,
    last_watch_check: Instant,
    dirty: bool,
    autosave_pending: bool,
    last_edit_time: Option<Instant>,
    status_message: Option<String>,

    // モーダル状態
    pending_action: Option<PendingAction>,
    allow_close: bool,
    show_shortcuts_help: bool,
    last_title: String,
}

impl GridMarkApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        setup_visuals(&cc.egui_ctx);
        setup_japanese_fonts(&cc.egui_ctx);

        let (doc, status_message) = match autosave::load_autosave() {
            Some(restored) => (
                restored,
                Some("前回の作業状態を自動復元しました".to_string()),
            ),
            None => (
                sample_document(),
                Some("サンプルマークを読み込みました".to_string()),
            ),
        };

        let cache = GridCache::build(&doc);
        let doc_grid_for_selection = doc.grid.clone();

        let mut app = Self {
            doc,
            cache,
            doc_rev: 0,
            density_drag: None,
            fill_cache: FillRenderCache::default(),
            history: History::default(),
            density_session: None,
            export_session: EditSession::default(),
            carry_over_on_grid_switch: false,
            view: CanvasView::default(),
            active_color_rgb: [0x2d, 0xd4, 0xbf], // #2dd4bf
            palette_preset_idx: 0,
            tool: PaintTool::Brush,
            show_grid_lines: true,
            show_fillet_preview: true,
            png_size: DEFAULT_PNG_SIZE,
            stroke_snapshot: None,
            stroke_changed: false,
            last_paint_pos: None,
            shape_start: None,
            selection: Vec::new(),
            selection_grid: doc_grid_for_selection,
            select_drag: None,
            fillet_drag: None,
            fillet_doc_snapshot: None,
            guide_kind: GuideToolKind::Circle,
            guide_snap: true,
            guide_symmetry: true,
            guide_drag: None,
            clipboard: SelectionClipboard::default(),
            settings: AppSettings::load(),
            custom_palette_name: String::new(),
            underlay: None,
            trace_max_colors: 6,
            trace_ignore_white: true,
            trace_use_palette: false,
            show_variations: false,
            recipe_window: RecipeWindow::default(),
            gallery_window: GalleryWindow::default(),
            generator_window: GeneratorWindow::default(),
            preview_window: PreviewWindow::default(),
            export_preview_cache: ExportPreviewCache::default(),
            canvas_finish_cache: ExportPreviewCache::with_size(1024, true),
            snapshots: Vec::new(),
            show_snapshots: false,
            current_path: None,
            watch_current_file: true,
            last_file_mtime: None,
            external_change: None,
            last_watch_check: Instant::now(),
            dirty: false,
            autosave_pending: false,
            last_edit_time: None,
            status_message,
            pending_action: None,
            allow_close: false,
            show_shortcuts_help: false,
            last_title: String::new(),
        };

        if let Some(path) = initial_path
            && path.exists()
        {
            app.open_initial_path(&cc.egui_ctx, path);
        }
        app
    }

    /// コマンドライン引数で渡されたファイル（JSON・レシピ・画像）を起動時に開く。
    fn open_initial_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "bmp" => {
                self.load_underlay_path(ctx, &path);
            }
            "json" | "txt" | "md" => {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    let is_recipe = serde_json::from_str::<serde_json::Value>(&text)
                        .ok()
                        .is_some_and(|v| v.is_array() || v.get("ops").is_some());
                    if is_recipe {
                        match self.apply_recipe_text(&text, true) {
                            Ok(_) => {
                                self.status_message = Some(format!(
                                    "起動引数のレシピを適用しました: {}",
                                    path.file_name()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("recipe.json")
                                ));
                            }
                            Err(e) => {
                                self.status_message = Some(format!("レシピ適用エラー: {e}"));
                            }
                        }
                    } else {
                        self.open_path(path);
                    }
                }
            }
            _ => {
                self.open_path(path);
            }
        }
    }

    fn mark_dirty(&mut self) {
        self.doc_rev = self.doc_rev.wrapping_add(1);
        self.dirty = true;
        self.autosave_pending = true;
        self.last_edit_time = Some(Instant::now());
    }

    fn maybe_flush_autosave(&mut self) {
        if !self.autosave_pending {
            return;
        }
        let should_flush = self
            .last_edit_time
            .map(|t| t.elapsed() >= Duration::from_millis(800))
            .unwrap_or(true);
        if should_flush {
            let _ = autosave::save_autosave(&self.doc);
            self.autosave_pending = false;
        }
    }

    fn flush_autosave_now(&mut self) {
        let _ = autosave::save_autosave(&self.doc);
        self.autosave_pending = false;
    }

    /// 文書切替・Undo/Redo・ガイド変更時に選択範囲やドラッグ中の一時状態を一括リセットする。
    fn reset_transient_state(&mut self) {
        self.density_session = None;
        self.export_session = EditSession::default();
        self.density_drag = None;
        self.stroke_snapshot = None;
        self.stroke_changed = false;
        self.last_paint_pos = None;
        self.shape_start = None;
        self.selection.clear();
        self.select_drag = None;
        self.fillet_drag = None;
        self.fillet_doc_snapshot = None;
        self.guide_drag = None;
    }

    fn restore_snapshot(&mut self, snapshot: Document) {
        self.doc = snapshot;
        self.cache.ensure_up_to_date(&self.doc);
        self.reset_transient_state();
        self.selection_grid = self.doc.grid.clone();
        self.mark_dirty();
    }

    fn undo(&mut self) {
        if let Some(prev) = self.history.undo(self.doc.clone()) {
            self.restore_snapshot(prev);
            self.status_message = Some("元に戻しました".to_string());
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.history.redo(self.doc.clone()) {
            self.restore_snapshot(next);
            self.status_message = Some("やり直しました".to_string());
        }
    }

    /// 密度変更を適用し、塗りを新しいグリッドへ幾何的に写し替える。
    /// `continuing` が true の間（スライダーのドラッグ中）は最初の状態を基準に写し直すため、
    /// 往復しても絵が劣化せず、Undo も 1 回分にまとまる。
    fn apply_density_change(&mut self, prev: Document, continuing: bool) {
        let base = match self.density_session.take() {
            Some(base) if continuing => base,
            _ => {
                self.history.push(prev.clone());
                prev
            }
        };
        self.cache.ensure_up_to_date(&self.doc);
        if base.grid == self.doc.grid {
            self.doc.fills = base.fills.clone();
            for (layer, base_layer) in self.doc.layers.iter_mut().zip(base.layers.iter()) {
                layer.fills = base_layer.fills.clone();
            }
        } else {
            // 全レイヤーを新しい密度へ写し替える
            let base_cells = base.generate_cells();
            self.doc
                .remap_layers_from(&base, &base_cells, &self.cache.cells);
        }
        self.density_session = Some(base);
        self.mark_dirty();
    }

    /// グリッド種別の切替を適用する（設定により全レイヤーの絵を新しい種別へ写す）。
    fn apply_grid_type_change(&mut self, prev: Document) {
        let old_cells = self.cache.cells.clone();
        self.cache.ensure_up_to_date(&self.doc);
        if self.carry_over_on_grid_switch {
            if self
                .doc
                .remap_layers_keep_source(&old_cells, &self.cache.cells)
            {
                self.status_message = Some(format!(
                    "{} へ全レイヤーの絵を写しました",
                    i18n::grid_type_label(self.doc.grid.grid_type)
                ));
            }
        } else {
            self.doc.corner_overrides.clear();
        }
        self.history.push(prev);
        self.density_session = None;
    }

    fn clear_current_grid(&mut self) {
        let prev = self.doc.clone();
        self.doc.clear_current_grid_fills();
        self.doc.corner_overrides.clear();
        if self.doc.fills != prev.fills || self.doc.corner_overrides != prev.corner_overrides {
            self.history.push(prev);
            self.mark_dirty();
            self.status_message = Some("現在のグリッドの塗りを消去しました".to_string());
        }
    }

    /// 作図ガイドの変更後に交差セルを再構築し、既存の塗りを新しい分割領域へ自動で引き継ぐ。
    fn apply_guide_change(&mut self, prev: Document, message: String) {
        let old_cells = self.cache.cells.clone();
        self.cache.ensure_up_to_date(&self.doc);
        self.doc
            .remap_layers_from(&prev, &old_cells, &self.cache.cells);
        self.history.push(prev);
        self.density_session = None;
        self.selection.clear();
        self.select_drag = None;
        self.mark_dirty();
        self.status_message = Some(message);
    }

    /// AI の返答などからレシピを読み、文書に適用する。成功時は結果の説明を返す。
    ///
    /// `replace` なら白紙の文書から作る。どちらの場合も 1 回の「元に戻す」で取り消せる。
    fn apply_recipe_text(&mut self, text: &str, replace: bool) -> Result<String, String> {
        let recipe = Recipe::from_ai_text(text)?;
        let prev = self.doc.clone();
        let mut doc = if replace {
            Document::default()
        } else {
            prev.clone()
        };
        let report = apply_recipe(&mut doc, &recipe);
        let mut message = report_text(&report);
        if doc == prev {
            message.push_str("図は変わりませんでした。");
            return Ok(message);
        }
        self.history.push(prev);
        self.doc = doc;
        self.cache.ensure_up_to_date(&self.doc);
        self.density_session = None;
        self.selection.clear();
        self.select_drag = None;
        self.mark_dirty();
        self.status_message = Some("レシピを適用しました（元に戻すで取り消せます）".to_string());
        Ok(message)
    }

    fn handle_recipe_action(&mut self, action: RecipeAction, ctx: &egui::Context) {
        match action {
            RecipeAction::Apply => {
                let text = self.recipe_window.text.clone();
                let replace = self.recipe_window.replace;
                self.recipe_window.result = Some(match self.apply_recipe_text(&text, replace) {
                    Ok(msg) => (true, msg),
                    Err(e) => (false, e),
                });
            }
            RecipeAction::LoadFile => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("レシピ", &["json", "txt", "md"])
                    .pick_file()
                {
                    match std::fs::read_to_string(&path) {
                        Ok(text) => {
                            self.recipe_window.text = text;
                            self.recipe_window.result = None;
                        }
                        Err(e) => {
                            self.recipe_window.result =
                                Some((false, format!("{} を読めません: {e}", path.display())));
                        }
                    }
                }
            }
            RecipeAction::CopyPrompt => {
                ctx.copy_text(CHAT_PROMPT.to_string());
                self.status_message =
                    Some("AI 用の説明書をコピーしました。チャットに貼り付けてください".to_string());
            }
            RecipeAction::CopyCurrent => {
                let text = format!(
                    "今の図の説明です。これを元に修正したレシピ全体を出してください。\n\n{}",
                    summary_text(&self.doc, 0)
                );
                ctx.copy_text(text);
                self.status_message = Some("今の図の説明をコピーしました".to_string());
            }
        }
    }

    fn current_palette_colors(&self) -> Vec<String> {
        if self.palette_preset_idx < PALETTE_PRESETS.len() {
            PALETTE_PRESETS[self.palette_preset_idx]
                .colors
                .iter()
                .map(|s| (*s).to_string())
                .collect()
        } else {
            let ci = self.palette_preset_idx - PALETTE_PRESETS.len();
            self.settings
                .custom_palettes
                .get(ci)
                .map(|p| p.colors.clone())
                .unwrap_or_else(|| {
                    PALETTE_PRESETS[0]
                        .colors
                        .iter()
                        .map(|s| (*s).to_string())
                        .collect()
                })
        }
    }

    fn select_palette_index(&mut self, index: usize) {
        let colors = self.current_palette_colors();
        if let Some(hex) = colors.get(index)
            && let Some([r, g, b, _]) = parse_hex_color(hex)
        {
            self.active_color_rgb = [r, g, b];
            if self.tool == PaintTool::Eraser {
                self.tool = PaintTool::Brush;
            }
        }
    }

    fn cycle_symmetry(&mut self) {
        self.history.push(self.doc.clone());
        let all = Symmetry::ALL;
        let idx = all
            .iter()
            .position(|&s| s == self.doc.symmetry)
            .unwrap_or(0);
        self.doc.symmetry = all[(idx + 1) % all.len()];
        self.mark_dirty();
        self.status_message = Some(format!(
            "対称モード: {}",
            i18n::symmetry_label(self.doc.symmetry)
        ));
    }

    fn cycle_background(&mut self) {
        self.history.push(self.doc.clone());
        let all = Background::ALL;
        let idx = all
            .iter()
            .position(|&b| b == self.doc.background)
            .unwrap_or(0);
        self.doc.background = all[(idx + 1) % all.len()];
        self.mark_dirty();
        self.status_message = Some(format!(
            "背景: {}",
            i18n::background_label(self.doc.background)
        ));
    }

    fn adjust_density(&mut self, delta: i32) {
        let next = (self.doc.grid.density as i32 + delta).clamp(
            GridParams::MIN_DENSITY as i32,
            self.doc.grid.max_density() as i32,
        ) as u32;
        if next != self.doc.grid.density {
            let prev = self.doc.clone();
            self.doc.grid.density = next;
            self.apply_density_change(prev, false);
            self.status_message = Some(format!("密度: {next}"));
        }
    }

    /// 今のツールが消しゴムなら消しゴムの、それ以外ならペンの太さを増減する。
    fn adjust_brush_size(&mut self, delta: i32) {
        let eraser = self.tool == PaintTool::Eraser;
        let current = if eraser {
            self.settings.eraser_size()
        } else {
            self.settings.brush_size()
        };
        let next = (current as i32 + delta).clamp(0, u8::MAX as i32) as u8;
        self.set_tool_size(eraser, next);
    }

    fn set_tool_size(&mut self, eraser: bool, size: u8) {
        if self.settings.set_tool_size(eraser, size) {
            self.settings.save();
        }
        let (label, size) = if eraser {
            ("消しゴム", self.settings.eraser_size())
        } else {
            ("ペン", self.settings.brush_size())
        };
        self.status_message = Some(format!("{label}の太さ: {size}"));
    }

    fn request_action(&mut self, action: PendingAction, ctx: &egui::Context) {
        if self.dirty {
            self.pending_action = Some(action);
        } else {
            self.execute_action(action, ctx);
        }
    }

    fn execute_action(&mut self, action: PendingAction, ctx: &egui::Context) {
        match action {
            PendingAction::NewDocument => {
                self.doc = Document::default();
                self.doc_rev = self.doc_rev.wrapping_add(1);
                self.cache.ensure_up_to_date(&self.doc);
                self.history.clear();
                self.reset_transient_state();
                self.selection_grid = self.doc.grid.clone();
                self.view.reset();
                self.current_path = None;
                self.external_change = None;
                self.last_file_mtime = None;
                self.dirty = false;
                self.flush_autosave_now();
                self.status_message = Some("新規ドキュメントを作成しました".to_string());
            }
            PendingAction::LoadSample => {
                self.doc = sample_document();
                self.doc_rev = self.doc_rev.wrapping_add(1);
                self.cache.ensure_up_to_date(&self.doc);
                self.history.clear();
                self.reset_transient_state();
                self.selection_grid = self.doc.grid.clone();
                self.view.reset();
                self.current_path = None;
                self.external_change = None;
                self.last_file_mtime = None;
                self.dirty = false;
                self.flush_autosave_now();
                self.status_message = Some("サンプルマークを読み込みました".to_string());
            }
            PendingAction::OpenDocument => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Grid-Mon ドキュメント", &["json"])
                    .pick_file()
                {
                    self.open_path(path);
                }
            }
            PendingAction::OpenPath(path) => {
                self.open_path(path);
            }
            PendingAction::CloseApp => {
                self.flush_autosave_now();
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        match Document::load_from_file(&path) {
            Ok(loaded) => {
                self.doc = loaded;
                self.doc_rev = self.doc_rev.wrapping_add(1);
                self.cache.ensure_up_to_date(&self.doc);
                self.history.clear();
                self.reset_transient_state();
                self.selection_grid = self.doc.grid.clone();
                self.view.reset();
                self.current_path = Some(path.clone());
                self.external_change = None;
                self.last_file_mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                self.dirty = false;
                self.flush_autosave_now();
                self.settings.push_recent_file(&path);
                self.settings.save();
                self.status_message = Some(format!(
                    "読み込みました: {}",
                    path.file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("document.json")
                ));
            }
            Err(err) => {
                if !path.exists() {
                    self.settings.remove_recent_file(&path);
                    self.settings.save();
                }
                self.status_message = Some(format!("読込エラー: {err}"));
            }
        }
    }

    // ---- 範囲選択の操作 ----

    fn apply_selection_transform(&mut self, transform: SelectionTransform) {
        if self.selection.is_empty() {
            return;
        }
        let (fills, selection) = transform_selection(
            &self.cache.cells,
            &self.cache.spatial,
            &self.doc.fills,
            &self.selection,
            transform,
            false,
        );
        if fills != self.doc.fills {
            self.history.push(self.doc.clone());
            self.doc.fills = fills;
            self.mark_dirty();
        }
        self.selection = selection;
    }

    fn nudge_selection(&mut self, dx: f64, dy: f64) {
        let step = typical_cell_size(&self.cache.cells);
        self.apply_selection_transform(SelectionTransform::Translate(dx * step, dy * step));
    }

    fn delete_selection(&mut self) {
        let prev = self.doc.clone();
        if erase_selection(&self.cache.cells, &mut self.doc.fills, &self.selection) {
            self.history.push(prev);
            self.mark_dirty();
            self.status_message = Some("選択範囲を削除しました".to_string());
        }
    }

    fn select_all(&mut self) {
        self.selection = (0..self.cache.cells.len()).collect();
        self.tool = PaintTool::Select;
    }

    fn copy_selection(&mut self, cut: bool) {
        if self.selection.is_empty() {
            return;
        }
        self.clipboard = copy_selection(&self.cache.cells, &self.doc.fills, &self.selection);
        if cut {
            self.delete_selection();
            self.status_message = Some("選択範囲を切り取りました".to_string());
        } else {
            self.status_message = Some(format!(
                "{} セルをコピーしました",
                self.clipboard.colored.len()
            ));
        }
    }

    fn paste(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        let (fills, selection) = paste_clipboard(
            &self.cache.cells,
            &self.cache.spatial,
            &self.doc.fills,
            &self.clipboard,
        );
        if fills != self.doc.fills {
            self.history.push(self.doc.clone());
            self.doc.fills = fills;
            self.mark_dirty();
        }
        self.selection = selection;
        self.tool = PaintTool::Select;
        self.status_message =
            Some("同じ位置に貼り付けました（ドラッグで移動できます）".to_string());
    }

    /// レイヤー操作を Undo 可能な形で適用する。
    fn apply_layer_op(&mut self, op: impl FnOnce(&mut Document) -> bool, message: &str) {
        let prev = self.doc.clone();
        if op(&mut self.doc) {
            self.history.push(prev);
            self.density_session = None;
            // 選択範囲は編集中のレイヤーに対する操作なので、切り替え後も位置はそのまま使える
            self.mark_dirty();
            self.status_message = Some(message.to_string());
        }
    }

    fn apply_color_variation(&mut self, variation: ColorVariation) {
        let fills = apply_variation(&self.doc.fills, &self.cache.cells, variation);
        if fills != self.doc.fills {
            self.history.push(self.doc.clone());
            self.doc.fills = fills;
            self.mark_dirty();
            self.status_message = Some("配色バリエーションを適用しました".to_string());
        }
    }

    fn load_underlay_path(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        match Underlay::load(ctx, path) {
            Ok(u) => {
                self.status_message = Some(format!("下絵を読み込みました: {}", u.name));
                self.underlay = Some(u);
            }
            Err(err) => self.status_message = Some(format!("下絵の読込エラー: {err}")),
        }
    }

    fn load_underlay(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("画像", &["png", "jpg", "jpeg", "webp", "bmp"])
            .pick_file()
        else {
            return;
        };
        self.load_underlay_path(ctx, &path);
    }

    fn paste_underlay_from_clipboard(&mut self, ctx: &egui::Context) {
        let result = arboard::Clipboard::new()
            .map_err(|e| format!("クリップボードを開けませんでした: {e}"))
            .and_then(|mut cb| {
                cb.get_image()
                    .map_err(|_| "クリップボードに画像がありません".to_string())
            })
            .and_then(|img| {
                let w = img.width as u32;
                let h = img.height as u32;
                Underlay::from_rgba(ctx, img.bytes.into_owned(), w, h, "クリップボード画像")
            });
        match result {
            Ok(u) => {
                self.status_message = Some(format!(
                    "クリップボードの画像を下絵に貼り付けました ({}×{})",
                    u.width, u.height
                ));
                self.underlay = Some(u);
            }
            Err(err) => {
                self.status_message = Some(err);
            }
        }
    }

    /// 下絵画像を現在のグリッドへ自動トレース（Undo 可）。
    fn trace_underlay_to_grid(&mut self, max_colors: usize, ignore_white: bool, use_palette: bool) {
        let Some(u) = self.underlay.as_ref() else {
            return;
        };
        let palette = if use_palette {
            let cols: Vec<[u8; 3]> = self
                .current_palette_colors()
                .iter()
                .filter_map(|h| parse_hex_color(h).map(|[r, g, b, _]| [r, g, b]))
                .collect();
            (!cols.is_empty()).then_some(cols)
        } else {
            None
        };
        let opts = TraceOptions {
            max_colors,
            alpha_threshold: 128,
            ignore_white_bg: ignore_white,
            palette,
            scale: u.scale as f64,
            offset_x: u.offset_x as f64,
            offset_y: u.offset_y as f64,
        };
        let traced = trace_rgba_to_fills(
            &u.rgba,
            u.width,
            u.height,
            &self.cache.cells,
            &self.doc.fills,
            &opts,
        );
        if traced != self.doc.fills {
            self.history.push(self.doc.clone());
            self.doc.fills = traced;
            self.mark_dirty();
            self.status_message =
                Some("下絵を現在のグリッドへ自動トレースしました（元に戻す可）".to_string());
        } else {
            self.status_message = Some("トレース対象となる色が見つかりませんでした".to_string());
        }
    }

    /// 開いているファイルが外部（CLI・MCP など）で書き換えられていたら自動再読み込みする。
    fn check_file_reload(&mut self, ctx: &egui::Context) {
        if !self.watch_current_file {
            return;
        }
        let Some(path) = self.current_path.clone() else {
            return;
        };
        ctx.request_repaint_after(Duration::from_millis(500));
        if self.last_watch_check.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.last_watch_check = Instant::now();

        let Ok(mtime) = std::fs::metadata(&path).and_then(|m| m.modified()) else {
            return;
        };
        if self.last_file_mtime == Some(mtime) {
            return;
        }
        // 描いている最中・ドラッグ操作中は読み込まない（次の確認で改めて検出する）
        if self.stroke_snapshot.is_some()
            || self.shape_start.is_some()
            || self.select_drag.is_some()
            || self.fillet_drag.is_some()
            || self.guide_drag.is_some()
            || self.density_drag.is_some()
        {
            return;
        }
        let Ok(loaded) = Document::load_from_file(&path) else {
            // 書き込み途中などで読めないときは、次の確認で読み直す
            return;
        };
        self.last_file_mtime = Some(mtime);
        if loaded == self.doc {
            self.external_change = None;
            return;
        }
        if self.dirty {
            // 未保存の編集を黙って置き換えないよう、確認ダイアログに回す
            self.external_change = Some(loaded);
            self.status_message =
                Some("外部でファイルが更新されました（未保存の編集があります）".to_string());
        } else {
            self.apply_external_change(loaded);
        }
    }

    /// 外部で更新された内容を、元に戻せる形で取り込む。
    fn apply_external_change(&mut self, loaded: Document) {
        let prev = std::mem::replace(&mut self.doc, loaded);
        self.doc_rev = self.doc_rev.wrapping_add(1);
        self.history.push(prev);
        self.cache.ensure_up_to_date(&self.doc);
        self.density_session = None;
        self.selection.clear();
        self.select_drag = None;
        self.dirty = false;
        self.external_change = None;
        self.flush_autosave_now();
        self.status_message =
            Some("外部で更新されたファイルを再読み込みしました（元に戻す可）".to_string());
    }

    fn show_external_change_dialog(&mut self, ctx: &egui::Context) {
        if self.external_change.is_none() || self.pending_action.is_some() {
            return;
        }
        egui::Window::new(i18n::DIALOG_EXTERNAL_TITLE)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(i18n::DIALOG_EXTERNAL_BODY);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(i18n::BTN_EXTERNAL_LOAD).clicked()
                        && let Some(loaded) = self.external_change.take()
                    {
                        self.apply_external_change(loaded);
                    }
                    if ui.button(i18n::BTN_EXTERNAL_KEEP).clicked() {
                        self.external_change = None;
                        self.status_message = Some(
                            "今の編集を残しました（保存するとファイルを上書きします）".to_string(),
                        );
                    }
                });
            });
    }

    /// ウィンドウへドラッグ＆ドロップされたファイル（JSON・レシピ・画像）を処理する。
    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let (dropped, hovering, shift) = ctx.input(|i| {
            (
                i.raw.dropped_files.clone(),
                !i.raw.hovered_files.is_empty(),
                i.modifiers.shift,
            )
        });

        if hovering {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop_overlay"),
            ));
            let rect = ctx.content_rect();
            painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(150));
            let replace_mode = if shift {
                !self.recipe_window.replace
            } else {
                self.recipe_window.replace
            };
            let recipe_hint = if replace_mode {
                "レシピは白紙から適用（Shift で描き足し）"
            } else {
                "レシピは今の図に描き足し（Shift で白紙から適用）"
            };
            painter.text(
                rect.center() - egui::vec2(0.0, 14.0),
                egui::Align2::CENTER_CENTER,
                "ここにドロップして開く（JSON / AIレシピ / 下絵画像）",
                egui::FontId::proportional(20.0),
                egui::Color32::WHITE,
            );
            painter.text(
                rect.center() + egui::vec2(0.0, 16.0),
                egui::Align2::CENTER_CENTER,
                recipe_hint,
                egui::FontId::proportional(13.0),
                egui::Color32::from_gray(215),
            );
        }

        for file in dropped {
            let path = file.path().to_path_buf();
            if path.as_os_str().is_empty() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            match ext.as_str() {
                "png" | "jpg" | "jpeg" | "webp" | "bmp" => {
                    self.load_underlay_path(ctx, &path);
                }
                "json" | "txt" | "md" => {
                    if let Ok(text) = std::fs::read_to_string(&path) {
                        // JSON に "ops" が含まれていれば AI レシピ、そうでなければ文書として開く
                        let is_recipe = serde_json::from_str::<serde_json::Value>(&text)
                            .ok()
                            .is_some_and(|v| v.is_array() || v.get("ops").is_some());
                        if is_recipe {
                            let replace = if shift {
                                !self.recipe_window.replace
                            } else {
                                self.recipe_window.replace
                            };
                            match self.apply_recipe_text(&text, replace) {
                                Ok(_) => {
                                    let mode = if replace {
                                        "白紙から適用"
                                    } else {
                                        "今の図に描き足し"
                                    };
                                    self.status_message = Some(format!(
                                        "ドロップされたレシピを{mode}しました: {}",
                                        path.file_name()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("recipe.json")
                                    ));
                                }
                                Err(e) => {
                                    self.status_message = Some(format!("レシピ適用エラー: {e}"));
                                }
                            }
                        } else {
                            self.request_action(PendingAction::OpenPath(path), ctx);
                        }
                    }
                }
                _ => {
                    self.status_message = Some(format!("未対応のファイル形式です: .{ext}"));
                }
            }
        }
    }

    fn save_current_snapshot(&mut self) {
        if self.snapshots.len() >= MAX_SNAPSHOTS {
            self.status_message = Some(format!(
                "スナップショットは最大 {} 件までです（不要な案を削除してください）",
                MAX_SNAPSHOTS
            ));
            return;
        }
        let name = format!("案 {}", self.snapshots.len() + 1);
        self.snapshots
            .push(Snapshot::new(name.clone(), self.doc.clone()));
        self.status_message = Some(format!("スナップショットを保存しました: {name}"));
    }

    fn save_custom_palette(&mut self, name: String) {
        let used = self.doc.used_colors_in_grid(&self.cache.cells);
        let mut colors: Vec<String> = used.into_iter().map(|(hex, _)| hex).collect();
        if colors.is_empty() {
            colors = self
                .settings
                .recent_colors
                .iter()
                .map(|&rgb| format_hex_color(rgb))
                .collect();
        }
        if colors.is_empty() {
            colors.push(format_hex_color(self.active_color_rgb));
        }
        colors.truncate(10);
        let ci = self.settings.save_custom_palette(name, colors);
        self.settings.save();
        self.palette_preset_idx = PALETTE_PRESETS.len() + ci;
        self.custom_palette_name.clear();
        let saved_name = self
            .settings
            .custom_palettes
            .get(ci)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        self.status_message = Some(format!("カスタムパレットを保存しました: {saved_name}"));
    }

    fn save_document(&mut self, save_as: bool) -> bool {
        let target_path = if !save_as && self.current_path.is_some() {
            self.current_path.clone()
        } else {
            rfd::FileDialog::new()
                .add_filter("Grid-Mon ドキュメント", &["json"])
                .set_file_name("logo.json")
                .save_file()
        };

        let Some(path) = target_path else {
            return false;
        };

        match self.doc.save_to_file(&path) {
            Ok(()) => {
                self.current_path = Some(path.clone());
                self.last_file_mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                self.dirty = false;
                self.external_change = None;
                self.flush_autosave_now();
                self.settings.push_recent_file(&path);
                self.settings.save();
                self.status_message = Some(format!(
                    "保存しました: {}",
                    path.file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("logo.json")
                ));
                true
            }
            Err(err) => {
                self.status_message = Some(format!("保存エラー: {err}"));
                false
            }
        }
    }

    fn export_svg(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("SVG 画像", &["svg"])
            .set_file_name("logo.svg")
            .save_file()
        {
            let opts: SvgExportOptions = self.doc.export;
            match export_svg_to_file_with_options(&self.doc, &self.cache.cells, opts, &path) {
                Ok(()) => {
                    self.status_message = Some(format!(
                        "SVG を書き出しました: {}",
                        path.file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("logo.svg")
                    ));
                }
                Err(err) => {
                    self.status_message = Some(format!("SVG 書き出しエラー: {err}"));
                }
            }
        }
    }

    fn copy_svg_to_clipboard(&mut self, ctx: &egui::Context) {
        let opts: SvgExportOptions = self.doc.export;
        let svg = render_svg_from_cells_with_options(&self.doc, &self.cache.cells, opts);
        ctx.copy_text(svg);
        self.status_message = Some("SVG をクリップボードへコピーしました".to_string());
    }

    /// PNG 画像（書き出し設定・大きさは PNG 書き出しと同じ）をクリップボードへコピーする。
    fn copy_png_to_clipboard(&mut self, ctx: &egui::Context) {
        let result = render_png_bytes_with_options(
            &self.doc,
            &self.cache.cells,
            self.png_size,
            &self.doc.export,
        )
        .and_then(|bytes| {
            image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
                .map_err(|e| e.to_string())
        });
        match result {
            Ok(img) => {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()));
                self.status_message = Some(format!(
                    "PNG ({0}×{0}) をクリップボードへコピーしました",
                    self.png_size
                ));
            }
            Err(err) => {
                self.status_message = Some(format!("PNG コピーエラー: {err}"));
            }
        }
    }

    /// 保存ファイルと同じ JSON をクリップボードへコピーする。
    fn copy_json_to_clipboard(&mut self, ctx: &egui::Context) {
        match self.doc.to_json_pretty() {
            Ok(json) => {
                ctx.copy_text(json);
                self.status_message =
                    Some("保存データ（JSON）をクリップボードへコピーしました".to_string());
            }
            Err(err) => {
                self.status_message = Some(format!("JSON コピーエラー: {err}"));
            }
        }
    }

    fn export_png(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG 画像", &["png"])
            .set_file_name("logo.png")
            .save_file()
        {
            match export_png_to_file_with_options(
                &self.doc,
                &self.cache.cells,
                self.png_size,
                &self.doc.export,
                &path,
            ) {
                Ok(()) => {
                    self.status_message = Some(format!(
                        "PNG ({0}×{0}) を書き出しました: {1}",
                        self.png_size,
                        path.file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("logo.png")
                    ));
                }
                Err(err) => {
                    self.status_message = Some(format!("PNG 書き出しエラー: {err}"));
                }
            }
        }
    }

    fn export_favicon(&mut self) {
        let Some(dir) = rfd::FileDialog::new()
            .set_title("favicon セットの書き出し先フォルダ")
            .pick_folder()
        else {
            return;
        };
        match export_favicon_set(&self.doc, &self.cache.cells, &self.doc.export, &dir) {
            Ok(files) => {
                self.status_message = Some(format!(
                    "favicon セット（{} ファイル）を書き出しました",
                    files.len()
                ));
            }
            Err(err) => {
                self.status_message = Some(format!("favicon 書き出しエラー: {err}"));
            }
        }
    }

    fn export_kit(&mut self) {
        let Some(dir) = rfd::FileDialog::new()
            .set_title("バリエーション一式の書き出し先フォルダ")
            .pick_folder()
        else {
            return;
        };
        match gridmark_core::export_kit::export_logo_kit(
            &self.doc,
            &self.cache.cells,
            &self.doc.export,
            self.png_size,
            &dir,
        ) {
            Ok(files) => {
                self.status_message = Some(format!(
                    "バリエーション一式（{} ファイル、PNG は {}px）を書き出しました",
                    files.len(),
                    self.png_size
                ));
            }
            Err(err) => {
                self.status_message = Some(format!("バリエーション一式の書き出しエラー: {err}"));
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // ヘルプウィンドウを Esc で閉じる
        if self.show_shortcuts_help && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_shortcuts_help = false;
            return;
        }

        if ctx.egui_wants_keyboard_input() || self.pending_action.is_some() {
            return;
        }

        let mut act_undo = false;
        let mut act_redo = false;
        let mut act_new = false;
        let mut act_open = false;
        let mut act_save = false;
        let mut act_save_as = false;
        let mut act_export_svg = false;
        let mut act_copy_svg = false;
        let mut act_brush = false;
        let mut act_toggle_eraser = false;
        let mut act_bucket = false;
        let mut act_shape_tool: Option<PaintTool> = None;
        let mut act_toggle_grid = false;
        let mut act_cycle_sym = false;
        let mut act_cycle_bg = false;
        let mut act_density_delta: i32 = 0;
        let mut act_reset_view = false;
        let mut act_zoom_factor: Option<f32> = None;
        let mut act_palette_idx: Option<usize> = None;
        let mut act_toggle_help = false;
        let mut act_select_tool = false;
        let mut act_sel_transform: Option<SelectionTransform> = None;
        let mut act_sel_delete = false;
        let mut act_sel_clear = false;
        let mut act_sel_all = false;
        let mut act_copy = false;
        let mut act_cut = false;
        let mut act_paste = false;
        let mut act_nudge: Option<(f64, f64)> = None;
        let mut act_brush_size_delta: i32 = 0;
        let mut act_fillet_tool = false;
        let mut act_guide_tool = false;
        let mut act_toggle_fillet_preview = false;
        let mut act_paste_underlay = false;
        let selection_active = !self.selection.is_empty();

        ctx.input(|i| {
            let cmd = i.modifiers.command;
            let shift = i.modifiers.shift;
            let alt = i.modifiers.alt;
            let plain = !cmd && !alt;

            // ファイル・編集系 (Ctrl / Cmd)
            if cmd && !shift && i.key_pressed(egui::Key::Z) {
                act_undo = true;
            }
            if (cmd && shift && i.key_pressed(egui::Key::Z)) || (cmd && i.key_pressed(egui::Key::Y))
            {
                act_redo = true;
            }
            // 範囲選択のクリップボード操作
            if cmd && !shift && i.key_pressed(egui::Key::A) {
                act_sel_all = true;
            }
            if cmd && !shift && i.key_pressed(egui::Key::C) {
                act_copy = true;
            }
            if cmd && !shift && i.key_pressed(egui::Key::X) {
                act_cut = true;
            }
            if cmd && !shift && i.key_pressed(egui::Key::V) {
                act_paste = true;
            }
            if plain && selection_active {
                if i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace) {
                    act_sel_delete = true;
                }
                if i.key_pressed(egui::Key::Escape) {
                    act_sel_clear = true;
                }
                if i.key_pressed(egui::Key::H) {
                    act_sel_transform = Some(SelectionTransform::FlipHorizontal);
                }
                if i.key_pressed(egui::Key::V) {
                    act_sel_transform = Some(SelectionTransform::FlipVertical);
                }
                if i.key_pressed(egui::Key::T) {
                    act_sel_transform = Some(if shift {
                        SelectionTransform::RotateCcw
                    } else {
                        SelectionTransform::RotateCw
                    });
                }
                for (key, d) in [
                    (egui::Key::ArrowLeft, (-1.0, 0.0)),
                    (egui::Key::ArrowRight, (1.0, 0.0)),
                    (egui::Key::ArrowUp, (0.0, -1.0)),
                    (egui::Key::ArrowDown, (0.0, 1.0)),
                ] {
                    if i.key_pressed(key) {
                        act_nudge = Some(d);
                    }
                }
            }
            if cmd && !shift && i.key_pressed(egui::Key::N) {
                act_new = true;
            }
            if cmd && !shift && i.key_pressed(egui::Key::O) {
                act_open = true;
            }
            if cmd && !shift && i.key_pressed(egui::Key::S) {
                act_save = true;
            }
            if cmd && shift && i.key_pressed(egui::Key::S) {
                act_save_as = true;
            }
            if cmd && !shift && i.key_pressed(egui::Key::E) {
                act_export_svg = true;
            }
            if cmd && shift && i.key_pressed(egui::Key::C) {
                act_copy_svg = true;
            }
            if cmd && shift && i.key_pressed(egui::Key::V) {
                act_paste_underlay = true;
            }
            if cmd && i.key_pressed(egui::Key::Num0) {
                act_reset_view = true;
            }

            // ズーム (+/-)
            if i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals) {
                act_zoom_factor = Some(1.25);
            }
            if i.key_pressed(egui::Key::Minus) {
                act_zoom_factor = Some(0.8);
            }

            // ヘルプ (F1 または ?)
            if i.key_pressed(egui::Key::F1) || (plain && i.key_pressed(egui::Key::Questionmark)) {
                act_toggle_help = true;
            }

            // 単体キー操作
            if plain && !shift {
                if i.key_pressed(egui::Key::B) {
                    act_brush = true;
                }
                if i.key_pressed(egui::Key::E) {
                    act_toggle_eraser = true;
                }
                if i.key_pressed(egui::Key::F) {
                    act_bucket = true;
                }
                if i.key_pressed(egui::Key::L) {
                    act_shape_tool = Some(PaintTool::Line);
                }
                if i.key_pressed(egui::Key::U) {
                    act_shape_tool = Some(PaintTool::Rect);
                }
                if i.key_pressed(egui::Key::O) {
                    act_shape_tool = Some(PaintTool::Ellipse);
                }
                if i.key_pressed(egui::Key::M) {
                    act_select_tool = true;
                }
                if i.key_pressed(egui::Key::C) {
                    act_fillet_tool = true;
                }
                if i.key_pressed(egui::Key::D) {
                    act_guide_tool = true;
                }
                if i.key_pressed(egui::Key::K) {
                    act_toggle_fillet_preview = true;
                }
                if i.key_pressed(egui::Key::G) {
                    act_toggle_grid = true;
                }
                if i.key_pressed(egui::Key::S) {
                    act_cycle_sym = true;
                }
                if i.key_pressed(egui::Key::Tab) {
                    act_cycle_bg = true;
                }
                if i.key_pressed(egui::Key::R) {
                    act_reset_view = true;
                }
                if i.key_pressed(egui::Key::OpenBracket) {
                    act_density_delta -= 1;
                }
                if i.key_pressed(egui::Key::CloseBracket) {
                    act_density_delta += 1;
                }
                if i.key_pressed(egui::Key::Comma) {
                    act_brush_size_delta -= 1;
                }
                if i.key_pressed(egui::Key::Period) {
                    act_brush_size_delta += 1;
                }

                // パレット 1..9, 0
                let num_keys = [
                    (egui::Key::Num1, 0),
                    (egui::Key::Num2, 1),
                    (egui::Key::Num3, 2),
                    (egui::Key::Num4, 3),
                    (egui::Key::Num5, 4),
                    (egui::Key::Num6, 5),
                    (egui::Key::Num7, 6),
                    (egui::Key::Num8, 7),
                    (egui::Key::Num9, 8),
                    (egui::Key::Num0, 9),
                ];
                for (key, idx) in num_keys {
                    if i.key_pressed(key) {
                        act_palette_idx = Some(idx);
                    }
                }
            }
        });

        if act_toggle_help {
            self.show_shortcuts_help = !self.show_shortcuts_help;
        }
        if act_undo {
            self.undo();
        }
        if act_redo {
            self.redo();
        }
        if act_new {
            self.request_action(PendingAction::NewDocument, ctx);
        }
        if act_open {
            self.request_action(PendingAction::OpenDocument, ctx);
        }
        if act_save {
            self.save_document(false);
        }
        if act_save_as {
            self.save_document(true);
        }
        if act_export_svg {
            self.export_svg();
        }
        if act_copy_svg {
            self.copy_svg_to_clipboard(ctx);
        }
        if act_paste_underlay {
            self.paste_underlay_from_clipboard(ctx);
        }
        if act_brush {
            self.tool = PaintTool::Brush;
        }
        if act_toggle_eraser {
            self.tool = if self.tool == PaintTool::Eraser {
                PaintTool::Brush
            } else {
                PaintTool::Eraser
            };
        }
        if act_bucket {
            self.tool = PaintTool::Bucket;
        }
        if let Some(tool) = act_shape_tool {
            self.tool = tool;
        }
        if act_toggle_grid {
            self.show_grid_lines = !self.show_grid_lines;
        }
        if act_fillet_tool {
            self.tool = PaintTool::Fillet;
        }
        if act_guide_tool {
            self.tool = PaintTool::Guide;
        }
        if act_toggle_fillet_preview {
            self.show_fillet_preview = !self.show_fillet_preview;
        }
        if act_cycle_sym {
            self.cycle_symmetry();
        }
        if act_cycle_bg {
            self.cycle_background();
        }
        if act_density_delta != 0 {
            self.adjust_density(act_density_delta);
        }
        if act_brush_size_delta != 0 {
            self.adjust_brush_size(act_brush_size_delta);
        }
        if act_reset_view {
            self.view.reset();
        }
        if let Some(factor) = act_zoom_factor {
            self.view.zoom_by(factor);
        }
        if let Some(idx) = act_palette_idx {
            self.select_palette_index(idx);
        }
        if act_select_tool {
            self.tool = PaintTool::Select;
        }
        if act_sel_all {
            self.select_all();
        }
        if act_copy {
            self.copy_selection(false);
        }
        if act_cut {
            self.copy_selection(true);
        }
        if act_paste {
            self.paste();
        }
        if act_sel_delete {
            self.delete_selection();
        }
        if act_sel_clear {
            self.selection.clear();
        }
        if let Some(tf) = act_sel_transform {
            self.apply_selection_transform(tf);
        }
        if let Some((dx, dy)) = act_nudge {
            self.nudge_selection(dx, dy);
        }
    }

    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.dirty && !self.allow_close {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending_action = Some(PendingAction::CloseApp);
            } else {
                self.flush_autosave_now();
            }
        }
    }

    fn show_unsaved_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending_action.clone() else {
            return;
        };

        egui::Window::new(i18n::DIALOG_UNSAVED_TITLE)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(i18n::DIALOG_UNSAVED_BODY);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(i18n::BTN_SAVE_AND_CONTINUE).clicked() && self.save_document(false)
                    {
                        self.pending_action = None;
                        self.execute_action(action.clone(), ctx);
                    }
                    if ui.button(i18n::BTN_DISCARD_AND_CONTINUE).clicked() {
                        self.dirty = false;
                        self.pending_action = None;
                        self.execute_action(action, ctx);
                    }
                    if ui.button(i18n::BTN_CANCEL).clicked() {
                        self.pending_action = None;
                    }
                });
            });
    }

    fn show_shortcuts_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_shortcuts_help {
            return;
        }

        let mut open = self.show_shortcuts_help;
        egui::Window::new(i18n::DIALOG_SHORTCUTS_TITLE)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Grid::new("shortcuts_table")
                    .striped(true)
                    .spacing([18.0, 6.0])
                    .show(ui, |ui| {
                        for &(key, desc) in i18n::SHORTCUT_ROWS {
                            ui.monospace(key);
                            ui.label(desc);
                            ui.end_row();
                        }
                    });
                ui.add_space(10.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(i18n::BTN_CLOSE).clicked() {
                        self.show_shortcuts_help = false;
                    }
                });
            });
        if !open {
            self.show_shortcuts_help = false;
        }
    }
}

impl eframe::App for GridMarkApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        self.handle_close_request(&ctx);
        self.handle_shortcuts(&ctx);
        self.maybe_flush_autosave();
        self.check_file_reload(&ctx);
        self.handle_dropped_files(&ctx);

        // タイトル更新（未保存マーク付き）
        let title = match (&self.current_path, self.dirty) {
            (Some(p), true) => format!(
                "{} - {} *",
                i18n::APP_TITLE,
                p.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("document.json")
            ),
            (Some(p), false) => format!(
                "{} - {}",
                i18n::APP_TITLE,
                p.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("document.json")
            ),
            (None, true) => format!("{} - 無題 *", i18n::APP_TITLE),
            (None, false) => i18n::APP_TITLE.to_string(),
        };
        if title != self.last_title {
            self.last_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }

        // 上部メニューバー
        egui::Panel::top("top_menu_bar").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button(i18n::MENU_FILE, |ui| {
                    if ui.button(i18n::MENU_NEW).clicked() {
                        ui.close();
                        self.request_action(PendingAction::NewDocument, &ctx);
                    }
                    if ui.button(i18n::MENU_LOAD_SAMPLE).clicked() {
                        ui.close();
                        self.request_action(PendingAction::LoadSample, &ctx);
                    }
                    if ui.button(i18n::MENU_GALLERY).clicked() {
                        ui.close();
                        self.gallery_window.open = true;
                    }
                    if ui.button(i18n::MENU_APPLY_RECIPE).clicked() {
                        ui.close();
                        self.recipe_window.open = true;
                    }
                    ui.separator();
                    if ui.button(i18n::MENU_OPEN).clicked() {
                        ui.close();
                        self.request_action(PendingAction::OpenDocument, &ctx);
                    }
                    ui.checkbox(&mut self.watch_current_file, i18n::MENU_WATCH_FILE);
                    if ui.button(i18n::MENU_SAVE).clicked() {
                        ui.close();
                        self.save_document(false);
                    }
                    if ui.button(i18n::MENU_SAVE_AS).clicked() {
                        ui.close();
                        self.save_document(true);
                    }
                    ui.separator();
                    ui.menu_button(i18n::MENU_RECENT, |ui| {
                        if self.settings.recent_files.is_empty() {
                            ui.label(i18n::MENU_RECENT_EMPTY);
                        }
                        let mut chosen = None;
                        for path in &self.settings.recent_files {
                            let name = path
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("document.json");
                            if ui
                                .button(name)
                                .on_hover_text(path.display().to_string())
                                .clicked()
                            {
                                chosen = Some(path.clone());
                            }
                        }
                        if let Some(path) = chosen {
                            ui.close();
                            self.request_action(PendingAction::OpenPath(path), &ctx);
                        }
                    });
                    ui.separator();
                    if ui.button(i18n::MENU_EXPORT_SVG).clicked() {
                        ui.close();
                        self.export_svg();
                    }
                    if ui.button(i18n::MENU_COPY_SVG).clicked() {
                        ui.close();
                        self.copy_svg_to_clipboard(&ctx);
                    }
                    if ui.button(i18n::MENU_EXPORT_PNG).clicked() {
                        ui.close();
                        self.export_png();
                    }
                    if ui.button(i18n::MENU_COPY_PNG).clicked() {
                        ui.close();
                        self.copy_png_to_clipboard(&ctx);
                    }
                    if ui.button(i18n::MENU_COPY_JSON).clicked() {
                        ui.close();
                        self.copy_json_to_clipboard(&ctx);
                    }
                    if ui.button(i18n::MENU_EXPORT_FAVICON).clicked() {
                        ui.close();
                        self.export_favicon();
                    }
                    if ui.button(i18n::MENU_EXPORT_KIT).clicked() {
                        ui.close();
                        self.export_kit();
                    }
                });

                ui.menu_button(i18n::MENU_EDIT, |ui| {
                    if ui
                        .add_enabled(self.history.can_undo(), egui::Button::new(i18n::MENU_UNDO))
                        .clicked()
                    {
                        ui.close();
                        self.undo();
                    }
                    if ui
                        .add_enabled(self.history.can_redo(), egui::Button::new(i18n::MENU_REDO))
                        .clicked()
                    {
                        ui.close();
                        self.redo();
                    }
                    ui.separator();
                    if ui.button(i18n::MENU_CLEAR_GRID).clicked() {
                        ui.close();
                        self.clear_current_grid();
                    }
                    ui.separator();
                    if ui.button(i18n::MENU_GENERATOR).clicked() {
                        ui.close();
                        self.generator_window.open = true;
                    }
                    if ui.button(i18n::MENU_SNAPSHOT_SAVE).clicked() {
                        ui.close();
                        self.save_current_snapshot();
                    }
                    if ui.button(i18n::MENU_SNAPSHOTS).clicked() {
                        ui.close();
                        self.show_snapshots = true;
                    }
                    if ui.button(i18n::MENU_PREVIEW_WINDOW).clicked() {
                        ui.close();
                        self.preview_window.open = true;
                    }
                });

                ui.menu_button(i18n::MENU_HELP, |ui| {
                    if ui.button(i18n::MENU_SHORTCUTS).clicked() {
                        ui.close();
                        self.show_shortcuts_help = true;
                    }
                });

                ui.separator();
                ui.toggle_value(&mut self.show_fillet_preview, "仕上がり表示 (K)")
                    .on_hover_text("角丸・面取り・セルの隙間をメインキャンバスへリアルタイム反映します");
                if ui
                    .button("拡大プレビュー")
                    .on_hover_text("アイコン枠・ロックアップ・仕上がりプレビューウィンドウを開きます")
                    .clicked()
                {
                    self.preview_window.open = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.small(i18n::HINT_CONTROLS);
                });
            });
        });

        // 右側操作パネル
        self.fill_cache.ensure(
            self.doc_rev,
            &self.doc,
            &self.cache.cells,
            &self.cache.meshes,
        );
        let filled_in_current = self.fill_cache.filled_in_active;
        let used_colors = self.fill_cache.used_colors.clone();

        let prev_grid = self.doc.grid.clone();
        let prev_symmetry = self.doc.symmetry;
        let prev_background = self.doc.background;
        let prev_export = self.doc.export;
        let (finish_preview_tex, finish_mask_tex) = self.export_preview_cache.textures(
            &ctx,
            self.doc_rev,
            &self.doc,
            &self.cache.cells,
            &self.doc.export,
        );

        let panel_actions = egui::Panel::right("control_panel")
            .resizable(true)
            .default_size(296.0)
            .min_size(260.0)
            .max_size(460.0)
            .show(ui, |ui| {
                let mut panel_state = PanelState {
                    doc: &mut self.doc,
                    density_drag: &mut self.density_drag,
                    layer_filled_counts: &self.fill_cache.layer_filled_counts,
                    active_color_rgb: &mut self.active_color_rgb,
                    palette_preset_idx: &mut self.palette_preset_idx,
                    custom_palettes: &self.settings.custom_palettes,
                    custom_palette_name: &mut self.custom_palette_name,
                    tool: &mut self.tool,
                    guide_kind: &mut self.guide_kind,
                    guide_snap: &mut self.guide_snap,
                    guide_symmetry: &mut self.guide_symmetry,
                    show_grid_lines: &mut self.show_grid_lines,
                    show_fillet_preview: &mut self.show_fillet_preview,
                    recent_colors: &self.settings.recent_colors,
                    brush_size: self.settings.brush_size(),
                    eraser_size: self.settings.eraser_size(),
                    selection_len: self.selection.len(),
                    underlay: self.underlay.as_mut(),
                    trace_max_colors: &mut self.trace_max_colors,
                    trace_ignore_white: &mut self.trace_ignore_white,
                    trace_use_palette: &mut self.trace_use_palette,
                    carry_over_on_grid_switch: &mut self.carry_over_on_grid_switch,
                    png_size: &mut self.png_size,
                    zoom: self.view.zoom,
                    used_colors: &used_colors,
                    can_undo: self.history.can_undo(),
                    can_redo: self.history.can_redo(),
                    snapshot_count: self.snapshots.len(),
                    finish_preview_tex,
                    finish_mask_tex,
                    cell_count: self.cache.cells.len(),
                    filled_count: filled_in_current,
                    status_message: self.status_message.as_deref(),
                };
                show_panel(ui, &mut panel_state)
            })
            .inner;

        let state_changed = self.doc.grid != prev_grid
            || self.doc.symmetry != prev_symmetry
            || self.doc.background != prev_background;
        if state_changed {
            let mut prev = self.doc.clone();
            prev.grid = prev_grid.clone();
            prev.symmetry = prev_symmetry;
            prev.background = prev_background;
            if self.doc.grid.grid_type != prev_grid.grid_type {
                self.apply_grid_type_change(prev);
            } else if self.doc.grid.density != prev_grid.density {
                self.apply_density_change(prev, true);
                self.status_message = Some(format!("密度: {}", self.doc.grid.density));
            } else {
                self.history.push(prev);
            }
        } else if !panel_actions.density_dragging {
            self.density_session = None;
        }
        let export_changed = self.doc.export != prev_export;
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        if self.export_session.frame(export_changed, pointer_down) {
            let mut prev = self.doc.clone();
            prev.export = prev_export;
            self.history.push(prev);
        }
        if export_changed {
            self.mark_dirty();
        }
        if panel_actions.clear_corner_overrides && !self.doc.corner_overrides.is_empty() {
            self.history.push(self.doc.clone());
            self.doc.corner_overrides.clear();
            self.mark_dirty();
            self.status_message = Some("個別の角丸設定をすべてリセットしました".to_string());
        }
        if let Some(preset) = panel_actions.add_guide_preset {
            let prev = self.doc.clone();
            let added = preset_guides(preset);
            let n = added.len();
            self.doc.guides.extend(added);
            self.apply_guide_change(
                prev,
                format!("作図ガイドのプリセット（{n} 件）を追加しました（元に戻す可）"),
            );
        }
        if let Some(idx) = panel_actions.remove_guide_index
            && idx < self.doc.guides.len()
        {
            let prev = self.doc.clone();
            self.doc.guides.remove(idx);
            self.apply_guide_change(prev, "作図ガイドを削除しました".to_string());
        }
        if panel_actions.clear_guides && !self.doc.guides.is_empty() {
            let prev = self.doc.clone();
            self.doc.guides.clear();
            self.doc.guides_only = false;
            self.apply_guide_change(prev, "作図ガイドをすべて削除しました".to_string());
        }
        if let Some(val) = panel_actions.toggle_guides_only
            && self.doc.guides_only != val
        {
            let prev = self.doc.clone();
            self.doc.guides_only = val;
            let msg = if val {
                "ガイドのみで分割するモード（Logo Grid 風）に切り替えました".to_string()
            } else {
                "ベースグリッド＋ガイド併用モードに切り替えました".to_string()
            };
            self.apply_guide_change(prev, msg);
        }
        if let Some((from_hex, to_hex)) = panel_actions.replace_color {
            let prev = self.doc.clone();
            let replaced = self
                .doc
                .replace_color_in_grid(&self.cache.cells, &from_hex, &to_hex);
            if replaced > 0 {
                self.history.push(prev);
                if format_hex_color(self.active_color_rgb).eq_ignore_ascii_case(&from_hex)
                    && let Some([r, g, b, _]) = parse_hex_color(&to_hex)
                {
                    self.active_color_rgb = [r, g, b];
                }
                self.mark_dirty();
                self.status_message = Some(format!("色を置換しました: {from_hex} → {to_hex}"));
            }
        }
        if panel_actions.doc_changed {
            self.mark_dirty();
        }
        if panel_actions.reset_view {
            self.view.reset();
        }
        if panel_actions.undo {
            self.undo();
        }
        if panel_actions.redo {
            self.redo();
        }
        if panel_actions.clear_grid {
            self.clear_current_grid();
        }
        if panel_actions.export_svg {
            self.export_svg();
        }
        if panel_actions.copy_svg {
            self.copy_svg_to_clipboard(&ctx);
        }
        if panel_actions.export_png {
            self.export_png();
        }
        if panel_actions.copy_png {
            self.copy_png_to_clipboard(&ctx);
        }
        if panel_actions.copy_json {
            self.copy_json_to_clipboard(&ctx);
        }
        if panel_actions.export_favicon {
            self.export_favicon();
        }
        if panel_actions.export_kit {
            self.export_kit();
        }
        if let Some(tf) = panel_actions.selection_transform {
            self.apply_selection_transform(tf);
        }
        if panel_actions.delete_selection {
            self.delete_selection();
        }
        if panel_actions.clear_selection {
            self.selection.clear();
        }
        if let Some((eraser, size)) = panel_actions.set_tool_size {
            self.set_tool_size(eraser, size);
        }
        if panel_actions.select_all {
            self.select_all();
        }
        if let Some(i) = panel_actions.layer_select {
            // 編集対象の切り替えは Undo 履歴に積まない（スナップショットには含まれるので整合は保たれる）
            if self.doc.select_layer(i) {
                self.density_session = None;
                self.mark_dirty();
            }
        }
        if let Some((i, visible)) = panel_actions.layer_visibility {
            self.apply_layer_op(
                |d| d.set_layer_visible(i, visible),
                if visible {
                    "レイヤーを表示しました"
                } else {
                    "レイヤーを非表示にしました"
                },
            );
        }
        if panel_actions.layer_add {
            self.apply_layer_op(Document::add_layer, "レイヤーを追加しました");
        }
        if panel_actions.layer_remove {
            self.apply_layer_op(Document::remove_layer, "レイヤーを削除しました");
        }
        if let Some(delta) = panel_actions.layer_move {
            self.apply_layer_op(|d| d.move_layer(delta), "レイヤーの順序を変更しました");
        }
        if panel_actions.layer_merge_down {
            self.apply_layer_op(Document::merge_layer_down, "下のレイヤーに統合しました");
        }
        if panel_actions.open_variations {
            self.show_variations = true;
        }
        if panel_actions.open_generator {
            self.generator_window.open = true;
        }
        if panel_actions.save_snapshot {
            self.save_current_snapshot();
        }
        if panel_actions.open_snapshots {
            self.show_snapshots = true;
        }
        if panel_actions.open_preview_window {
            self.preview_window.open = true;
        }
        if let Some(name) = panel_actions.save_custom_palette {
            self.save_custom_palette(name);
        }
        if let Some(ci) = panel_actions.delete_custom_palette
            && self.settings.remove_custom_palette(ci)
        {
            self.settings.save();
            self.palette_preset_idx = 0;
            self.status_message = Some("カスタムパレットを削除しました".to_string());
        }
        if panel_actions.load_underlay {
            self.load_underlay(&ctx);
        }
        if panel_actions.paste_underlay {
            self.paste_underlay_from_clipboard(&ctx);
        }
        if panel_actions.clear_underlay {
            self.underlay = None;
        }
        if let Some((max_colors, ignore_white, use_palette)) = panel_actions.trace_underlay {
            self.trace_underlay_to_grid(max_colors, ignore_white, use_palette);
        }
        // グリッドやセル数が変わったら選択範囲（セル番号）の整合性を保つ
        if self.selection_grid != self.cache.params {
            self.selection.clear();
            self.select_drag = None;
            self.selection_grid = self.cache.params.clone();
        } else {
            let cell_len = self.cache.cells.len();
            self.selection.retain(|&idx| idx < cell_len);
        }
        if self.tool != PaintTool::Select && self.select_drag.take().is_some() {
            self.last_paint_pos = None;
        }
        if self.tool != PaintTool::Fillet {
            self.fillet_drag = None;
            self.fillet_doc_snapshot = None;
        }
        if self.tool != PaintTool::Guide {
            self.guide_drag = None;
        }
        // 図形ツール以外へ切り替えたら、途中の図形ドラッグは破棄する
        if self.tool.shape_kind().is_none() && self.shape_start.take().is_some() {
            self.last_paint_pos = None;
        }

        // キャンバス上の仕上がり（角丸・面取り・隙間反映）テクスチャ
        // 加工が 1 つも設定されていないときは生メッシュをそのまま描画し、負荷ゼロを維持する
        let has_finish_effect = self.doc.export.corner > 0.0
            || self.doc.export.gap > 0.0
            || (self.doc.export.merge_same_color && self.doc.export.smooth_mode != SmoothMode::Off)
            || !self.doc.corner_overrides.is_empty();
        let show_canvas_finish =
            (self.show_fillet_preview || self.tool == PaintTool::Fillet) && has_finish_effect;
        let canvas_finish_tex = if show_canvas_finish {
            let mut canvas_opts = self.doc.export;
            // キャンバス全体座標（0..1000）とぴったり重ねるため trim は無効にする
            canvas_opts.trim = false;
            self.canvas_finish_cache.texture_id(
                &ctx,
                self.doc_rev,
                &self.doc,
                &self.cache.cells,
                &canvas_opts,
            )
        } else {
            None
        };

        // 左側メインキャンバス
        let active_hex = format_hex_color(self.active_color_rgb);
        let canvas_interaction = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let mut canvas_state = CanvasState {
                    doc: &mut self.doc,
                    cells: &self.cache.cells,
                    meshes: &self.cache.meshes,
                    spatial: &self.cache.spatial,
                    adjacency: &self.cache.adjacency,
                    cell_size: self.cache.cell_size,
                    brush_size: self.settings.brush_size(),
                    eraser_size: self.settings.eraser_size(),
                    view: &mut self.view,
                    active_color_hex: &active_hex,
                    tool: self.tool,
                    show_grid_lines: self.show_grid_lines,
                    fill_cache: &mut self.fill_cache,
                    render_rev: self.doc_rev,
                    stroke_snapshot: &mut self.stroke_snapshot,
                    stroke_changed: &mut self.stroke_changed,
                    last_paint_pos: &mut self.last_paint_pos,
                    shape_start: &mut self.shape_start,
                    selection: &mut self.selection,
                    select_drag: &mut self.select_drag,
                    fillet_drag: &mut self.fillet_drag,
                    fillet_doc_snapshot: &mut self.fillet_doc_snapshot,
                    guide_kind: self.guide_kind,
                    guide_snap: self.guide_snap,
                    guide_symmetry: self.guide_symmetry,
                    guide_drag: &mut self.guide_drag,
                    canvas_finish_tex,
                    underlay: self
                        .underlay
                        .as_ref()
                        .filter(|u| u.visible)
                        .map(|u| UnderlayView {
                            texture: u.texture.id(),
                            aspect: u.aspect,
                            opacity: u.opacity,
                            scale: u.scale,
                            offset_x: u.offset_x,
                            offset_y: u.offset_y,
                        }),
                };
                show_canvas(ui, &mut canvas_state)
            })
            .inner;

        if let Some(rgb) = canvas_interaction.picked_color {
            self.active_color_rgb = rgb;
            if self.tool == PaintTool::Eraser {
                self.tool = PaintTool::Brush;
            }
            self.status_message = Some(format!("色を拾いました: {}", format_hex_color(rgb)));
        }
        if canvas_interaction.modified {
            self.mark_dirty();
        }
        if let Some(msg) = canvas_interaction.fillet_status {
            self.status_message = Some(msg);
        }
        if canvas_interaction.fillet_ended
            && let Some(prev_doc) = self.fillet_doc_snapshot.take()
            && prev_doc != self.doc
        {
            self.history.push(prev_doc);
        }
        if !canvas_interaction.added_guides.is_empty() {
            let prev = self.doc.clone();
            let count = canvas_interaction.added_guides.len();
            self.doc.guides.extend(canvas_interaction.added_guides);
            self.apply_guide_change(
                prev,
                format!("作図ガイドを {count} 件配置しました（交差領域を塗れます）"),
            );
        }
        if let Some(idx) = canvas_interaction.remove_guide_index
            && idx < self.doc.guides.len()
        {
            let prev = self.doc.clone();
            self.doc.guides.remove(idx);
            self.apply_guide_change(prev, "作図ガイドを削除しました".to_string());
        }
        if canvas_interaction.stroke_ended {
            if let Some(snapshot) = self.stroke_snapshot.take()
                && self.stroke_changed
            {
                self.history.push(self.doc.clone_with_fills(snapshot));
                let painted = matches!(
                    self.tool,
                    PaintTool::Brush
                        | PaintTool::Bucket
                        | PaintTool::Line
                        | PaintTool::Rect
                        | PaintTool::Ellipse
                );
                let active_hex = format_hex_color(self.active_color_rgb);
                let used = self.doc.fills.values().any(|c| c.eq_ignore_ascii_case(&active_hex));
                if painted && used && self.settings.push_recent_color(self.active_color_rgb) {
                    self.settings.save();
                }
            }
            self.stroke_changed = false;
        }

        // モーダル群
        if self.show_variations {
            let mut open = true;
            if let Some(variation) = show_variations_window(
                &ctx,
                &mut open,
                &self.doc,
                &self.cache.cells,
                &self.cache.meshes,
            ) {
                self.apply_color_variation(variation);
            }
            self.show_variations = open;
        }
        if let Some(action) = show_recipe_window(&ctx, &mut self.recipe_window) {
            self.handle_recipe_action(action, &ctx);
        }
        if let Some(template_doc) = show_gallery_window(&ctx, &mut self.gallery_window) {
            self.history.push(self.doc.clone());
            self.doc = template_doc;
            self.cache.ensure_up_to_date(&self.doc);
            self.density_session = None;
            self.selection.clear();
            self.select_drag = None;
            self.mark_dirty();
            self.gallery_window.open = false;
            self.status_message =
                Some("テンプレートを適用しました（元に戻すで取り消せます）".to_string());
        }
        if self.generator_window.open {
            let palette_colors = self.current_palette_colors();
            if let Some(fills) = show_generator_window(
                &ctx,
                &mut self.generator_window,
                &self.doc,
                &self.cache.cells,
                &self.cache.meshes,
                &self.cache.spatial,
                &self.cache.adjacency,
                &palette_colors,
            ) {
                self.history.push(self.doc.clone());
                self.doc.fills = fills;
                self.mark_dirty();
                self.status_message =
                    Some("ランダム案を適用しました（元に戻すで取り消せます）".to_string());
            }
        }
        if self.show_snapshots {
            let mut open = true;
            if let Some(action) =
                show_snapshots_window(&ctx, &mut open, &mut self.snapshots, &self.doc)
            {
                match action {
                    SnapshotAction::SaveCurrent => self.save_current_snapshot(),
                    SnapshotAction::Restore(idx) => {
                        if let Some(snap) = self.snapshots.get(idx) {
                            let name = snap.name.clone();
                            let next_doc = snap.doc.clone();
                            self.history.push(self.doc.clone());
                            self.doc = next_doc;
                            self.cache.ensure_up_to_date(&self.doc);
                            self.density_session = None;
                            self.selection.clear();
                            self.select_drag = None;
                            self.mark_dirty();
                            self.status_message =
                                Some(format!("スナップショット「{name}」へ切り替えました"));
                        }
                    }
                    SnapshotAction::Delete(idx) => {
                        if idx < self.snapshots.len() {
                            self.snapshots.remove(idx);
                        }
                    }
                }
            }
            self.show_snapshots = open;
        }
        if self.preview_window.open {
            let tex = self.export_preview_cache.texture_id(
                &ctx,
                self.doc_rev,
                &self.doc,
                &self.cache.cells,
                &self.doc.export,
            );
            show_preview_window(&ctx, &mut self.preview_window, tex);
        }
        self.show_unsaved_dialog(&ctx);
        self.show_external_change_dialog(&ctx);
        self.show_shortcuts_dialog(&ctx);
    }
}

fn setup_visuals(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = egui::Color32::from_rgb(24, 27, 34);
    visuals.panel_fill = egui::Color32::from_rgb(28, 31, 39);
    ctx.set_visuals(visuals);
}

fn setup_japanese_fonts(ctx: &egui::Context) {
    #[cfg(target_os = "windows")]
    let candidates = [
        r"C:\Windows\Fonts\meiryo.ttc",
        r"C:\Windows\Fonts\YuGothR.ttc",
        r"C:\Windows\Fonts\msgothic.ttc",
    ];
    #[cfg(target_os = "macos")]
    let candidates = [
        "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
    ];
    #[cfg(all(unix, not(target_os = "macos")))]
    let candidates = [
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    ];

    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "jp_system".to_owned(),
                egui::FontData::from_owned(bytes).into(),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "jp_system".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("jp_system".to_owned());
            ctx.set_fonts(fonts);
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::EditSession;

    #[test]
    fn slider_drag_is_one_undo_entry() {
        let mut s = EditSession::default();
        // ドラッグ中（途中で値が止まるフレームと、離したフレームの変更を含む）は 1 件
        let drag = [(true, true), (false, true), (true, true), (true, false)];
        let pushes = drag.iter().filter(|(c, d)| s.frame(*c, *d)).count();
        assert_eq!(pushes, 1);
        // 次のドラッグは別の 1 件
        assert!(s.frame(true, true));
        assert!(!s.frame(false, false));
        // チェックボックスやキー操作は 1 回ごとに 1 件
        assert!(s.frame(true, false));
        assert!(s.frame(true, false));
        // 変更のないクリックだけでは積まない
        assert!(!s.frame(false, true));
        assert!(s.frame(true, true));
    }
}
