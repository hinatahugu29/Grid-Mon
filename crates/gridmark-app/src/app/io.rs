//! ファイル操作: 下絵の読み込みとトレース、外部変更の再読み込み、ドロップ、保存・書き出し・コピー。

use super::*;

impl GridMarkApp {
    pub(super) fn load_underlay_path(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        match Underlay::load(ctx, path) {
            Ok(u) => {
                self.status_message = Some(format!("下絵を読み込みました: {}", u.name));
                self.underlay = Some(u);
            }
            Err(err) => self.status_message = Some(format!("下絵の読込エラー: {err}")),
        }
    }

    pub(super) fn load_underlay(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("画像", &["png", "jpg", "jpeg", "webp", "bmp"])
            .pick_file()
        else {
            return;
        };
        self.load_underlay_path(ctx, &path);
    }

    pub(super) fn paste_underlay_from_clipboard(&mut self, ctx: &egui::Context) {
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
    pub(super) fn trace_underlay_to_grid(
        &mut self,
        max_colors: usize,
        ignore_white: bool,
        use_palette: bool,
    ) {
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
    pub(super) fn check_file_reload(&mut self, ctx: &egui::Context) {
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
    pub(super) fn apply_external_change(&mut self, loaded: Document) {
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

    pub(super) fn show_external_change_dialog(&mut self, ctx: &egui::Context) {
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
    pub(super) fn handle_dropped_files(&mut self, ctx: &egui::Context) {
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

    pub(super) fn save_document(&mut self, save_as: bool) -> bool {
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

    pub(super) fn export_svg(&mut self) {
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

    pub(super) fn copy_svg_to_clipboard(&mut self, ctx: &egui::Context) {
        let opts: SvgExportOptions = self.doc.export;
        let svg = render_svg_from_cells_with_options(&self.doc, &self.cache.cells, opts);
        ctx.copy_text(svg);
        self.status_message = Some("SVG をクリップボードへコピーしました".to_string());
    }

    /// PNG 画像（書き出し設定・大きさは PNG 書き出しと同じ）をクリップボードへコピーする。
    pub(super) fn copy_png_to_clipboard(&mut self, ctx: &egui::Context) {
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
                ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied(
                    size,
                    rgba.as_raw(),
                ));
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
    pub(super) fn copy_json_to_clipboard(&mut self, ctx: &egui::Context) {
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

    pub(super) fn export_png(&mut self) {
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

    pub(super) fn export_favicon(&mut self) {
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

    pub(super) fn export_kit(&mut self) {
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
}
