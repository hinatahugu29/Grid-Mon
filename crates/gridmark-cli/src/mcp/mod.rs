//! MCP（Model Context Protocol）サーバー。標準入出力で 1 行 1 メッセージの JSON-RPC 2.0 を話す。
//!
//! AI クライアント（Claude Desktop / Claude Code など）から、文書の作成・レシピの適用・
//! プレビュー画像の取得・保存を行える。サーバーは 1 つの「作業中の文書」を持ち、
//! 操作のたびに文書とパスを一体で Undo 用の履歴に積む。
//!
//! 標準出力はプロトコル専用のため、ログは標準エラーへ出す。

mod schema;
mod session;
mod tools;

use std::io::{BufRead, Read, Write};
use std::path::PathBuf;

use serde_json::{Value, json};

use schema::tool_list;
use session::Session;
use tools::{call_tool, text};

const SUPPORTED_PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_LINE_BYTES: usize = 32 * 1024 * 1024;
const MAX_BATCH_SIZE: usize = 64;

const INSTRUCTIONS: &str = "Grid-Mon はグリッドのマスを塗ってロゴを作るツールです。\
最初に get_guide でレシピ（操作スクリプト）の書き方を読んでください。\
座標は描画領域に対する 0〜1 の割合です。apply_recipe で描き、render_preview で画像を見て確認・修正し、\
save_document で Grid-Mon アプリで開ける保存ファイルに書き出します。\
画像（画像生成 AI の絵など）から作るときは trace_image でグリッドへ取り込み、apply_recipe で描き足します。";

/// サーバーを起動し、標準入力が閉じるまで処理する。
pub fn serve(workspace_root: Option<PathBuf>) -> Result<(), String> {
    let mut session = Session::new(workspace_root);
    let stdin = std::io::stdin();
    let mut reader = stdin.lock();
    let mut stdout = std::io::stdout();

    while let Some(raw) = read_line_limited(&mut reader, MAX_LINE_BYTES)? {
        // Windows PowerShell からパイプで渡すと先頭に BOM が付くことがあるため読み飛ばす
        let line = raw.trim_start_matches('\u{feff}');
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(line) {
            Ok(msg) => handle_message(&mut session, &msg),
            Err(e) => Some(error_response(
                Value::Null,
                -32700,
                &format!("parse error: {e}"),
            )),
        };
        if let Some(resp) = response {
            writeln!(stdout, "{resp}").map_err(|e| format!("stdout 書き込みエラー: {e}"))?;
            stdout
                .flush()
                .map_err(|e| format!("stdout フラッシュエラー: {e}"))?;
        }
    }
    Ok(())
}

/// 1 行あたりの最大バイト数を制限しつつ読み込む（改行なし巨大入力による OOM を防止）。
fn read_line_limited<R: BufRead>(reader: &mut R, max_bytes: usize) -> Result<Option<String>, String> {
    let mut buf = Vec::new();
    let n = reader
        .take((max_bytes + 1) as u64)
        .read_until(b'\n', &mut buf)
        .map_err(|e| format!("stdin 読み取りエラー: {e}"))?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > max_bytes {
        return Err(format!(
            "1 メッセージが上限（{} MiB）を超えています",
            max_bytes / (1024 * 1024)
        ));
    }
    let s = String::from_utf8(buf).map_err(|e| format!("stdin が UTF-8 ではありません: {e}"))?;
    Ok(Some(s))
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// 1 つのメッセージ（またはバッチ配列）を処理する。通知（id なし）には応答しない。
fn handle_message(session: &mut Session, msg: &Value) -> Option<Value> {
    if let Some(batch) = msg.as_array() {
        if batch.is_empty() {
            return Some(error_response(Value::Null, -32600, "empty batch request"));
        }
        if batch.len() > MAX_BATCH_SIZE {
            return Some(error_response(
                Value::Null,
                -32600,
                &format!("batch size exceeds limit ({MAX_BATCH_SIZE})"),
            ));
        }
        let out: Vec<Value> = batch
            .iter()
            .filter_map(|m| handle_single_message(session, m))
            .collect();
        return (!out.is_empty()).then_some(Value::Array(out));
    }
    handle_single_message(session, msg)
}

/// 単一 JSON-RPC 2.0 オブジェクトを処理する（ネスト配列は `-32600` で拒否）。
fn handle_single_message(session: &mut Session, msg: &Value) -> Option<Value> {
    let Some(obj) = msg.as_object() else {
        return Some(error_response(
            Value::Null,
            -32600,
            "invalid request: expected JSON object",
        ));
    };
    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        let id = obj.get("id").cloned().unwrap_or(Value::Null);
        return Some(error_response(
            id,
            -32600,
            "invalid request: jsonrpc must be \"2.0\"",
        ));
    }
    let id = obj.get("id").cloned();
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return Some(error_response(
            id.unwrap_or(Value::Null),
            -32600,
            "invalid request: method must be a string",
        ));
    };
    let Some(id) = id else {
        // 通知（notifications/initialized, notifications/cancelled 等）は応答を返さない
        return None;
    };
    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(SUPPORTED_PROTOCOLS[0]);
            let version = SUPPORTED_PROTOCOLS
                .iter()
                .find(|v| **v == requested)
                .copied()
                .unwrap_or(SUPPORTED_PROTOCOLS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "grid-mon", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tool_list()}),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            match call_tool(session, name, &args) {
                Ok(content) => json!({"content": content, "isError": false}),
                Err(msg) => json!({"content": [text(&msg)], "isError": true}),
            }
        }
        "resources/list" => json!({"resources": []}),
        "prompts/list" => json!({"prompts": []}),
        _ => {
            return Some(error_response(
                id,
                -32601,
                &format!("method not found: {method}"),
            ));
        }
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::base64;
    use tools::{arg_bool, arg_u64};

    fn call(session: &mut Session, id: i64, method: &str, params: Value) -> Value {
        handle_message(
            session,
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
        )
        .expect("response")
    }

    #[test]
    fn handshake_list_and_apply() {
        let mut s = Session::new(None);
        let init = call(
            &mut s,
            1,
            "initialize",
            json!({"protocolVersion": "2025-03-26"}),
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert!(
            handle_message(
                &mut s,
                &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
            )
            .is_none()
        );

        let list = call(&mut s, 2, "tools/list", json!({}));
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"apply_recipe") && names.contains(&"render_preview"));

        let applied = call(
            &mut s,
            3,
            "tools/call",
            json!({"name": "apply_recipe", "arguments": {
                "color": "#ff0000",
                "ops": [{"op": "rect", "from": [0, 0], "to": [0.5, 0.5]}],
                "preview": true
            }}),
        );
        assert_eq!(applied["result"]["isError"], false);
        let content = applied["result"]["content"].as_array().unwrap();
        assert!(content[0]["text"].as_str().unwrap().contains("#ff0000"));
        assert_eq!(content[1]["type"], "image");
        assert_eq!(s.doc.fills.len(), 16);

        let undone = call(
            &mut s,
            4,
            "tools/call",
            json!({"name": "undo", "arguments": {}}),
        );
        assert_eq!(undone["result"]["isError"], false);
        assert!(s.doc.fills.is_empty());

        let redone = call(
            &mut s,
            40,
            "tools/call",
            json!({"name": "redo", "arguments": {}}),
        );
        assert_eq!(redone["result"]["isError"], false);
        assert_eq!(s.doc.fills.len(), 16);

        let undone2 = call(
            &mut s,
            41,
            "tools/call",
            json!({"name": "undo", "arguments": {}}),
        );
        assert_eq!(undone2["result"]["isError"], false);
        assert!(s.doc.fills.is_empty());

        let bad = call(
            &mut s,
            5,
            "tools/call",
            json!({"name": "apply_recipe", "arguments": {"ops": [{"op": "nope"}]}}),
        );
        assert_eq!(bad["result"]["isError"], true);

        let missing = call(&mut s, 6, "no/such", json!({}));
        assert_eq!(missing["error"]["code"], -32601);
    }

    #[test]
    fn compare_recipes_renders_variants_without_changing_the_document() {
        let mut s = Session::new(None);
        let before = s.doc.clone();
        let r = call(
            &mut s,
            1,
            "tools/call",
            json!({"name": "compare_recipes", "arguments": {"size": 96, "variants": [
                {"color": "#ff0000", "ops": [{"op": "rect", "from": [0, 0], "to": [1, 1]}]},
                {"grid": {"type": "hex", "density": 10}, "ops": [{"op": "circle", "center": [0.5, 0.5], "radius": 0.3}]}
            ]}}),
        );
        assert_eq!(r["result"]["isError"], false);
        let content = r["result"]["content"].as_array().unwrap();
        let t = content[0]["text"].as_str().unwrap();
        assert!(t.contains("案 1:") && t.contains("#ff0000") && t.contains("案 2: グリッド hex"));
        assert_eq!(content[1]["type"], "image");
        let png = crate::common::base64_decode(content[1]["data"].as_str().unwrap()).unwrap();
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!((img.width(), img.height()), (2 * 96 + 3 * 8, 96 + 2 * 8));
        assert_eq!(s.doc, before);

        for bad in [json!([]), json!([{"ops": [{"op": "nope"}]}]), json!("x")] {
            let r = call(
                &mut s,
                2,
                "tools/call",
                json!({"name": "compare_recipes", "arguments": {"variants": bad}}),
            );
            assert_eq!(r["result"]["isError"], true, "{bad}");
        }
    }

    #[test]
    fn out_of_range_numbers_are_clamped_with_a_warning() {
        let mut s = Session::new(None);
        let text_of = |r: &Value| -> String {
            r["result"]["content"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|c| c["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let r = call(
            &mut s,
            1,
            "tools/call",
            json!({"name": "new_document", "arguments": {"grid_type": "rings", "density": 999}}),
        );
        assert_eq!(s.doc.grid.density, 32);
        assert!(text_of(&r).starts_with("警告: density 999 は範囲外のため 32 にしました"));

        let r = call(
            &mut s,
            2,
            "tools/call",
            json!({"name": "render_preview", "arguments": {"size": 10}}),
        );
        assert!(text_of(&r).contains("警告: size 10 は範囲外のため 16 にしました"));

        let r = call(
            &mut s,
            3,
            "tools/call",
            json!({"name": "describe", "arguments": {"text_size": 500}}),
        );
        assert!(text_of(&r).contains("警告: text_size 500 は範囲外のため 96 にしました"));

        let dir = std::env::temp_dir().join(format!("gridmon-clamp-{}", std::process::id()));
        let path = dir.join("tiny.png");
        let r = call(
            &mut s,
            4,
            "tools/call",
            json!({"name": "export", "arguments": {"path": path.to_string_lossy(), "size": 0}}),
        );
        assert_eq!(r["result"]["isError"], false);
        assert!(text_of(&r).contains("警告: size 0 は範囲外のため 16 にしました"));
        let _ = std::fs::remove_dir_all(&dir);

        // 範囲内なら警告は付かない
        let r = call(
            &mut s,
            5,
            "tools/call",
            json!({"name": "new_document", "arguments": {"grid_type": "square", "density": 64}}),
        );
        assert!(!text_of(&r).contains("警告"));
    }

    #[test]
    fn integer_and_bool_arguments_are_strict() {
        let a = json!({"n": 16, "f": 16.0, "s": " 24 ", "neg": -1, "frac": 1.5, "word": "abc", "b": true, "bs": "false", "bn": 1});
        assert_eq!(arg_u64(&a, "n").unwrap(), Some(16));
        assert_eq!(arg_u64(&a, "f").unwrap(), Some(16));
        assert_eq!(arg_u64(&a, "s").unwrap(), Some(24));
        assert_eq!(arg_u64(&a, "none").unwrap(), None);
        for k in ["neg", "frac", "word", "b"] {
            assert!(arg_u64(&a, k).is_err(), "{k}");
        }
        assert_eq!(arg_bool(&a, "b").unwrap(), Some(true));
        assert_eq!(arg_bool(&a, "bs").unwrap(), Some(false));
        assert!(arg_bool(&a, "bn").is_err());

        let mut s = Session::new(None);
        let r = call(
            &mut s,
            1,
            "tools/call",
            json!({"name": "new_document", "arguments": {"density": "16"}}),
        );
        assert_eq!(r["result"]["isError"], false);
        assert_eq!(s.doc.grid.density, 16);
        let r = call(
            &mut s,
            2,
            "tools/call",
            json!({"name": "new_document", "arguments": {"density": -5}}),
        );
        assert_eq!(r["result"]["isError"], true);
        assert_eq!(s.doc.grid.density, 16, "エラーのときは文書を変えない");
    }

    #[test]
    fn trace_image_from_base64_and_undo() {
        let img = image::RgbaImage::from_fn(40, 40, |x, _| {
            if x < 20 {
                image::Rgba([0, 128, 0, 255])
            } else {
                image::Rgba([255, 255, 255, 255])
            }
        });
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let mut s = Session::new(None);
        let res = call(
            &mut s,
            1,
            "tools/call",
            json!({"name": "trace_image", "arguments": {
                "data": format!("data:image/png;base64,{}", base64(&png)),
                "grid_type": "square",
                "density": 10,
                "colors": 2
            }}),
        );
        assert_eq!(res["result"]["isError"], false, "{res}");
        let content = res["result"]["content"].as_array().unwrap();
        assert_eq!(content[1]["type"], "image");
        assert_eq!(s.doc.grid.density, 10);
        assert_eq!(s.doc.fills.len(), 50);
        assert!(s.doc.fills.values().all(|c| c == "#008000"));

        call(
            &mut s,
            2,
            "tools/call",
            json!({"name": "undo", "arguments": {}}),
        );
        assert!(s.doc.fills.is_empty());
        assert_eq!(s.doc.grid.density, 8);

        let none = call(
            &mut s,
            3,
            "tools/call",
            json!({"name": "trace_image", "arguments": {}}),
        );
        assert_eq!(none["result"]["isError"], true);
    }

    #[test]
    fn jsonrpc_validation_and_nested_batch_rejected() {
        let mut s = Session::new(None);
        let r = handle_message(&mut s, &json!([])).unwrap();
        assert_eq!(r["error"]["code"], -32600);
        let r = handle_message(&mut s, &json!([[1]])).unwrap();
        assert_eq!(r[0]["error"]["code"], -32600);
        let r = handle_message(&mut s, &json!({"jsonrpc": "2.0", "id": 1})).unwrap();
        assert_eq!(r["error"]["code"], -32600);
        let r = handle_message(&mut s, &json!({"id": 1, "method": "ping"})).unwrap();
        assert_eq!(r["error"]["code"], -32600);
    }

    #[test]
    fn undo_restores_session_path_and_workspace_root_blocks_escape() {
        let dir = std::env::temp_dir().join(format!("gridmon-mcp-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut s = Session::new(Some(dir.clone()));

        // ルート外パスは拒否される
        let outside = call(
            &mut s,
            1,
            "tools/call",
            json!({"name": "save_document", "arguments": {"path": "../escape.json"}}),
        );
        assert_eq!(outside["result"]["isError"], true);

        // ルート内保存 → new_document → undo で path も復元される
        let inside = call(
            &mut s,
            2,
            "tools/call",
            json!({"name": "save_document", "arguments": {"path": "ok.json"}}),
        );
        assert_eq!(inside["result"]["isError"], false, "{inside}");
        let saved_path = s.path.clone().expect("path saved");

        call(
            &mut s,
            3,
            "tools/call",
            json!({"name": "new_document", "arguments": {}}),
        );
        assert!(s.path.is_none());

        call(
            &mut s,
            4,
            "tools/call",
            json!({"name": "undo", "arguments": {}}),
        );
        assert_eq!(s.path, Some(saved_path));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
