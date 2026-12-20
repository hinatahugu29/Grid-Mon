//! Grid-Mon のコマンドラインツール。AI エージェントやスクリプトから図を作るための入口。
//!
//! ```text
//! grid-mon-cli apply <recipe.json|-> [--base <doc>] [-o <doc>] [--svg <path>] [--png <path>]
//! grid-mon-cli render <doc> [--svg <path>] [--png <path>]
//! grid-mon-cli inspect <doc> [--text-size N]
//! grid-mon-cli guide
//! grid-mon-cli mcp
//! ```

mod common;
mod mcp;

use std::path::PathBuf;
use std::process::ExitCode;

use gridmark_core::document::Document;
use gridmark_core::script::{Recipe, apply_recipe};

use common::{ExportSettings, export_png, export_svg, read_input, report_text, summary};

const USAGE: &str = "\
Grid-Mon CLI — レシピ（操作スクリプト）から図を作る・確認する

使い方:
  grid-mon-cli apply <recipe.json | -> [オプション]
      レシピを適用する。--base がなければ新しい文書（四角 8）から始める
  grid-mon-cli render <doc.json> [--svg <path>] [--png <path>] [--size N] [--trim]
      保存ファイルを SVG / PNG に書き出す
  grid-mon-cli inspect <doc.json> [--text-size N]
      文書の要約と文字の図を表示する
  grid-mon-cli guide
      AI 向けの説明書（レシピの書き方）を表示する
  grid-mon-cli mcp
      MCP サーバーとして起動する（標準入出力）

apply のオプション:
  --base <doc.json>   既存の保存ファイルに追加で描く
  -o, --out <path>    結果を保存ファイル（Grid-Mon で開ける JSON）として書き出す
  --svg <path>        SVG を書き出す
  --png <path>        PNG を書き出す（--size で一辺のピクセル数、既定 1024）
  --trim              書き出しを塗った範囲に合わせて切り抜く
  --text-size N       結果の文字の図の大きさ（0 で表示しない）
  --strict            警告があれば終了コード 2 で終わる
";

struct Args {
    positional: Vec<String>,
    base: Option<String>,
    out: Option<PathBuf>,
    svg: Option<PathBuf>,
    png: Option<PathBuf>,
    export: ExportSettings,
    text_size: Option<usize>,
    strict: bool,
}

fn parse_args(raw: &[String]) -> Result<Args, String> {
    let mut a = Args {
        positional: Vec::new(),
        base: None,
        out: None,
        svg: None,
        png: None,
        export: ExportSettings::default(),
        text_size: None,
        strict: false,
    };
    let mut it = raw.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{name} の後に値が必要です"))
        };
        match arg.as_str() {
            "--base" => a.base = Some(value("--base")?),
            "-o" | "--out" => a.out = Some(value("--out")?.into()),
            "--svg" => a.svg = Some(value("--svg")?.into()),
            "--png" => a.png = Some(value("--png")?.into()),
            "--size" => {
                a.export.size = value("--size")?
                    .parse()
                    .map_err(|_| "--size は整数で指定してください".to_string())?;
            }
            "--text-size" => {
                a.text_size = Some(
                    value("--text-size")?
                        .parse()
                        .map_err(|_| "--text-size は整数で指定してください".to_string())?,
                );
            }
            "--trim" => a.export.trim = true,
            "--strict" => a.strict = true,
            s if s.starts_with("--") => return Err(format!("不明なオプション: {s}")),
            _ => a.positional.push(arg.clone()),
        }
    }
    Ok(a)
}

fn write_outputs(doc: &Document, a: &Args) -> Result<Vec<String>, String> {
    let mut written = Vec::new();
    if let Some(p) = &a.out {
        doc.save_to_file(p)?;
        written.push(format!("保存: {}", p.display()));
    }
    if let Some(p) = &a.svg {
        export_svg(doc, p, a.export)?;
        written.push(format!("SVG: {}", p.display()));
    }
    if let Some(p) = &a.png {
        export_png(doc, p, a.export)?;
        written.push(format!("PNG: {}", p.display()));
    }
    Ok(written)
}

fn run(raw: Vec<String>) -> Result<ExitCode, String> {
    let Some((cmd, rest)) = raw.split_first() else {
        print!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    };
    match cmd.as_str() {
        "mcp" => {
            mcp::serve();
            Ok(ExitCode::SUCCESS)
        }
        "guide" => {
            print!("{}", common::GUIDE);
            Ok(ExitCode::SUCCESS)
        }
        "help" | "-h" | "--help" => {
            print!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        "apply" => {
            let a = parse_args(rest)?;
            let [recipe_path] = a.positional.as_slice() else {
                return Err("apply にはレシピのファイル（または -）を 1 つ指定してください".into());
            };
            let recipe = Recipe::from_json_str(&read_input(recipe_path)?)?;
            let mut doc = match &a.base {
                Some(p) => Document::load_from_file(p.as_ref())?,
                None => Document::default(),
            };
            let report = apply_recipe(&mut doc, &recipe);
            // 出力先が途中で閉じられても成果物は残るよう、先にファイルを書き出す
            let written = write_outputs(&doc, &a)?;
            print!("{}", report_text(&report));
            let text_size = a.text_size.unwrap_or(0);
            if a.text_size != Some(0) {
                println!();
                print!("{}", summary(&doc, text_size));
            }
            if written.is_empty() {
                eprintln!(
                    "注意: -o / --svg / --png のいずれも指定されていないため、結果は保存されていません"
                );
            }
            for w in written {
                println!("{w}");
            }
            Ok(if a.strict && !report.warnings.is_empty() {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            })
        }
        "render" => {
            let a = parse_args(rest)?;
            let [doc_path] = a.positional.as_slice() else {
                return Err("render には保存ファイルを 1 つ指定してください".into());
            };
            let doc = Document::load_from_file(doc_path.as_ref())?;
            if a.svg.is_none() && a.png.is_none() {
                return Err("--svg または --png を指定してください".into());
            }
            for w in write_outputs(&doc, &a)? {
                println!("{w}");
            }
            Ok(ExitCode::SUCCESS)
        }
        "inspect" => {
            let a = parse_args(rest)?;
            let [doc_path] = a.positional.as_slice() else {
                return Err("inspect には保存ファイルを 1 つ指定してください".into());
            };
            let doc = Document::load_from_file(doc_path.as_ref())?;
            print!("{}", summary(&doc, a.text_size.unwrap_or(0)));
            Ok(ExitCode::SUCCESS)
        }
        other => Err(format!("不明なコマンド: {other}\n\n{USAGE}")),
    }
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    match run(raw) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("エラー: {msg}");
            ExitCode::FAILURE
        }
    }
}
