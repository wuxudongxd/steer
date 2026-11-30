// Windows: a window app, but tests inherit Cargo's console for their child processes.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod badge;
mod bench;
mod commands;
mod control;
mod core_bin;
mod env_policy;
mod files;
mod hc;
mod keys;
mod layout;
mod layout_sync;
mod links;
mod model;
mod mirror;
mod mirror_sync;
mod place;
mod persist;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod macos;
#[cfg(target_os = "macos")]
mod macos_check;
mod mods;
mod mod_files;
mod process_cwd;
mod programs;
mod remote_shell;
mod settings;
mod setup;
mod sound;
mod spawn;
mod steer;
mod archive;
mod sprites;
mod telemetry;
mod feedback;
mod terminal;
mod update;
mod update_notes;
mod vt;
mod win32_keys;
mod window;

use gpui::*;

const HELP: &str = "\
steer: the Steer desktop app (a fork of Herdr). With no arguments it opens the window.

Usage:
  steer                            open the window
  steer ls                         spaces, their tabs and terminals, in the open window
  steer do <command> [args]        run a command: --name api --argv '[\"pi\"]', or one JSON object
  steer feedback <text>            draft feedback for the person to review and send
  steer commands                   every command, its arguments, what it does
  steer status                     what the window shows, and any errors
  steer shot [file.png]            save the current window frame (default: steer-shot.png)
  steer check <mod folder>         load a mod once and report what's wrong
  steer statusline <agent>         the status line Steer gives its sessions (JSON on stdin)
  steer agents [--json]            list the CLIs Steer manages and their capabilities
  steer run <agent> [--task TEXT]  start claude, codex, agy, droid or devin as a Steer session
  steer rules [--send <terminal>]  the collaboration rules a main session starts with; --send types them to that agent
  steer history <terminal>         the whole conversation of a session, as Markdown
  steer handoff <terminal> <agent> same session, the next agent: it reads all of it first (or `--to <agent>` inside a terminal)
  steer review [--to <agent>]      launch a read-only cross-model review child with a ContextPack brief
  steer context <ls|get|set|rm>    read/write the workspace shared context board
  steer resume [--auto]            agents lost with their shell (reboot, core crash) start again on their own conversation
  steer --skill                    Agent Skill: driving the window, and where hc fits
  steer --version                  the version

The terminals run in herdr-core (`hc`), which keeps them alive when the
window closes. `hc --help`: start, read, wait on and talk to terminals and
agents. The app shows them and arranges them in spaces and tabs.

Home: ~/.config/steer (STEER_HOME picks another).
";

/// The folder tests put their scratch data in: `HERDR_TEST_TMPDIR` if set, else /var/tmp.
#[cfg(test)]
fn test_tmp() -> std::path::PathBuf {
    std::env::var_os("HERDR_TEST_TMPDIR").map_or_else(|| "/var/tmp".into(), Into::into)
}

/// A Windows window app has no console: answers to `steer ls` and the
/// like go to the terminal it was started from. Output already piped (agents,
/// scripts) keeps its pipes.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};
    // Attaching would point the output at the console instead of the pipe or file.
    let out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    if out.is_null() || out == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

fn link_check_path(args: &[String]) -> Option<&std::path::Path> {
    let mut paths = args.iter().filter(|arg| !matches!(arg.as_str(), "--print-spec" | "--watch" | "--dev"));
    let path = paths.next()?;
    (!path.starts_with('-') && paths.next().is_none()).then(|| std::path::Path::new(path))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // Steer: the detached watcher `steer run` leaves behind (archive.rs), before anything else.
    if args.get(1).map(String::as_str) == Some("watch-exit") {
        std::process::exit(archive::watch_exit(&args[2..]));
    }
    // Steer: `steer statusline <agent>` (the status line command of the sessions
    // Steer starts), first: the CLIs run it every few seconds.
    if args.get(1).map(String::as_str) == Some("statusline") {
        return println!("{}", steer::statusline(args.get(2).map(String::as_str).unwrap_or("")));
    }
    // Steer: `steer hook <agent>` (e.g. Antigravity SessionStart hook for injecting
    // collaboration rules into blank sessions without sending a user turn).
    if args.get(1).map(String::as_str) == Some("hook") {
        std::process::exit(steer::hook(args.get(2).map(String::as_str).unwrap_or("")));
    }
    #[cfg(target_os = "macos")]
    macos_check::startup(&args);
    #[cfg(windows)]
    if args.len() > 1 {
        attach_console();
    }
    // `steer check <mod>` / `herdr-app types <mod>`: gpui-shell's own checker, with Herdr's module installed.
    if matches!(args.get(1).map(String::as_str), Some("check" | "types")) {
        mods::install_check_policy();
        if args[1] == "check" && let Some(path) = link_check_path(&args[2..]) {
            let dir = if path.is_file() { path.parent().unwrap_or(path) } else { path };
            match mods::check_link_mod(dir) {
                Ok(true) if dir.join("link.js").is_file() && !dir.join("main.js").is_file() => {
                    println!("check passed: {}", dir.display());
                    return;
                }
                Ok(_) => {}
                Err(error) => {
                    eprintln!("steer check: {error:#}");
                    std::process::exit(1);
                }
            }
        }
        herdr_shell::host::main_with_components(herdr_shell::FrozenComponentRegistry::default());
        return;
    }
    // `steer run <agent> ...`: start an agent with this session's status line and rules.
    if args.get(1).map(String::as_str) == Some("run") {
        std::process::exit(steer::run(&args[2..]));
    }
    if args.get(1).map(String::as_str) == Some("history") {
        std::process::exit(archive::history(&args[2..]));
    }
    if args.get(1).map(String::as_str) == Some("resume") {
        std::process::exit(archive::resume(&args[2..]));
    }
    if args.get(1).map(String::as_str) == Some("handoff") {
        std::process::exit(archive::handoff(&args[2..]));
    }
    if args.get(1).map(String::as_str) == Some("review") {
        std::process::exit(steer::prompts::review_cli(&args[2..]));
    }
    if args.get(1).map(String::as_str) == Some("context") {
        std::process::exit(steer::context::cli(&args[2..]));
    }
    if args.get(1).map(String::as_str) == Some("rules") {
        std::process::exit(steer::rules_cli(&args[2..]));
    }
    if args.get(1).map(String::as_str) == Some("agents") {
        std::process::exit(steer::agents_cli(&args[2..]));
    }
    if matches!(args.get(1).map(String::as_str), Some("do" | "status" | "ls" | "commands" | "feedback" | "shot")) {
        std::process::exit(control::client(&args[1..]));
    }
    // Anything else from a shell answers in the shell; only a bare launch opens the window.
    match args.get(1).map(String::as_str) {
        // Already open on this home: that window comes to the front.
        None if control::raise_running() => return,
        None => {}
        Some("-h" | "--help" | "help") => return print!("{HELP}"),
        Some("--skill") => return print!("{}", include_str!("SKILL.md")),
        Some("-V" | "--version" | "version") => return println!("steer {}", update::app_version()),
        Some(other) => {
            eprint!("steer: unknown argument {other:?}\n\n{HELP}");
            std::process::exit(2);
        }
    }

    #[cfg(target_os = "macos")]
    core_bin::fill_path();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("HERDR_APP_LOG")
                // Keep gpui_shell=info for JS console logs (SCRIPT_TARGET = "gpui_shell::script").
                .unwrap_or_else(|_| "warn,herdr_app=info,herdr_shell=info,gpui_shell=info".into()),
        )
        .init();

    update::leave_install_folder();
    if update::apply_on_startup() {
        return;
    }

    telemetry::clock();
    // A first start sizes the app to the screen and the system's text size.
    let fresh = !settings::path().exists();
    // The core people installed; without one, the setup screen installs it.
    let person = settings::load_person();
    let configured = person.as_ref().ok().and_then(|p| p.core.clone());
    let core: Result<std::sync::Arc<hc::Core>, setup::Need> = match core_bin::find(configured.as_deref()) {
        None => Err(setup::Need::Install),
        Some(bin) => {
            core_bin::use_core(bin);
            match hc::Core::connect() {
                // One that can't serve this app gets the screen that fixes it.
                Ok(core) => hc::check(&core.hello).map(|()| core).map_err(setup::Need::Fix),
                Err(e) => {
                    eprintln!("herdr-app: {e:#}");
                    Err(setup::Need::connection(e))
                }
            }
        }
    };
    #[cfg(target_os = "macos")]
    core_bin::install_cli_link();
    steer::install_shim();
    // The agent states this app keeps for `steer statusline` are its own (run/status/app.pid).
    steer::note_app_started();
    if let Ok(core) = &core {
        update::after_update(core.clone());
    }
    update::start();
    telemetry::start(settings::telemetry_setting(&person));
    bench::start();
    if let Err(e) = mods::write_workspace() {
        eprintln!("herdr-app: cannot write {}: {e}", mods::app_dir().display());
    }

    gpui_platform::application()
        // Mods run programs already; the user's own links (dotfiles, Nix) may point out.
        .with_assets(herdr_shell::AppAssets::new(mods::app_dir()).following_links())
        .run(move |cx| {
            let fonts = settings::BUNDLED_FONTS.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect();
            if let Err(e) = cx.text_system().add_fonts(fonts) {
                tracing::warn!("bundled fonts not loaded: {e:#}");
            }
            settings::note_fonts(cx.text_system().all_font_names());
            settings::load_home_fonts(cx);
            mods::init(cx);
            // Not restarted for it: the update goes in when the app quits.
            cx.on_app_quit(|cx| {
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(250);
                // Where the window was, for the next start (a quit never asks the window).
                for w in cx.windows() {
                    if let Some(w) = w.downcast::<window::AppWindow>() {
                        let _ = w.update(cx, |this, window, cx| {
                            this.drain_documents(window, cx);
                            this.close_mods_now(deadline, window, cx);
                            place::save(window, cx);
                        });
                    }
                }
                mods::finish_shared();
                steer::forget_states();
                telemetry::quit();
                let _ = update::apply();
                async {}
            })
            .detach();
            #[cfg(target_os = "macos")]
            macos::init(cx);
            if fresh {
                let width = cx.primary_display().map(|d| f32::from(d.bounds().size.width));
                let zoom = settings::first_zoom(width);
                if zoom != 1.0 {
                    let _ = settings::write_person(&settings::Person { zoom, ..Default::default() });
                }
            }
            let requests = mods::install_policy();
            if let Some(tx) = mods::request_sender() {
                control::listen(tx);
            }
            match core {
                Ok(core) => open_main(core, requests, cx),
                Err(need) => setup::open(need, requests, cx),
            }
        });
}

/// The main window, on a connected core.
pub fn open_main(core: std::sync::Arc<hc::Core>, requests: async_channel::Receiver<mods::Request>, cx: &mut App) {
            let (window_bounds, display_id) = place::initial(cx);
            let options = WindowOptions {
                window_bounds: Some(window_bounds),
                display_id,
                // macOS: always see-through, so a layout can draw its own title bar
                // live; the app drags the window (window/titlebar.rs).
                titlebar: Some(TitlebarOptions {
                    title: Some("Steer".into()),
                    // Windows: hidden for good (it can't change live); the app draws it.
                    appears_transparent: cfg!(any(target_os = "macos", windows)),
                    traffic_light_position: cfg!(target_os = "macos").then(|| point(px(12.0), px(7.0))),
                }),
                app_owns_titlebar_drag: cfg!(target_os = "macos"),
                // Linux: open with the title bar the shipped layouts draw. Turning the
                // system's off on the first render, while KWin maps the window, shrinks
                // it to 20x20; turning it on later (a "system" layout) is fine.
                window_decorations: Some(WindowDecorations::Client),
                // Herdr Dev and other side-by-side builds get their own dock icon.
                app_id: Some(std::env::var("HERDR_APP_ID").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "herdr-app".into())),
                ..Default::default()
            };
            cx.open_window(options, |window, cx| cx.new(|cx| window::AppWindow::new(core, requests, window, cx)))
                .expect("cannot open the Herdr window");
            cx.activate(true);
}
