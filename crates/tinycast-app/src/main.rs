mod app_core;
mod color_picker;
mod d2d_palette;
mod hud;
mod notes_window;
mod settings_win;
mod tray;

use app_core::{ActionOutcome, AppCore, AppMode, PaletteRowSummary, PreviewCard};
use serde::Serialize;
use std::path::PathBuf;
use tinycast_core::dictation::{format_insertion, DictationReply, DictationRequest};
use tinycast_win32::clipboard::extract_image_ocr;
use tinycast_win32::dpi::enable_per_monitor_v2_dpi;
use tinycast_win32::file_search::crawl_roots;
use tinycast_win32::process_link::{
    app_data_dir, read_stdin_frame, send_single_instance_command, write_stdout_frame, IPC_PIPE_NAME,
};

#[derive(Serialize)]
struct CliOutput {
    mode: String,
    query: String,
    preview: Option<PreviewCard>,
    results: Vec<PaletteRowSummary>,
}

fn main() {
    enable_per_monitor_v2_dpi();
    let args: Vec<String> = std::env::args().skip(1).collect();

    if let Some(role) = arg_value(&args, "--role") {
        std::process::exit(run_role(&role, &args));
    }

    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_usage();
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--cli") {
        let json_mode = args.iter().any(|a| a == "--json");
        let execute = args.iter().any(|a| a == "--exec");
        let mode_arg = arg_value(&args, "--mode");
        let query_parts: Vec<&str> = args[pos + 1..]
            .iter()
            .filter(|a| !a.starts_with("--"))
            .map(String::as_str)
            .collect();
        let query = query_parts.join(" ");
        std::process::exit(run_cli(&query, mode_arg.as_deref(), execute, json_mode));
    }

    let deeplink = arg_value(&args, "--deeplink").or_else(|| {
        args.iter()
            .find(|a| a.starts_with("tinycast://"))
            .cloned()
    });
    let background = args.iter().any(|a| a == "--background");

    // Forward to already-running instance via Named Pipe if present
    if let Some(ref link) = deeplink {
        if send_single_instance_command(IPC_PIPE_NAME, link).is_ok() {
            return;
        }
    } else if !background && send_single_instance_command(IPC_PIPE_NAME, "show").is_ok() {
        return;
    }

    if let Err(err) = d2d_palette::run_palette_app(app_data_dir(), background, deeplink) {
        eprintln!("Tinycast startup failed: {err}");
        std::process::exit(1);
    }
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    let prefix = format!("{flag}=");
    for (i, a) in args.iter().enumerate() {
        if let Some(val) = a.strip_prefix(&prefix) {
            return Some(val.to_string());
        }
        if a == flag {
            return args.get(i + 1).cloned();
        }
    }
    None
}

fn run_role(role: &str, args: &[String]) -> i32 {
    match role {
        "clipboard-text-helper" => {
            let Some(path) = arg_value(args, "--input") else {
                eprintln!("Usage: tinycast --role=clipboard-text-helper --input <image_path>");
                return 2;
            };
            match extract_image_ocr(&PathBuf::from(path)) {
                Ok(text) => {
                    println!("{text}");
                    0
                }
                Err(e) => {
                    eprintln!("OCR failed: {e}");
                    1
                }
            }
        }
        "file-index-helper" => {
            let root = arg_value(args, "--root")
                .map(PathBuf::from)
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            let files = crawl_roots(&[root], false, &["node_modules".into(), "target".into(), ".git".into()], 5_000);
            match serde_json::to_string_pretty(&files) {
                Ok(json) => {
                    println!("{json}");
                    0
                }
                Err(e) => {
                    eprintln!("Serialize error: {e}");
                    1
                }
            }
        }
        "dictation-helper" => {
            // Length-prefixed PipeFraming worker compatible with ChildProcessLink
            while let Ok(Some(req)) = read_stdin_frame::<DictationRequest>() {
                let reply = match req {
                    DictationRequest::Load { model_id } => {
                        let _ = model_id;
                        DictationReply::Ready
                    }
                    DictationRequest::Transcribe { samples_b64_len } => {
                        let formatted = format_insertion(
                            &format!("[dictation ready: {samples_b64_len} bytes; configure local Whisper backend]"),
                            None,
                            false,
                        );
                        DictationReply::Transcript { text: formatted }
                    }
                    DictationRequest::Unload => break,
                };
                if write_stdout_frame(&reply).is_err() {
                    break;
                }
            }
            0
        }
        "settings" => match settings_win::open_settings_window(app_data_dir(), true, None, 0) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        "color-sampler" => match color_picker::run_color_sampler() {
            Ok(Some(picked)) => {
                println!("{}", serde_json::to_string(&picked).unwrap_or(picked.hex));
                0
            }
            Ok(None) => 1,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        other => {
            eprintln!("Unknown role: {other}");
            2
        }
    }
}

fn run_cli(query: &str, mode_arg: Option<&str>, execute: bool, json_mode: bool) -> i32 {
    let mut core = AppCore::open(app_data_dir(), false);
    if let Some(m) = mode_arg {
        match m.to_ascii_lowercase().as_str() {
            "clipboard" => core.switch_mode(AppMode::Clipboard),
            "emoji" => core.switch_mode(AppMode::Emoji),
            "dict" | "dictionary" => core.switch_mode(AppMode::Dictionary),
            "files" => core.switch_mode(AppMode::FileSearch),
            "windows" => core.switch_mode(AppMode::WindowSwitcher),
            "menus" => core.switch_mode(AppMode::MenuSearch),
            "snippets" => core.switch_mode(AppMode::Snippets),
            "calc" => core.switch_mode(AppMode::CalculatorHistory),
            "ai" => core.switch_mode(AppMode::QuickAi),
            "meetings" => core.switch_mode(AppMode::Meetings),
            _ => {}
        }
    }
    if query.starts_with("tinycast://") {
        let _ = core.handle_deeplink(query);
    } else if !query.is_empty() {
        core.set_query(query);
    }

    let mut exec_status: Option<String> = None;
    if execute && !core.rows.is_empty() {
        exec_status = Some(match core.execute_selected(false) {
            ActionOutcome::HideAndStatus(target) => format!("launched:{target}"),
            ActionOutcome::SwitchMode(m) => format!("mode:{}", m.title()),
            ActionOutcome::Hud(fb) => format!("hud:{fb:?}"),
            ActionOutcome::PreviewUpdated => "preview-updated".to_string(),
            other => format!("{other:?}"),
        });
    }

    let summaries: Vec<PaletteRowSummary> = core.rows.iter().take(12).map(|r| r.summary()).collect();
    if json_mode {
        let out = CliOutput {
            mode: core.mode.title().to_string(),
            query: core.query.clone(),
            preview: core.preview.clone(),
            results: summaries,
        };
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    } else {
        println!("[{}] query=\"{}\"", core.mode.title(), core.query);
        if let Some(status) = exec_status {
            println!("  EXECUTED: {status}");
        }
        if let Some(ref card) = core.preview {
            println!("  PREVIEW: {} ({})", card.heading, card.body);
        }
        for (idx, r) in summaries.iter().enumerate() {
            println!("  {}. [{}] {} - {}", idx + 1, r.badge, r.title, r.subtitle);
        }
    }
    0
}

fn print_usage() {
    println!("Tinycast for Windows (Rust + Win32/WinRT + Direct2D)");
    println!("Usage:");
    println!("  tinycast [--background | tinycast://...]");
    println!("  tinycast --role=<settings|color-sampler|clipboard-text-helper|file-index-helper|dictation-helper>");
    println!("  tinycast --cli [--json] [--mode=<emoji|dict|clipboard|files|windows|snippets|calc|ai|meetings>] [--exec] <query>");
}
