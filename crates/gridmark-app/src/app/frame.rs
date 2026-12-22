//! 毎フレームの画面構成（メニュー・パネル・キャンバス・各ウィンドウ）と操作の反映。

use super::*;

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
                    .on_hover_text(
                        "角丸・面取り・セルの隙間をメインキャンバスへリアルタイム反映します",
                    );
                if ui
                    .button("拡大プレビュー")
                    .on_hover_text(
                        "アイコン枠・ロックアップ・仕上がりプレビューウィンドウを開きます",
                    )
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
                let mut canvas_state =
                    CanvasState {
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
                        underlay: self.underlay.as_ref().filter(|u| u.visible).map(|u| {
                            UnderlayView {
                                texture: u.texture.id(),
                                aspect: u.aspect,
                                opacity: u.opacity,
                                scale: u.scale,
                                offset_x: u.offset_x,
                                offset_y: u.offset_y,
                            }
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
                let used = self
                    .doc
                    .fills
                    .values()
                    .any(|c| c.eq_ignore_ascii_case(&active_hex));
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
