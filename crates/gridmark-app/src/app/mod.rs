//! アプリケーション状態と編集操作（グリッド・密度・選択・レイヤー・レシピ・Undo）。
//!
//! 画面構成は frame、ファイル操作は io、ショートカットは shortcuts、ダイアログは dialogs、見た目は style。

mod dialogs;
mod frame;
mod io;
mod shortcuts;
mod style;

use style::{setup_japanese_fonts, setup_visuals};

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use gridmark_core::CANVAS_SIZE;
use gridmark_core::arrangement::{GuideShape, preset_guides};
use gridmark_core::color::{ColorVariation, apply_variation};
use gridmark_core::document::{Background, Document, Fills, History, Symmetry, sample_document};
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
use crate::recipe_window::{CHAT_PROMPT, RecipeAction, RecipeWindow, show_recipe_window};
use crate::render_cache::FillRenderCache;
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
