//! Grid-Mon のコマンドラインツール。AI エージェントやスクリプトから図を作るための入口。
//!
//! ```text
//! grid-mon-cli apply <recipe.json|-> [--base <doc>] [-o <doc>] [--svg <path>] [--png <path>]
//! grid-mon-cli render <doc> [--svg <path>] [--png <path>]
//! grid-mon-cli inspect <doc> [--text-size N]
//! grid-mon-cli trace <image> [--type T] [--density N] [--colors N] [-o <doc>] [--png <path>]
//! grid-mon-cli guide
//! grid-mon-cli mcp
//! ```

mod common;
mod mcp;

use std::path::PathBuf;
use std::process::ExitCode;

use gridmark_core::document::Document;
use gridmark_core::script::{Recipe, apply_recipe};

use common::{
    ExportSettings, MAX_EXPORT_SIZE, TraceRequest, export_favicon, export_kit, export_png, export_svg,
    load_image, parse_palette, read_input, report_text, summary, trace_into,
};

const USAGE: &str = "\
Grid-Mon CLI — レシピ（操作スクリプト）から図を作る・確認する

使い方:
  grid-mon-cli apply <recipe.json | -> [オプション]
      レシピを適用する。--base がなければ新しい文書（四角 8）から始める
  grid-mon-cli render <doc.json> [--svg <path>] [--png <path>] [--size N] [--trim]
      保存ファイルを SVG / PNG に書き出す
  grid-mon-cli inspect <doc.json> [--text-size N]
      文書の要約と文字の図を表示する
  grid-mon-cli trace <image.png|jpg|webp|bmp> [オプション]
      画像（画像生成 AI の絵など）をグリッドへトレースする。--base がなければ新しい文書から始める
  grid-mon-cli guide
      AI 向けの説明書（レシピの書き方）を表示する
  grid-mon-cli mcp [--workspace-root <dir>]
      MCP サーバーとして起動する（標準入出力）。--workspace-root（または環境変数 GRID_MON_WORKSPACE_ROOT）で読み書きをそのディレクトリ配下に制限できる。登録方法は docs/mcp-setup.md
  grid-mon-cli --version
      版を表示する

apply のオプション:
  --base <doc.json>   既存の保存ファイルに追加で描く
  -o, --out <path>    結果を保存ファイル（Grid-Mon で開ける JSON）として書き出す
  --svg <path>        SVG を書き出す
  --png <path>        PNG を書き出す（--size で一辺のピクセル数、16〜8192、既定 1024）
  --favicon-dir <dir> favicon.ico と各サイズ PNG 一式を指定ディレクトリへ書き出す
  --kit-dir <dir>     ロゴのバリエーション一式（カラー・白地・単色の黒・単色の白・黒地に白。
                      SVG と PNG）を指定ディレクトリへ書き出す
  --trim / --no-trim  書き出しを塗った範囲に合わせて切り抜く／切り抜かない
  --padding <0..0.5>  トリム時の余白割合（既定は文書設定または 0.1）
  --corner <0..4.0>   角丸・フィレット半径（セル一辺に対する倍率）
  --corner-style <s>  角の形状（round / chamfer）
  --corner-target <t> 角の対象（both / outer / inner）
  --gap <0..0.4>      セル間の隙間割合
  --merge / --no-merge 同色セル結合を有効／無効にする
  --layer-groups      SVG を表示中レイヤーごとに <g> でグループ分けして書き出す
  --smooth <m>        外殻スムージング方式（off / diagonal / curve）
  --smooth-scope <s>  スムージング範囲（outer=外殻のみ / all=全体）
  --smooth-strength N スムージング強さ（0.0〜1.0、既定 0.5）
  --text-size N       結果の文字の図の大きさ（0 で表示しない、最大 96）
  --strict            警告があれば終了コード 2 で終わる

trace のオプション（-o / --svg / --png / --favicon-dir / --kit-dir / --size / --trim / --base / --text-size / --strict も使える）:
  --type <種類>       グリッドの種類（square / hex / polar など。既定は文書のまま＝新規なら square）
  --density N         密度（上限は種類ごと。四角・六角形は 256 まで）
  --colors N          減色後の色数（既定 6、0 で減色しない）
  --palette <色,...>  指定した色だけに合わせる（例: \"#111827,#f59e0b,#ffffff\"）
  --keep-white        白に近い背景も塗る（既定では塗らない）
  --new-layer         編集中のレイヤーの上に新しいレイヤーを足してトレースする（--base の絵を残す）
";

struct Args {
    positional: Vec<String>,
    base: Option<String>,
    out: Option<PathBuf>,
    svg: Option<PathBuf>,
    png: Option<PathBuf>,
    favicon_dir: Option<PathBuf>,
    kit_dir: Option<PathBuf>,
    export: ExportSettings,
    text_size: Option<usize>,
    strict: bool,
    trace: TraceRequest,
}

fn parse_finite_f64(raw: &str, err_msg: &str) -> Result<f64, String> {
    raw.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| err_msg.to_string())
}

fn parse_args(raw: &[String]) -> Result<Args, String> {
    let mut a = Args {
        positional: Vec::new(),
        base: None,
        out: None,
        svg: None,
        png: None,
        favicon_dir: None,
        kit_dir: None,
        export: ExportSettings::default(),
        text_size: None,
        strict: false,
        trace: TraceRequest::default(),
    };
    let mut it = raw.iter();
    let mut after_double_dash = false;
    while let Some(arg) = it.next() {
        if after_double_dash {
            a.positional.push(arg.clone());
            continue;
        }
        if arg == "--" {
            after_double_dash = true;
            continue;
        }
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
            "--favicon-dir" => a.favicon_dir = Some(value("--favicon-dir")?.into()),
            "--kit-dir" => a.kit_dir = Some(value("--kit-dir")?.into()),
            "--size" => {
                let s: u32 = value("--size")?
                    .parse()
                    .map_err(|_| "--size は整数で指定してください".to_string())?;
                a.export.size = s.clamp(16, MAX_EXPORT_SIZE);
                if a.export.size != s {
                    eprintln!(
                        "警告: --size {s} は範囲外のため {} にしました（16〜{MAX_EXPORT_SIZE}）",
                        a.export.size
                    );
                }
            }
            "--text-size" => {
                let n: usize = value("--text-size")?
                    .parse()
                    .map_err(|_| "--text-size は整数で指定してください".to_string())?;
                if n > 96 {
                    eprintln!("警告: --text-size {n} は範囲外のため 96 にしました（0〜96）");
                }
                a.text_size = Some(n.min(96));
            }
            "--trim" => a.export.trim = Some(true),
            "--no-trim" => a.export.trim = Some(false),
            "--padding" => {
                a.export.padding = Some(parse_finite_f64(
                    &value("--padding")?,
                    "--padding は有限な数値（0〜0.5）で指定してください",
                )?);
            }
            "--gap" => {
                a.export.gap = Some(parse_finite_f64(
                    &value("--gap")?,
                    "--gap は有限な数値（0〜0.4）で指定してください",
                )?);
            }
            "--corner" => {
                a.export.corner = Some(parse_finite_f64(
                    &value("--corner")?,
                    "--corner は有限な数値（0〜4.0）で指定してください",
                )?);
            }
            "--corner-style" => {
                let v = value("--corner-style")?;
                a.export.corner_style = Some(
                    serde_json::from_value(serde_json::Value::String(v.clone()))
                        .map_err(|_| format!("--corner-style {v} は使えません（round / chamfer）"))?,
                );
            }
            "--corner-target" => {
                let v = value("--corner-target")?;
                a.export.corner_target = Some(
                    serde_json::from_value(serde_json::Value::String(v.clone())).map_err(|_| {
                        format!("--corner-target {v} は使えません（both / outer / inner）")
                    })?,
                );
            }
            "--no-merge" => a.export.merge_same_color = Some(false),
            "--merge" => a.export.merge_same_color = Some(true),
            "--layer-groups" => a.export.layer_groups = Some(true),
            "--smooth" => {
                let v = value("--smooth")?;
                a.export.smooth_mode = Some(
                    serde_json::from_value(serde_json::Value::String(v.clone())).map_err(|_| {
                        format!("--smooth {v} は使えません（off / diagonal / curve）")
                    })?,
                );
            }
            "--smooth-scope" => {
                let v = value("--smooth-scope")?;
                a.export.smooth_scope = Some(
                    serde_json::from_value(serde_json::Value::String(v.clone()))
                        .map_err(|_| format!("--smooth-scope {v} は使えません（outer / all）"))?,
                );
            }
            "--smooth-strength" => {
                a.export.smooth_strength = Some(parse_finite_f64(
                    &value("--smooth-strength")?,
                    "--smooth-strength は有限な数値（0〜1）で指定してください",
                )?);
            }
            "--type" => {
                let v = value("--type")?;
                a.trace.grid_type = Some(
                    serde_json::from_value(serde_json::Value::String(v.clone()))
                        .map_err(|_| format!("グリッドの種類 {v} はありません"))?,
                );
            }
            "--density" => {
                a.trace.density = Some(
                    value("--density")?
                        .parse()
                        .map_err(|_| "--density は整数で指定してください".to_string())?,
                );
            }
            "--colors" => {
                a.trace.colors = value("--colors")?
                    .parse()
                    .map_err(|_| "--colors は整数で指定してください".to_string())?;
            }
            "--palette" => {
                a.trace.palette = Some(parse_palette(value("--palette")?.split(','))?);
            }
            "--keep-white" => a.trace.ignore_white = false,
            "--new-layer" => a.trace.new_layer = true,
            "--strict" => a.strict = true,
            s if s.starts_with('-') && s != "-" => return Err(format!("不明なオプション: {s}")),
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
    if let Some(dir) = &a.favicon_dir {
        let files = export_favicon(doc, dir, a.export)?;
        written.push(format!("favicon ({} ファイル): {}", files.len(), dir.display()));
    }
    if let Some(dir) = &a.kit_dir {
        let files = export_kit(doc, dir, a.export)?;
        written.push(format!("バリエーション一式 ({} ファイル): {}", files.len(), dir.display()));
    }
    Ok(written)
}

fn finalize_doc_command(
    doc: &Document,
    a: &Args,
    report_body: &str,
    has_warnings: bool,
) -> Result<ExitCode, String> {
    // 出力先が途中で閉じられても成果物は残るよう、先にファイルを書き出す
    let written = write_outputs(doc, a)?;
    print!("{report_body}");
    let text_size = a.text_size.unwrap_or(0);
    if a.text_size != Some(0) {
        println!();
        print!("{}", summary(doc, text_size));
    }
    if written.is_empty() {
        eprintln!(
            "注意: -o / --svg / --png / --favicon-dir / --kit-dir のいずれも指定されていないため、結果は保存されていません"
        );
    }
    for w in written {
        println!("{w}");
    }
    Ok(if a.strict && has_warnings {
        ExitCode::from(2)
    } else {
        ExitCode::SUCCESS
    })
}

fn parse_mcp_root(rest: &[String]) -> Result<Option<PathBuf>, String> {
    let mut root: Option<PathBuf> = std::env::var_os("GRID_MON_WORKSPACE_ROOT")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--workspace-root" => {
                let p = it
                    .next()
                    .ok_or_else(|| "--workspace-root の後にディレクトリを指定してください".to_string())?;
                root = Some(PathBuf::from(p));
            }
            other => return Err(format!("mcp の不明なオプション: {other}")),
        }
    }
    Ok(root)
}

fn run(raw: Vec<String>) -> Result<ExitCode, String> {
    let Some((cmd, rest)) = raw.split_first() else {
        print!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    };
    match cmd.as_str() {
        "mcp" => {
            let root = parse_mcp_root(rest)?;
            mcp::serve(root)?;
            Ok(ExitCode::SUCCESS)
        }
        "guide" => {
            print!("{}", common::GUIDE);
            Ok(ExitCode::SUCCESS)
        }
        "version" | "-V" | "--version" => {
            println!("grid-mon-cli {}", env!("CARGO_PKG_VERSION"));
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
            let recipe = Recipe::from_ai_text(&read_input(recipe_path)?)?;
            let mut doc = match &a.base {
                Some(p) => Document::load_from_file(p.as_ref())?,
                None => Document::default(),
            };
            let report = apply_recipe(&mut doc, &recipe);
            finalize_doc_command(&doc, &a, &report_text(&report), !report.warnings.is_empty())
        }
        "trace" => {
            let a = parse_args(rest)?;
            let [image_path] = a.positional.as_slice() else {
                return Err("trace には画像ファイル（PNG / JPEG / WebP / BMP）を 1 つ指定してください".into());
            };
            let (rgba, w, h) = load_image(image_path.as_ref())?;
            let mut doc = match &a.base {
                Some(p) => Document::load_from_file(p.as_ref())?,
                None => Document::default(),
            };
            let result = trace_into(&mut doc, &rgba, w, h, &a.trace)?;
            finalize_doc_command(&doc, &a, &result.text(), !result.warnings.is_empty())
        }
        "render" => {
            let a = parse_args(rest)?;
            let [doc_path] = a.positional.as_slice() else {
                return Err("render には保存ファイルを 1 つ指定してください".into());
            };
            let doc = Document::load_from_file(doc_path.as_ref())?;
            if a.svg.is_none() && a.png.is_none() && a.favicon_dir.is_none() && a.kit_dir.is_none() {
                return Err("--svg / --png / --favicon-dir / --kit-dir のいずれかを指定してください".into());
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
