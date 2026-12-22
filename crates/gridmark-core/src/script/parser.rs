//! レシピ JSON の緩和パーサ（コメント・末尾カンマ除去、AI テキスト抽出、未知キー診断）。

use super::schema::Recipe;

/// レシピの一番外側で使える項目。
const RECIPE_KEYS: &[&str] = &[
    "grid",
    "symmetry",
    "background",
    "color",
    "export",
    "guides",
    "guides_only",
    "ops",
];

const EXPORT_KEYS: &[&str] = &[
    "merge_same_color",
    "trim",
    "padding",
    "gap",
    "corner",
    "corner_style",
    "corner_target",
    "layer_groups",
    "smooth_mode",
    "smooth_scope",
    "smooth_strength",
];

const GUIDE_KEYS: &[&str] = &[
    "kind",
    "center",
    "radius",
    "from",
    "to",
    "infinite",
    "sides",
    "angle_deg",
];

/// JSON の文字列の外にあるコメント（`//`・`/* */`）を取り除き、次に `}`・`]` の直前のカンマを取り除く。
/// 2 パスにすることで `, /* comment */ }` のようにコメントを挟んだ末尾カンマも確実に除去できる。
fn strip_json_comments_and_trailing_commas(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    // Pass 1: コメント除去
    let mut no_comments = String::with_capacity(src.len());
    let (mut i, mut in_str, mut escaped) = (0, false, false);
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            no_comments.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match (c, chars.get(i + 1)) {
            ('"', _) => {
                in_str = true;
                no_comments.push(c);
                i += 1;
            }
            ('/', Some('/')) => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            ('/', Some('*')) => {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(chars.len());
            }
            _ => {
                no_comments.push(c);
                i += 1;
            }
        }
    }

    // Pass 2: 末尾カンマ除去
    let chars: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(no_comments.len());
    let (mut i, mut in_str, mut escaped) = (0, false, false);
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
        } else if c == ',' {
            let next = chars[i + 1..].iter().find(|ch| !ch.is_whitespace());
            if !matches!(next, Some('}') | Some(']')) {
                out.push(c);
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// 操作ごとに使える項目（`op` 以外）。塗る操作は共通で `color` と `erase` も使える。
fn op_keys(op: &str) -> Option<&'static [&'static str]> {
    Some(match op {
        "grid" => &["type", "density", "carry"],
        "symmetry" => &["mode"],
        "background" | "color" => &["value"],
        "export" => EXPORT_KEYS,
        "add_guide" => &[
            "kind",
            "center",
            "radius",
            "from",
            "to",
            "infinite",
            "sides",
            "angle_deg",
            "symmetry",
        ],
        "clear_guides" => &[],
        "guides_only" => &["value"],
        "point" => &["at", "size", "color", "erase"],
        "line" => &["points", "color", "erase"],
        "rect" | "ellipse" => &["from", "to", "color", "erase"],
        "circle" => &["center", "radius", "color", "erase"],
        "bucket" => &["at", "color", "erase"],
        "text" => &["rows", "legend", "region"],
        "replace_color" => &["from", "to"],
        "clear" => &[],
        "transform" => &["region", "action", "dx", "dy", "copy"],
        "add_layer" => &["name"],
        "select_layer" => &["index"],
        "layer_visible" => &["index", "visible"],
        _ => return None,
    })
}

/// 綴り間違いなどで無視される項目を見つける（AI が書いたレシピの誤りに気づけるように）。
/// `"$名前"` の形の文字列か（`$` の後は英数字・`_`・`-`）。
fn palette_ref(s: &str) -> Option<&str> {
    let name = s.strip_prefix('$')?;
    let mut chars = name.chars();
    let first = chars.next()?;
    (first.is_ascii_alphabetic() || first == '_')
        .then_some(())
        .filter(|_| chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .map(|_| name)
}

/// レシピの `palette`（色の名前 → `#rrggbb`）を取り除き、`"$名前"` をその色に置き換える。
///
/// 置き換えるのは `"$名前"` の形の文字列だけで、`text` の `rows`（文字の図）は対象外。
/// palette にない名前を使ったときはエラーにする（どの名前が使えるかも知らせる）。
fn resolve_palette(value: &mut serde_json::Value) -> Result<(), String> {
    use serde_json::Value;
    let palette = match value.as_object_mut().and_then(|o| o.remove("palette")) {
        None | Some(Value::Null) => serde_json::Map::new(),
        Some(Value::Object(map)) => map,
        Some(other) => {
            return Err(format!(
                "palette は {{\"名前\": \"#rrggbb\"}} の形で書きます（受け取った値: {other}）"
            ));
        }
    };
    let mut colors = std::collections::BTreeMap::new();
    for (name, v) in &palette {
        let hex = v.as_str().ok_or_else(|| {
            format!("palette の {name} は色（\"#rrggbb\"）の文字列で書きます（受け取った値: {v}）")
        })?;
        colors.insert(name.trim_start_matches('$').to_string(), hex.to_string());
    }
    fn walk(
        v: &mut Value,
        colors: &std::collections::BTreeMap<String, String>,
    ) -> Result<(), String> {
        match v {
            Value::String(s) => {
                if let Some(name) = palette_ref(s) {
                    match colors.get(name) {
                        Some(hex) => *s = hex.clone(),
                        None => {
                            let known: Vec<String> =
                                colors.keys().map(|k| format!("${k}")).collect();
                            return Err(format!(
                                "色の名前 ${name} が palette にありません（{}）",
                                if known.is_empty() {
                                    "palette がありません。{\"palette\": {\"main\": \"#1e3a8a\"}} のように定義します".to_string()
                                } else {
                                    format!("使える名前: {}", known.join(", "))
                                }
                            ));
                        }
                    }
                }
            }
            Value::Array(items) => {
                for item in items {
                    walk(item, colors)?;
                }
            }
            Value::Object(map) => {
                for (k, item) in map.iter_mut() {
                    if k != "rows" {
                        walk(item, colors)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    walk(value, &colors)
}

fn unknown_key_notes(value: &serde_json::Value) -> Vec<String> {
    let mut notes = Vec::new();
    let Some(obj) = value.as_object() else {
        return notes;
    };
    for k in obj.keys().filter(|k| !RECIPE_KEYS.contains(&k.as_str())) {
        notes.push(format!(
            "不明な項目 {k:?} は無視しました（使えるのは {}）",
            RECIPE_KEYS.join(" / ")
        ));
    }
    if let Some(grid) = obj.get("grid").and_then(|g| g.as_object()) {
        for k in grid
            .keys()
            .filter(|k| !["type", "density"].contains(&k.as_str()))
        {
            notes.push(format!(
                "grid: 不明な項目 {k:?} は無視しました（使えるのは type / density）"
            ));
        }
    }
    if let Some(export) = obj.get("export").and_then(|e| e.as_object()) {
        for k in export.keys().filter(|k| !EXPORT_KEYS.contains(&k.as_str())) {
            notes.push(format!(
                "export: 不明な項目 {k:?} は無視しました（使えるのは {}）",
                EXPORT_KEYS.join(" / ")
            ));
        }
    }
    if let Some(guides) = obj.get("guides").and_then(|g| g.as_array()) {
        for (i, g) in guides.iter().enumerate() {
            let Some(go) = g.as_object() else {
                continue;
            };
            for k in go.keys().filter(|k| !GUIDE_KEYS.contains(&k.as_str())) {
                notes.push(format!(
                    "guides[{i}]: 不明な項目 {k:?} は無視しました（使えるのは {}）",
                    GUIDE_KEYS.join(" / ")
                ));
            }
        }
    }
    if let Some(ops) = obj.get("ops").and_then(|o| o.as_array()) {
        for (i, op) in ops.iter().enumerate() {
            let (Some(o), Some(name)) = (op.as_object(), op.get("op").and_then(|n| n.as_str()))
            else {
                continue;
            };
            let Some(allowed) = op_keys(name) else {
                continue;
            };
            for k in o
                .keys()
                .filter(|k| *k != "op" && !allowed.contains(&k.as_str()))
            {
                let hint = if allowed.is_empty() {
                    "この操作に項目はありません".to_string()
                } else {
                    format!("使えるのは {}", allowed.join(" / "))
                };
                notes.push(format!(
                    "ops[{i}] {name}: 不明な項目 {k:?} は無視しました（{hint}）"
                ));
            }
        }
    }
    notes
}

impl Recipe {
    /// JSON からレシピを読む。`ops` の配列だけを書いた JSON も受け付ける。
    pub fn from_json_str(json: &str) -> Result<Self, String> {
        match serde_json::from_str::<serde_json::Value>(json) {
            Ok(value) => Self::from_value(value),
            Err(e) => {
                // AI はコメント（// …）や末尾のカンマを書きがちなので、取り除いて読み直す
                let relaxed = strip_json_comments_and_trailing_commas(json);
                match serde_json::from_str::<serde_json::Value>(&relaxed) {
                    Ok(value) if relaxed != json => {
                        let mut r = Self::from_value(value)?;
                        r.notes.insert(
                            0,
                            "JSON にコメントか末尾のカンマがあったため、取り除いて読みました（JSON では使えません）"
                                .to_string(),
                        );
                        Ok(r)
                    }
                    _ => Err(format!("JSON として読めません: {e}")),
                }
            }
        }
    }

    /// AI の返答などからレシピを読む。
    ///
    /// 説明文やコードブロック（```json … ```）に囲まれていても、中の JSON を取り出して読む。
    /// 候補は「コードブロックの中身 → 全文 → 最初の `{`/`[` から最後の `}`/`]` まで」の順に試す。
    pub fn from_ai_text(text: &str) -> Result<Self, String> {
        let text = text.trim_start_matches('\u{feff}');
        let mut candidates: Vec<&str> = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find("```") {
            let after = &rest[start + 3..];
            // 言語名（json など）の行を飛ばす
            let body_start = after.find('\n').map_or(after.len(), |i| i + 1);
            let body = &after[body_start..];
            let Some(end) = body.find("```") else {
                candidates.push(body);
                break;
            };
            candidates.push(&body[..end]);
            rest = &body[end + 3..];
        }
        candidates.push(text);
        let open = text.find(['{', '[']);
        let close = text.rfind(['}', ']']);
        if let (Some(a), Some(b)) = (open, close)
            && a < b
        {
            candidates.push(&text[a..=b]);
        }

        let mut first_error: Option<String> = None;
        for c in candidates {
            let c = c.trim();
            if c.is_empty() {
                continue;
            }
            match Self::from_json_str(c) {
                Ok(r) => return Ok(r),
                Err(e) => {
                    if first_error.is_none() && c.starts_with(['{', '[']) {
                        first_error = Some(e);
                    }
                }
            }
        }
        Err(first_error.unwrap_or_else(|| "レシピの JSON が見つかりません".to_string()))
    }

    /// JSON 値からレシピを読む。`ops` の配列だけでもよい。
    pub fn from_value(value: serde_json::Value) -> Result<Self, String> {
        let value = if value.is_array() {
            serde_json::json!({ "ops": value })
        } else {
            value
        };
        if let Some(obj) = value.as_object()
            && !obj.contains_key("ops")
        {
            let keys: Vec<&str> = obj.keys().map(String::as_str).collect();
            return Err(format!(
                "ops がありません。レシピは {{\"ops\": [...]}} の形です（受け取った項目: {}）",
                if keys.is_empty() {
                    "なし".to_string()
                } else {
                    keys.join(", ")
                }
            ));
        }
        if let Some(ops) = value.get("ops").and_then(|o| o.as_array()) {
            for (i, op) in ops.iter().enumerate() {
                if op.is_object() && op.get("op").is_none() {
                    let hint = if op.get("type").is_some() {
                        "。操作の種類は \"type\" ではなく \"op\" に書きます（例: {\"op\": \"rect\", ...}）"
                    } else {
                        "（例: {\"op\": \"rect\", \"from\": [0, 0], \"to\": [1, 1]}）"
                    };
                    return Err(format!(
                        "ops[{i}] に \"op\"（操作の種類）がありません{hint}"
                    ));
                }
            }
        }
        let mut value = value;
        resolve_palette(&mut value)?;
        let notes = unknown_key_notes(&value);
        let mut recipe: Recipe = serde_json::from_value(value)
            .map_err(|e| format!("レシピの書式が正しくありません: {e}"))?;
        recipe.notes = notes;
        Ok(recipe)
    }
}
