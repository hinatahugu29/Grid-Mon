//! 「AI のレシピを適用」ウィンドウ。チャット AI が出力したレシピ（JSON）を貼り付けて図にする。

use eframe::egui::{self, Color32, RichText};

/// チャット AI にそのまま渡す説明書（docs/ai-chat-prompt.md を埋め込む）。
pub const CHAT_PROMPT: &str = include_str!("../../../docs/ai-chat-prompt.md");

/// ウィンドウの状態。
#[derive(Debug)]
pub struct RecipeWindow {
    pub open: bool,
    pub text: String,
    /// true なら白紙の文書から作る（今の図を置き換える）。false なら今の図に描き足す。
    pub replace: bool,
    /// 直前の結果（成功したか、表示する文章）。
    pub result: Option<(bool, String)>,
}

impl Default for RecipeWindow {
    fn default() -> Self {
        Self {
            open: false,
            text: String::new(),
            replace: true,
            result: None,
        }
    }
}

/// ウィンドウで押された操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecipeAction {
    Apply,
    LoadFile,
    CopyPrompt,
    CopyCurrent,
}

/// ウィンドウを表示し、押された操作を返す。
pub fn show_recipe_window(ctx: &egui::Context, state: &mut RecipeWindow) -> Option<RecipeAction> {
    if !state.open {
        return None;
    }
    let mut action = None;
    let mut open = state.open;
    egui::Window::new("AI のレシピを適用")
        .open(&mut open)
        .default_width(520.0)
        .resizable(true)
        .show(ctx, |ui| {
            ui.label("1. 「説明書をコピー」を押し、ChatGPT や Claude などのチャットに貼り付けて送信します。");
            ui.label("2. 作りたい図を伝えると、AI がレシピ（JSON）を返します。");
            ui.label("3. AI の返答を下の欄に貼り付けて「適用」を押します（説明文が混ざっていても大丈夫です）。");
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("説明書をコピー")
                    .on_hover_text("チャット AI に渡す説明書をクリップボードへコピーします")
                    .clicked()
                {
                    action = Some(RecipeAction::CopyPrompt);
                }
                if ui
                    .button("今の図の説明をコピー")
                    .on_hover_text(
                        "今の図の要約と文字の図をコピーします。AI に貼ると、今の図を元に修正してもらえます",
                    )
                    .clicked()
                {
                    action = Some(RecipeAction::CopyCurrent);
                }
                if ui.button("ファイルから読み込む...").clicked() {
                    action = Some(RecipeAction::LoadFile);
                }
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut state.text)
                            .code_editor()
                            .desired_rows(12)
                            .desired_width(f32::INFINITY)
                            .hint_text("ここに AI の返答（レシピの JSON）を貼り付け"),
                    );
                });
            ui.checkbox(&mut state.replace, "白紙から作る（今の図を置き換える）")
                .on_hover_text("オフにすると、今の図に描き足します。どちらも「元に戻す」で取り消せます");
            ui.horizontal(|ui| {
                let can_apply = !state.text.trim().is_empty();
                if ui
                    .add_enabled(can_apply, egui::Button::new(RichText::new("適用").strong()))
                    .clicked()
                {
                    action = Some(RecipeAction::Apply);
                }
                if ui.button("欄を空にする").clicked() {
                    state.text.clear();
                    state.result = None;
                }
            });
            if let Some((ok, message)) = &state.result {
                ui.separator();
                let color = if *ok {
                    if message.contains("警告") {
                        Color32::from_rgb(250, 204, 21)
                    } else {
                        Color32::from_rgb(134, 239, 172)
                    }
                } else {
                    Color32::from_rgb(248, 113, 113)
                };
                egui::ScrollArea::vertical()
                    .id_salt("recipe_result")
                    .max_height(140.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new(message).color(color));
                    });
            }
        });
    state.open = open;
    action
}
