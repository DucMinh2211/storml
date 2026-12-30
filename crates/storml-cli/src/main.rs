//! `storml` CLI: `check`, `build`, `play`, `lsp`, `init`.

mod repl;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use storml_api::StoryHost;
use storml_check::check_project;
use storml_ir::compile;
use storml_lsp::LspServer;
use storml_syntax::{format_document, Diagnostic, Outcome, Severity, Value};
use storml_vm::{PushResult, RollMode, Session, Status, StepResult};
use storml_world::Project;

const RED: &str = "\x1b[31m";
const YELLOW: &str = "\x1b[33m";
const GREEN: &str = "\x1b[32m";
const CYAN: &str = "\x1b[36m";
const MAGENTA: &str = "\x1b[35m";
const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        print_help();
        return ExitCode::SUCCESS;
    };
    let rest = &args[1..];
    match cmd {
        "help" | "-h" | "--help" => {
            print_help();
            ExitCode::SUCCESS
        }
        "check" => cmd_check(rest),
        "build" => cmd_build(rest),
        "fmt" => cmd_fmt(rest),
        "locale" | "l10n" => cmd_l10n(rest),
        "play" => cmd_play(rest),
        "tui" => cmd_tui(rest),
        "studio" => cmd_studio(rest),
        "lsp" => cmd_lsp(rest),
        "serve" => cmd_serve(rest),
        "init" => cmd_init(rest),
        other => {
            eprintln!("{RED}error:{RESET} unknown command `{other}`\n");
            print_help();
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "{BOLD}storml{RESET} {} — Story Markup Language CLI & LSP\n\n\
         {BOLD}USAGE:{RESET}\n  \
           storml check <path>                         Parse and static-check a story folder or file\n  \
           storml build <path> [-o story.ir.json]      Compile story (+ locales/*.toml) to JSON IR\n  \
           storml fmt   <path> [--check]               Format .storml / .storml.md files canonically\n  \
           storml locale extract <path> --lang <code>  Extract/merge locales/<code>.toml for translation\n  \
           storml locale export  <path> --lang <code> [--format csv|po] [-o file]\n                                              Export strings to CSV (Sheets/Excel) or Gettext .po\n  \
           storml locale import  <path> --lang <code> <file.csv|file.po>\n                                              Import translated CSV or .po back into locales/<code>.toml\n  \
           storml locale status  <path>                Show translation coverage across locales\n  \
           storml play  <path> [--entry <node>] [--lang <code>] [--manual-roll]\n                                              Play story interactively in the terminal\n  \
           storml tui   <path> [--theme dark|light]    Launch interactive TUI editor & live playtester\n  \
           storml studio <path> [--port 7878]          Launch StorML Studio GUI server (Graph + Locale + Playtest)\n  \
           storml lsp   [--lang en|vi]                 Start Language Server (stdio) for Neovim / VS Code\n  \
           storml serve <path> [--port 7878 | --stdio] Start Engine API server (HTTP REST or stdio RPC)\n  \
           storml init  <dir>                          Scaffold a minimal StorML project",
        env!("CARGO_PKG_VERSION")
    );
}

fn cmd_check(args: &[String]) -> ExitCode {
    let path = args.first().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let proj = match Project::load(&path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{RED}error:{RESET} {e}");
            return ExitCode::FAILURE;
        }
    };
    let res = check_project(&proj);
    for d in &res.diagnostics {
        print_diag(&proj, d);
    }
    let errs = res.diagnostics.iter().filter(|d| d.severity == Severity::Error).count();
    let warns = res.diagnostics.iter().filter(|d| d.severity == Severity::Warning).count();
    if errs == 0 {
        println!(
            "{GREEN}ok{RESET}: {} file(s), {} node(s), {errs} error(s), {warns} warning(s)",
            proj.files.len(),
            proj.node_count()
        );
        ExitCode::SUCCESS
    } else {
        eprintln!("{RED}failed{RESET}: {errs} error(s), {warns} warning(s)");
        ExitCode::FAILURE
    }
}

fn cmd_build(args: &[String]) -> ExitCode {
    let mut path = PathBuf::from(".");
    let mut out = PathBuf::from("story.ir.json");
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-o" || args[i] == "--out" {
            if let Some(p) = args.get(i + 1) {
                out = PathBuf::from(p);
                i += 2;
                continue;
            }
        } else {
            path = PathBuf::from(&args[i]);
        }
        i += 1;
    }
    let proj = match Project::load(&path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{RED}error:{RESET} {e}");
            return ExitCode::FAILURE;
        }
    };
    let res = check_project(&proj);
    for d in &res.diagnostics {
        print_diag(&proj, d);
    }
    if res.has_errors() {
        return ExitCode::FAILURE;
    }
    let story = compile(&proj);
    let json = serde_json::to_string_pretty(&story).unwrap();
    if let Err(e) = std::fs::write(&out, json) {
        eprintln!("{RED}error:{RESET} cannot write {}: {e}", out.display());
        return ExitCode::FAILURE;
    }
    println!("{GREEN}built{RESET} {} ({} node(s))", out.display(), story.nodes.len());
    ExitCode::SUCCESS
}

#[cfg(feature = "tui")]
fn cmd_tui(args: &[String]) -> ExitCode {
    let mut path = PathBuf::from(".");
    let mut theme = storml_tui::ThemeKind::Dark;
    let mut i = 0;
    while i < args.len() {
        if (args[i] == "--theme" || args[i] == "-t") && i + 1 < args.len() {
            theme = storml_tui::ThemeKind::parse(&args[i + 1]);
            i += 2;
        } else {
            path = PathBuf::from(&args[i]);
            i += 1;
        }
    }
    if let Err(e) = storml_tui::run(&path, theme) {
        eprintln!("{RED}error:{RESET} {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(not(feature = "tui"))]
fn cmd_tui(_args: &[String]) -> ExitCode {
    eprintln!("{RED}error:{RESET} this headless build of `storml` was compiled without the `tui` feature");
    ExitCode::FAILURE
}

fn cmd_lsp(args: &[String]) -> ExitCode {
    let mut lang = None;
    let mut i = 0;
    while i < args.len() {
        if (args[i] == "--lang" || args[i] == "-l") && i + 1 < args.len() {
            lang = Some(args[i + 1].clone());
            i += 2;
        } else {
            i += 1;
        }
    }
    let mut server = LspServer::with_lang(lang);
    if let Err(e) = server.run_stdio() {
        eprintln!("storml-lsp error: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn cmd_fmt(args: &[String]) -> ExitCode {
    let mut path = PathBuf::from(".");
    let mut check_only = false;
    for a in args {
        if a == "--check" {
            check_only = true;
        } else {
            path = PathBuf::from(a);
        }
    }
    let proj = match Project::load(&path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{RED}error:{RESET} {e}");
            return ExitCode::FAILURE;
        }
    };
    if proj.diagnostics.iter().any(|d| d.is_error()) {
        for d in &proj.diagnostics {
            print_diag(&proj, d);
        }
        return ExitCode::FAILURE;
    }
    let mut changed = 0usize;
    for (file, doc) in proj.files.iter().zip(&proj.docs) {
        let formatted = format_document(doc);
        if formatted != file.text {
            changed += 1;
            if check_only {
                println!("{YELLOW}needs format:{RESET} {}", file.rel);
            } else if let Err(e) = std::fs::write(&file.path, formatted) {
                eprintln!("{RED}error:{RESET} cannot write {}: {e}", file.rel);
                return ExitCode::FAILURE;
            } else {
                println!("{GREEN}formatted{RESET} {}", file.rel);
            }
        }
    }
    if check_only && changed > 0 {
        ExitCode::FAILURE
    } else {
        if changed == 0 {
            println!("{GREEN}ok{RESET}: {} file(s) already formatted", proj.files.len());
        }
        ExitCode::SUCCESS
    }
}

fn cmd_studio(args: &[String]) -> ExitCode {
    let mut path = PathBuf::from(".");
    let mut port: u16 = 7878;
    let mut dist: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" | "-p" => {
                if let Some(p) = args.get(i + 1).and_then(|s| s.parse().ok()) {
                    port = p;
                }
                i += 2;
            }
            "--dist" => {
                dist = args.get(i + 1).map(PathBuf::from);
                i += 2;
            }
            other => {
                path = PathBuf::from(other);
                i += 1;
            }
        }
    }
    let static_dir = dist.or_else(|| {
        let local = PathBuf::from("studio/dist");
        if local.is_dir() {
            return Some(local);
        }
        std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|p| p.join("studio-dist")))
            .filter(|p| p.is_dir())
    });
    let mut host = match StoryHost::open_tolerant(&path) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("{RED}error:{RESET} {e}");
            return ExitCode::FAILURE;
        }
    };
    let addr = format!("127.0.0.1:{port}");
    println!("{GREEN}StorML Studio{RESET} running at http://{addr}  (story: {})", path.display());
    if static_dir.is_none() {
        println!("{DIM}API-only mode (run `cd studio && npm run dev` or `npm run build` for UI){RESET}");
    }
    if let Err(e) = host.serve_http_with_static(&addr, static_dir.as_deref()) {
        eprintln!("{RED}error:{RESET} {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn cmd_serve(args: &[String]) -> ExitCode {
    let mut path = PathBuf::from(".");
    let mut port: u16 = 7878;
    let mut stdio = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--stdio" => {
                stdio = true;
                i += 1;
            }
            "--port" | "-p" => {
                if let Some(p) = args.get(i + 1).and_then(|s| s.parse().ok()) {
                    port = p;
                }
                i += 2;
            }
            other => {
                path = PathBuf::from(other);
                i += 1;
            }
        }
    }
    let mut host = match StoryHost::open(&path) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("{RED}error:{RESET} {e}");
            return ExitCode::FAILURE;
        }
    };
    if stdio {
        if let Err(e) = host.serve_stdio() {
            eprintln!("{RED}error:{RESET} {e}");
            return ExitCode::FAILURE;
        }
    } else {
        let addr = format!("127.0.0.1:{port}");
        println!("{GREEN}storml serve{RESET} listening on http://{addr} (story: {})", path.display());
        if let Err(e) = host.serve_http(&addr) {
            eprintln!("{RED}error:{RESET} {e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn cmd_init(args: &[String]) -> ExitCode {
    let dir = args.first().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("my-story"));
    if let Err(e) = std::fs::create_dir_all(dir.join("stories")) {
        eprintln!("{RED}error:{RESET} {e}");
        return ExitCode::FAILURE;
    }
    let toml = r#"[project]
name = "my-story"
entry = "intro"

[rules]
dice = "1d20"

[characters.hero]
name = "Người kể chuyện"
role = "Lữ khách"

[state.flags]
greeted = false
"#;
    let story = r#"# intro
@entry
@hub

#if !flags.greeted
  hero: Xin chào từ StorML!
  #set flags.greeted = true
#end

* [Nói thêm] -> .more
* [Kết thúc] @fallback -> END

## more
hero: Bạn có thể chạy `storml check` và `storml play` ngay trong terminal.
-> intro
"#;
    if let Err(e) = std::fs::write(dir.join("storml.toml"), toml)
        .and_then(|_| std::fs::write(dir.join("stories/intro.storml.md"), story))
    {
        eprintln!("{RED}error:{RESET} {e}");
        return ExitCode::FAILURE;
    }
    println!("{GREEN}created{RESET} StorML project in {}", dir.display());
    ExitCode::SUCCESS
}

fn cmd_l10n(args: &[String]) -> ExitCode {
    let sub = args.first().map(String::as_str).unwrap_or("status");
    let rest = if args.len() > 1 { &args[1..] } else { &[] };
    match sub {
        "extract" => {
            let mut path = PathBuf::from(".");
            let mut lang = String::from("en");
            let mut out_path: Option<PathBuf> = None;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--lang" | "-l" => {
                        if let Some(l) = rest.get(i + 1) { lang = l.clone(); }
                        i += 2;
                    }
                    "-o" | "--out" => {
                        out_path = rest.get(i + 1).map(PathBuf::from);
                        i += 2;
                    }
                    other => {
                        path = PathBuf::from(other);
                        i += 1;
                    }
                }
            }
            let Some(story) = load_checked_story(&path) else { return ExitCode::FAILURE };
            let target = out_path.unwrap_or_else(|| path.join("locales").join(format!("{lang}.toml")));
            let existing = std::fs::read_to_string(&target).ok();
            let (rendered, translated, total) = storml_ir::render_locale_toml(&story, &lang, existing.as_deref());
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(e) = std::fs::write(&target, rendered) {
                eprintln!("{RED}error:{RESET} cannot write {}: {e}", target.display());
                return ExitCode::FAILURE;
            }
            println!(
                "{GREEN}extracted{RESET} {} ({translated}/{total} strings translated)",
                target.display()
            );
            ExitCode::SUCCESS
        }
        "export" => {
            let mut path = PathBuf::from(".");
            let mut lang = String::from("en");
            let mut fmt: Option<String> = None;
            let mut out_path: Option<PathBuf> = None;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--lang" | "-l" => {
                        if let Some(l) = rest.get(i + 1) { lang = l.clone(); }
                        i += 2;
                    }
                    "--format" | "-f" => {
                        fmt = rest.get(i + 1).map(|s| s.to_ascii_lowercase());
                        i += 2;
                    }
                    "-o" | "--out" => {
                        out_path = rest.get(i + 1).map(PathBuf::from);
                        i += 2;
                    }
                    other => {
                        path = PathBuf::from(other);
                        i += 1;
                    }
                }
            }
            let format = fmt.unwrap_or_else(|| {
                match out_path.as_ref().and_then(|p| p.extension()).and_then(|e| e.to_str()) {
                    Some("po") | Some("pot") => "po".to_string(),
                    _ => "csv".to_string(),
                }
            });
            let Some(story) = load_checked_story(&path) else { return ExitCode::FAILURE };
            let toml_path = path.join("locales").join(format!("{lang}.toml"));
            let existing = std::fs::read_to_string(&toml_path).ok();
            let (content, ext) = match format.as_str() {
                "csv" => (storml_ir::export_locale_csv(&story, existing.as_deref()), "csv"),
                "po" | "pot" => (storml_ir::export_locale_po(&story, &lang, existing.as_deref()), "po"),
                other => {
                    eprintln!("{RED}error:{RESET} unsupported format `{other}` (expected `csv` or `po`)");
                    return ExitCode::FAILURE;
                }
            };
            let target = out_path.unwrap_or_else(|| path.join("locales").join(format!("{lang}.{ext}")));
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(e) = std::fs::write(&target, content) {
                eprintln!("{RED}error:{RESET} cannot write {}: {e}", target.display());
                return ExitCode::FAILURE;
            }
            println!("{GREEN}exported{RESET} {} ({format})", target.display());
            ExitCode::SUCCESS
        }
        "import" => {
            let mut positionals: Vec<PathBuf> = Vec::new();
            let mut lang = String::from("en");
            let mut fmt: Option<String> = None;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--lang" | "-l" => {
                        if let Some(l) = rest.get(i + 1) { lang = l.clone(); }
                        i += 2;
                    }
                    "--format" | "-f" => {
                        fmt = rest.get(i + 1).map(|s| s.to_ascii_lowercase());
                        i += 2;
                    }
                    other => {
                        positionals.push(PathBuf::from(other));
                        i += 1;
                    }
                }
            }
            let (path, input_file) = match positionals.as_slice() {
                [file] => (PathBuf::from("."), file.clone()),
                [dir, file, ..] => (dir.clone(), file.clone()),
                [] => {
                    eprintln!("{RED}error:{RESET} usage: storml locale import <story_path> --lang <code> <file.csv|file.po>");
                    return ExitCode::FAILURE;
                }
            };
            let format = fmt.unwrap_or_else(|| {
                match input_file.extension().and_then(|e| e.to_str()) {
                    Some("po") | Some("pot") => "po".to_string(),
                    _ => "csv".to_string(),
                }
            });
            let raw = match std::fs::read_to_string(&input_file) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("{RED}error:{RESET} cannot read {}: {e}", input_file.display());
                    return ExitCode::FAILURE;
                }
            };
            let Some(story) = load_checked_story(&path) else { return ExitCode::FAILURE };
            let toml_path = path.join("locales").join(format!("{lang}.toml"));
            let existing = std::fs::read_to_string(&toml_path).ok();
            let res = match format.as_str() {
                "csv" => storml_ir::import_locale_csv(&story, &lang, &raw, existing.as_deref()),
                "po" | "pot" => storml_ir::import_locale_po(&story, &lang, &raw, existing.as_deref()),
                other => {
                    eprintln!("{RED}error:{RESET} unsupported format `{other}` (expected `csv` or `po`)");
                    return ExitCode::FAILURE;
                }
            };
            let (rendered, translated, total) = match res {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("{RED}error:{RESET} {e}");
                    return ExitCode::FAILURE;
                }
            };
            if let Some(parent) = toml_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(e) = std::fs::write(&toml_path, rendered) {
                eprintln!("{RED}error:{RESET} cannot write {}: {e}", toml_path.display());
                return ExitCode::FAILURE;
            }
            println!(
                "{GREEN}imported{RESET} {} -> {} ({translated}/{total} strings translated)",
                input_file.display(),
                toml_path.display()
            );
            ExitCode::SUCCESS
        }
        "status" => {
            let path = rest.first().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
            let Some(story) = load_checked_story(&path) else { return ExitCode::FAILURE };
            let total = storml_ir::extract_strings(&story).len();
            if story.locales.is_empty() {
                println!("{YELLOW}No locales/*.toml found.{RESET} Run `storml locale extract {} --lang en`.", path.display());
                return ExitCode::SUCCESS;
            }
            for (code, table) in &story.locales {
                let done = table.strings.len();
                let pct = if total == 0 { 100 } else { (done * 100) / total };
                println!("  {BOLD}{code:<6}{RESET} {done}/{total} strings ({pct}%), {}/{} characters", table.characters.len(), story.characters.len());
            }
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("{RED}error:{RESET} unknown locale subcommand `{other}` (expected `extract`, `export`, `import`, or `status`)");
            ExitCode::FAILURE
        }
    }
}

fn cmd_play(args: &[String]) -> ExitCode {
    let mut path = PathBuf::from(".");
    let mut entry: Option<String> = None;
    let mut lang: Option<String> = None;
    let mut manual = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--entry" | "-e" => {
                entry = args.get(i + 1).cloned();
                i += 2;
            }
            "--lang" | "-l" => {
                lang = args.get(i + 1).cloned();
                i += 2;
            }
            "--manual-roll" | "-m" => {
                manual = true;
                i += 1;
            }
            other => {
                path = PathBuf::from(other);
                i += 1;
            }
        }
    }
    let Some(story) = load_checked_story(&path) else {
        return ExitCode::FAILURE;
    };
    let mut session = Session::new(story, 0xCAFE_BABE);
    session.set_locale(lang);
    if manual {
        session.roll_mode = RollMode::Manual;
    }

    println!(
        "{BOLD}{CYAN}=== StorML Player: {} ==={RESET}\n{DIM}Type a choice number, or /help for debug commands (/state, /set, /game, /push, /roll, /back, /jump, /reload, /quit){RESET}\n",
        session.story.name
    );

    let mut last = match session.start(entry.as_deref()) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{RED}error:{RESET} {e}");
            return ExitCode::FAILURE;
        }
    };
    print_step(&last);

    let mut history: Vec<String> = Vec::new();
    let mut clock_ms: u64 = 10_000;
    let prompt = format!("{BOLD}> {RESET}");
    loop {
        if last.status == Status::Ended {
            println!("{DIM}--- End of dialogue (type /jump <node>, /back, /push <node>, or /quit) ---{RESET}");
        }
        let Some(raw) = repl::read_line_interactive(&prompt, &session, &mut history).unwrap_or(None) else {
            break;
        };
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('/') {
            if handle_cmd(line, &path, &mut session, &mut last, &mut clock_ms) {
                break;
            }
            continue;
        }
        if last.status == Status::AwaitingRoll {
            match line.parse::<i64>() {
                Ok(die) => match session.supply_roll(die) {
                    Ok(r) => {
                        last = r;
                        print_step(&last);
                    }
                    Err(e) => println!("{RED}{e}{RESET}"),
                },
                Err(_) => println!("{YELLOW}Enter a die number (e.g. 15) or /quit{RESET}"),
            }
            continue;
        }
        if let Ok(n) = line.parse::<usize>() {
            if n == 0 {
                println!("{YELLOW}Choices are 1-based.{RESET}");
                continue;
            }
            match session.choose(n - 1) {
                Ok(r) => {
                    last = r;
                    print_step(&last);
                }
                Err(e) => println!("{YELLOW}{e}{RESET}"),
            }
        } else {
            println!("{YELLOW}Enter a choice number or /help{RESET}");
        }
    }
    ExitCode::SUCCESS
}

fn handle_cmd(line: &str, path: &Path, session: &mut Session, last: &mut StepResult, clock_ms: &mut u64) -> bool {
    let mut parts = line.splitn(2, char::is_whitespace);
    let cmd = parts.next().unwrap_or("");
    let arg = parts.next().unwrap_or("").trim();
    match cmd {
        "/quit" | "/q" => return true,
        "/help" | "/h" => {
            println!(
                "{CYAN}Commands:{RESET}\n  \
                 /state               Show all story state & game context\n  \
                 /set key = value     Mutate story state (bool/int/str)\n  \
                 /game key = value    Mutate live engine mock context (game.*)\n  \
                 /push <node>         Trigger a @bubble / @push node\n  \
                 /roll <n>            Force the next die roll to <n> (e.g. /roll 20)\n  \
                 /back                Undo last choice\n  \
                 /jump <node>         Jump to any node\n  \
                 /nodes               List all nodes in the story\n  \
                 /reload              Reload files from disk keeping current state\n  \
                 /quit                Exit player"
            );
        }
        "/state" => {
            println!("{CYAN}Story state:{RESET}");
            for (k, v) in &session.state {
                println!("  {k} = {v}");
            }
            println!("{CYAN}Engine context (game.*):{RESET}");
            for (k, v) in &session.game {
                println!("  game.{k} = {v}");
            }
        }
        "/set" => {
            if let Some((k, v)) = arg.split_once('=') {
                let val = parse_cli_val(v.trim());
                session.state.insert(k.trim().to_string(), val.clone());
                println!("{GREEN}set{RESET} {} = {val}", k.trim());
            } else {
                println!("{YELLOW}Usage: /set key = value{RESET}");
            }
        }
        "/game" => {
            if let Some((k, v)) = arg.split_once('=') {
                let k = k.trim().strip_prefix("game.").unwrap_or(k.trim());
                let val = parse_cli_val(v.trim());
                session.game.insert(k.to_string(), val.clone());
                println!("{GREEN}game.{k}{RESET} = {val}");
            } else {
                println!("{YELLOW}Usage: /game key = value{RESET}");
            }
        }
        "/roll" => {
            if let Ok(n) = arg.parse::<i64>() {
                session.forced_roll = Some(n);
                println!("{MAGENTA}Next roll forced to {n}{RESET}");
            } else {
                println!("{YELLOW}Usage: /roll 20{RESET}");
            }
        }
        "/push" => {
            *clock_ms += 1000;
            match session.trigger_push(arg, *clock_ms) {
                Ok(p) => print_push(&p),
                Err(e) => println!("{RED}{e}{RESET}"),
            }
        }
        "/back" => match session.undo() {
            Ok(r) => {
                *last = r;
                println!("{DIM}(rewound to node `{}`){RESET}", last.node);
                print_step(last);
            }
            Err(e) => println!("{YELLOW}{e}{RESET}"),
        },
        "/jump" => match session.start(Some(arg)) {
            Ok(r) => {
                *last = r;
                print_step(last);
            }
            Err(e) => println!("{RED}{e}{RESET}"),
        },
        "/nodes" => {
            for (id, n) in &session.story.nodes {
                let tag = if n.push.is_some() {
                    " [push]"
                } else if n.entry {
                    " [entry]"
                } else if n.hub {
                    " [hub]"
                } else {
                    ""
                };
                println!("  {id}{DIM}{tag}{RESET}");
            }
        }
        "/lang" => {
            if arg.is_empty() {
                let cur = session.locale.as_deref().unwrap_or("default");
                let avail: Vec<&str> = session.story.locales.keys().map(String::as_str).collect();
                println!("{CYAN}Active locale:{RESET} {cur}  (available: {:?})", avail);
            } else {
                session.set_locale(Some(arg.to_string()));
                println!("{GREEN}locale{RESET} = {}", session.locale.as_deref().unwrap_or("default"));
            }
        }
        "/reload" => {
            if let Some(story) = load_checked_story(path) {
                session.hot_reload(story);
                println!("{GREEN}reloaded{RESET} story from {}", path.display());
            }
        }
        _ => println!("{YELLOW}Unknown command `{cmd}`. Type /help{RESET}"),
    }
    false
}

fn parse_cli_val(s: &str) -> Value {
    if s == "true" {
        Value::Bool(true)
    } else if s == "false" {
        Value::Bool(false)
    } else if let Ok(n) = s.parse::<i64>() {
        Value::Int(n)
    } else if let Ok(f) = s.parse::<f64>() {
        Value::Float(f)
    } else {
        Value::Str(s.trim_matches('"').to_string())
    }
}

fn load_checked_story(path: &Path) -> Option<storml_ir::Story> {
    let proj = match Project::load(path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{RED}error:{RESET} {e}");
            return None;
        }
    };
    let res = check_project(&proj);
    for d in &res.diagnostics {
        print_diag(&proj, d);
    }
    if res.has_errors() {
        return None;
    }
    Some(compile(&proj))
}

fn print_step(res: &StepResult) {
    for r in &res.rolls {
        let kind = if r.passive { "Passive" } else { "Roll" };
        let color = if r.outcome.is_success() { GREEN } else { RED };
        let adv = match r.advantage {
            1 => " [Adv]",
            -1 => " [Dis]",
            _ => "",
        };
        let label = match r.outcome {
            Outcome::CritSuccess => "CRIT SUCCESS",
            Outcome::Success => "SUCCESS",
            Outcome::Failure => "FAILURE",
            Outcome::CritFailure => "CRIT FAILURE",
        };
        println!(
            "{color}[{kind} {} DC {}{adv}: rolled {:?} + {} = {} -> {label}]{RESET}",
            r.skill_label, r.dc, r.rolls, r.bonus, r.total
        );
    }
    for l in &res.lines {
        match &l.speaker_name {
            Some(name) => {
                let mood = l
                    .attrs
                    .get("mood")
                    .map(|m| format!(" {DIM}({m}){RESET}"))
                    .unwrap_or_default();
                let role = l
                    .speaker_role
                    .as_deref()
                    .map(|r| format!(" {DIM}· {r}{RESET}"))
                    .unwrap_or_default();
                println!("{BOLD}{CYAN}{name}{RESET}{role}{mood}: {}", l.text);
            }
            None => println!("{DIM}  {}{RESET}", l.text),
        }
    }
    for ev in &res.events {
        println!("{MAGENTA}  ⚡ emit {}{:?}{RESET}", ev.name, ev.args);
    }
    if let Some(req) = &res.pending_roll {
        println!(
            "{MAGENTA}[Manual Roll Required: {} ({}d{}, DC {}, bonus {:+})] Enter die value:{RESET}",
            req.skill_label, req.dice_count, req.dice_sides, req.dc, req.bonus
        );
    }
    if !res.choices.is_empty() {
        println!();
        for c in &res.choices {
            let mark = if c.once { "+" } else { "*" };
            if c.enabled {
                println!("  {BOLD}{}.{RESET} {DIM}{mark}{RESET} {}", c.index + 1, c.text);
            } else {
                let reason = c.lock_reason.as_deref().unwrap_or("Locked");
                println!("  {DIM}{}. [LOCKED: {reason}] {}{RESET}", c.index + 1, c.text);
            }
        }
    }
}

fn print_push(p: &PushResult) {
    if !p.triggered {
        println!("{DIM}[push `{}` skipped (cooldown / @once / empty)]{RESET}", p.node);
        return;
    }
    println!(
        "{CYAN}[{} `{}` priority={} interrupt={}]{RESET}",
        p.channel, p.node, p.priority, p.interrupt
    );
    for f in &p.frames {
        let sp = f.speaker_name.as_deref().unwrap_or("narrator");
        println!("  {BOLD}{sp}{RESET}: {} {DIM}({:.1}s){RESET}", f.text, f.duration_ms as f64 / 1000.0);
    }
    for ev in &p.events {
        println!("{MAGENTA}  ⚡ emit {}{:?}{RESET}", ev.name, ev.args);
    }
}

fn print_diag(proj: &Project, d: &Diagnostic) {
    let (color, label) = match d.severity {
        Severity::Error => (RED, "error"),
        Severity::Warning => (YELLOW, "warning"),
        Severity::Info => (CYAN, "info"),
    };
    eprintln!("{color}{BOLD}{label}[{}]{RESET}: {}", d.code, d.message);
    let file = proj.file_name(d.span.file);
    eprintln!("  {CYAN}-->{RESET} {}:{}:{}", file, d.span.line, d.span.col);
    if let Some(src) = proj.line_text(d.span.file, d.span.line) {
        let num = d.span.line.to_string();
        let pad = " ".repeat(num.len());
        let caret_pad = " ".repeat(d.span.col.saturating_sub(1) as usize);
        let carets = "^".repeat(d.span.len.max(1) as usize);
        eprintln!("  {CYAN}{pad} |{RESET}");
        eprintln!("  {CYAN}{num} |{RESET} {src}");
        eprintln!("  {CYAN}{pad} |{RESET} {caret_pad}{color}{carets}{RESET}");
    }
    if let Some(h) = &d.help {
        eprintln!("  {GREEN}help:{RESET} {h}");
    }
}
