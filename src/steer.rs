//! Steer's own subcommands.
//!
//! `steer statusline <agent>`: the status line command Steer gives Claude Code,
//! Antigravity and droid for the sessions it starts (never in their global
//! settings). The CLI writes its status as JSON on stdin; this prints one line
//! in Steer's shared shape (DESIGN.md 7.2):
//!
//! `● 运行中 │ model · effort │ Context N% │ 5h N% · 7d N%`
//!
//! Only what the CLI itself reports is shown; nothing is fetched. The state
//! comes from herdr-core (the terminal this runs in, `$HC_TERMINAL_ID`). Codex
//! uses its own built-in status line items instead, and Devin has none.

use serde_json::Value;
use std::io::Read;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn statusline(agent: &str) -> String {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let json: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    let terminal = me();
    let dir = crate::mods::app_dir().join("run/status");
    let state = terminal.as_deref().and_then(|t| state_of(&dir, t));
    if let Some(t) = &terminal {
        record(&dir, t, agent, &json, state.as_deref());
        let id = text(&json, &["session_id"]).or_else(|| text(&json, &["conversation_id"]));
        if let Some(id) = id {
            crate::archive::note_native(t, agent, id, text(&json, &["transcript_path"]).filter(|p| p.ends_with(".jsonl")));
        }
    }
    line(&json, state.as_deref())
}

/// The herdr terminal this runs in, if any.
pub fn me() -> Option<String> {
    std::env::var("HC_TERMINAL_ID").ok().filter(|t| !t.is_empty())
}

/// What the session info panel shows, from the same JSON the CLI gave its
/// status line: `$STEER_HOME/run/status/<terminal>.json`. Only these fields,
/// never identity fields (Antigravity's email stays out). A file is only
/// rewritten when what it says changed (the CLI calls this every few seconds).
fn record(dir: &Path, terminal: &str, agent: &str, j: &Value, state: Option<&str>) {
    let size = number(j, &["context_window", "context_window_size"]).or_else(|| number(j, &["context", "token_limit"]));
    let info = serde_json::json!({
        "agent": agent,
        "model": model(j),
        "state": state,
        "context_used": context_used(j),
        "context_size": size,
        "quota": quota(j),
        "cwd": text(j, &["workspace", "current_dir"]).or_else(|| text(j, &["cwd"])),
    });
    let info = without_email(&info);
    let name = file_name(terminal);
    let path = dir.join(format!("{name}.json"));
    let old = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|mut v| {
        if let Some(m) = v.as_object_mut() {
            m.remove("at");
        }
        v
    });
    if old.as_ref() != Some(&info) {
        status_dir(dir);
        let mut info = info;
        info["at"] = crate::archive::now_ms().into();
        let _ = write_atomic(&path, info.to_string().as_bytes());
    }
    // The raw JSON the CLI gave (conversation titles, paths) is not kept.
    let _ = std::fs::remove_file(dir.join(format!("{name}.raw.json")));
}

fn file_name(terminal: &str) -> String {
    terminal.replace('/', "_")
}

/// Writes through a temporary file of its own and a rename, so a reader (or
/// another status line call at the same moment) never sees half a file. Only
/// the user can read it (0600).
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_atomic_mode(path, bytes, 0o600)
}

/// `write_atomic` with the file's mode (0700 for a script only the user runs).
fn write_atomic_mode(path: &Path, bytes: &[u8], mode: u32) -> std::io::Result<()> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(std::io::Error::other("not a file path"));
    };
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = dir.join(format!(".{}.{}.{nanos}.tmp", name.to_string_lossy(), std::process::id()));
    let result = write_private_mode(&tmp, bytes, mode).and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// A file only the user can read (0600 on Unix), written whole.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_private_mode(path, bytes, 0o600)
}

/// `write_private` with the file's mode; Unix only, elsewhere it is ignored.
#[cfg_attr(not(unix), allow(unused_variables))]
fn write_private_mode(path: &Path, bytes: &[u8], mode: u32) -> std::io::Result<()> {
    use std::io::Write;
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        open.mode(mode);
        let mut f = open.open(path)?;
        // An older file keeps its mode through open: make it the user's alone.
        f.set_permissions(std::fs::Permissions::from_mode(mode))?;
        return f.write_all(bytes);
    }
    #[cfg(not(unix))]
    open.open(path)?.write_all(bytes)
}

/// A folder only the user can enter (0700 on Unix), with its parents.
fn private_dir(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
}

/// `$STEER_HOME/run/status`, and `run` itself, private to the user.
fn status_dir(dir: &Path) {
    if let Some(run) = dir.parent().filter(|r| r.ends_with("run")) {
        private_dir(run);
    }
    private_dir(dir);
}

fn without_email(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.iter().filter(|(k, _)| !k.to_lowercase().contains("email")).map(|(k, v)| (k.clone(), without_email(v))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(without_email).collect()),
        Value::String(s) => Value::String(scrub_emails(s)),
        other => other.clone(),
    }
}

/// Text with every email address replaced by "…": nothing Steer writes keeps one.
/// What only looks like one stays: `git@github.com:org/repo` (an scp-style
/// remote), `react@18.2.0` and `pkg@1.2.3-rc.1` (versions), `icon@2x.png`.
pub fn scrub_emails(s: &str) -> String {
    static EMAIL: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = EMAIL.get_or_init(|| regex::Regex::new(r"[A-Za-z0-9._%+-]+@((?:[A-Za-z0-9-]+\.)+([A-Za-z0-9-]+))").unwrap());
    re.replace_all(s, |c: &regex::Captures| {
        let all = c.get(0).map_or("", |m| m.as_str());
        let domain = c.get(1).map_or("", |m| m.as_str());
        let tld = c.get(2).map_or("", |m| m.as_str());
        let next = c.get(0).and_then(|m| s[m.end()..].chars().next());
        let head = &domain[..domain.len().saturating_sub(tld.len() + 1)];
        let labels: Vec<&str> = domain.split('.').collect();
        let keep = tld.len() < 2
            || !tld.chars().all(|ch| ch.is_ascii_alphabetic())
            // user@host:path and ssh://user@host/path: a remote, not a mailbox
            || next == Some('/')
            // only user@host:path (scp-style); `me@corp.com: 明天` and `me@corp.com:明天` are mail
            || (next == Some(':') && c.get(0).and_then(|m| s[m.end() + 1..].chars().next()).is_some_and(|ch| ch.is_ascii_alphanumeric() || "~/._-".contains(ch)))
            // name@2x.png, name@1.5x.jpg
            || (head.len() > 1 && head.ends_with('x') && head[..head.len() - 1].chars().all(|ch| ch.is_ascii_digit() || ch == '.'))
            // pkg@1.2.3-rc.1: a version
            || (labels.len() >= 3 && labels[..2].iter().all(|l| !l.is_empty() && l.chars().all(|ch| ch.is_ascii_digit())));
        if keep { all.to_owned() } else { "…".to_owned() }
    })
    .into_owned()
}

/// The agent status herdr-core reports for a terminal (working, blocked,
/// done, idle), as the app last saw it: run/status/<terminal>.state, which the
/// app keeps from the core's events. A status line call starts nothing. Only
/// while the app that wrote them runs (run/status/app.pid): after it quit or
/// crashed nobody keeps them, and no state is shown.
fn state_of(dir: &Path, terminal: &str) -> Option<String> {
    let pid = std::fs::read_to_string(dir.join("app.pid")).ok()?.trim().parse::<u32>().ok()?;
    if !alive(pid) {
        return None;
    }
    std::fs::read_to_string(dir.join(format!("{}.state", file_name(terminal)))).ok().filter(|s| !s.is_empty())
}

/// Whether a process of this user with this id runs. (An id the system gave
/// again to another of the user's processes after a crash still counts.)
fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        i32::try_from(pid).is_ok_and(|p| p > 0 && unsafe { libc::kill(p, 0) } == 0)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

type StateMap = std::collections::BTreeMap<String, String>;

/// What the app has written of the terminals' states, so only changes touch
/// the disk. `written` is None once the app quits: nothing more is written.
struct States {
    written: Option<StateMap>,
    swept: bool,
}

static STATES: std::sync::Mutex<States> = std::sync::Mutex::new(States { written: Some(StateMap::new()), swept: false });

/// At the app's start: the state files are this app's (run/status/app.pid).
pub fn note_app_started() {
    if cfg!(test) {
        return; // the app's own tests leave the real home alone
    }
    let dir = crate::mods::app_dir().join("run/status");
    status_dir(&dir);
    let _ = write_atomic(&dir.join("app.pid"), std::process::id().to_string().as_bytes());
}

/// Called by the app whenever the core's events change its terminals
/// (`EventLines::live()`): each terminal's agent state for `steer statusline`.
pub fn note_states(live: &Value) {
    if cfg!(test) {
        return;
    }
    if let Ok(mut states) = STATES.lock() {
        note_states_in(&crate::mods::app_dir().join("run/status"), &mut states, live);
    }
}

/// When the app quits: no state stays behind that nobody keeps up to date,
/// and a last event handled after this writes nothing.
pub fn forget_states() {
    if cfg!(test) {
        return;
    }
    if let Ok(mut states) = STATES.lock() {
        forget_in(&crate::mods::app_dir().join("run/status"), &mut states);
    }
}

fn forget_in(dir: &Path, states: &mut States) {
    note_states_in(dir, states, &Value::Null);
    states.written = None;
    let _ = std::fs::remove_file(dir.join("app.pid"));
}

fn note_states_in(dir: &Path, states: &mut States, live: &Value) {
    if states.written.is_none() {
        return;
    }
    let now: StateMap = live["terminals"].as_array().into_iter().flatten()
        .filter_map(|t| {
            let state = crate::hc::status_word(&t["status"]).as_str().unwrap_or("");
            Some((t["address"].as_str()?.to_owned(), state.to_owned()))
        })
        .collect();
    let file = |a: &str| dir.join(format!("{}.state", file_name(a)));
    if !states.swept {
        // The first snapshot after a start: files an earlier app left (it
        // crashed, or terminals went while it was away) go; all are written anew.
        states.swept = true;
        states.written = Some(StateMap::new());
        let keep: std::collections::BTreeSet<String> = now.keys().map(|a| format!("{}.state", file_name(a))).collect();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".state") && !keep.contains(&name) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let Some(written) = states.written.as_mut() else { return };
    if now == *written {
        return;
    }
    status_dir(dir);
    for (a, s) in &now {
        if written.get(a) != Some(s) {
            let _ = write_atomic(&file(a), s.as_bytes());
        }
    }
    for a in written.keys().filter(|a| !now.contains_key(*a)) {
        let _ = std::fs::remove_file(file(a));
    }
    *written = now;
}

const SEP: &str = "\x1b[90m │ \x1b[0m";

pub fn line(j: &Value, state: Option<&str>) -> String {
    let mut parts = Vec::new();
    if let Some(s) = state.and_then(state_part) {
        parts.push(s);
    }
    if let Some(m) = model(j) {
        parts.push(m);
    }
    if let Some(c) = context_used(j) {
        parts.push(format!("Context {c}%"));
    }
    let quota = quota(j);
    if !quota.is_empty() {
        parts.push(quota.join(" · "));
    }
    // Whatever field a CLI puts an account in, the line never shows an email.
    scrub_emails(&parts.join(SEP))
}

fn state_part(state: &str) -> Option<String> {
    let (color, mark, word) = match state {
        "working" => ("34", "●", "运行中"),
        "blocked" => ("33", "◆", "待确认"),
        "done" => ("32", "✓", "已完成"),
        "idle" => ("90", "○", "空闲"),
        _ => return None,
    };
    Some(format!("\x1b[{color}m{mark} {word}\x1b[0m"))
}

fn text<'a>(j: &'a Value, path: &[&str]) -> Option<&'a str> {
    path.iter().try_fold(j, |v, k| v.get(*k))?.as_str().filter(|s| !s.is_empty())
}

fn number(j: &Value, path: &[&str]) -> Option<f64> {
    path.iter().try_fold(j, |v, k| v.get(*k))?.as_f64()
}

/// `model · effort`. Antigravity's display name already carries the effort in
/// parentheses ("Gemini 4 Neon (High)"); it is shown once, after the dot.
fn model(j: &Value) -> Option<String> {
    let name = text(j, &["model", "display_name"])
        .or_else(|| text(j, &["model", "id"]))
        .or_else(|| text(j, &["model"]))
        .or_else(|| text(j, &["model", "name"]))?;
    let effort = text(j, &["model", "effort"])
        .or_else(|| text(j, &["effort", "level"]))
        .or_else(|| text(j, &["reasoning_effort"]))
        .or_else(|| text(j, &["model", "reasoning_effort"]));
    let name = match name.rfind(" (") {
        Some(i) if effort.is_some() && name.ends_with(')') => &name[..i],
        _ => name,
    };
    Some(match effort {
        Some(e) => format!("{name} · {}", e.to_lowercase()),
        None => name.to_owned(),
    })
}

/// How full the context is, in whole percent (used, as DESIGN shows it).
fn context_used(j: &Value) -> Option<u32> {
    let used = number(j, &["context_window", "used_percentage"])
        .or_else(|| number(j, &["context", "used_percentage"]))
        .or_else(|| number(j, &["context", "usedPercentage"]))
        .or_else(|| number(j, &["context", "percent"]))
        .or_else(|| number(j, &["context", "percentage"]))
        .or_else(|| number(j, &["context_window", "remaining_percentage"]).map(|r| 100.0 - r))?;
    Some(used.clamp(0.0, 100.0).round() as u32)
}

/// `5h N%` and `7d N%`: what is left. Antigravity reports remaining fractions
/// per model family; Claude Code reports used percentages.
fn quota(j: &Value) -> Vec<String> {
    let left = |label: &str, p: f64| format!("{label} {}%", p.clamp(0.0, 100.0).round() as u32);
    if let Some(q) = j.get("quota").and_then(Value::as_object) {
        // The family in use: Gemini unless the model is a third-party one.
        let model = text(j, &["model", "id"]).unwrap_or("").to_lowercase();
        let family = if model.contains("gemini") || model.is_empty() { "gemini" } else { "3p" };
        return [("5h", "5h"), ("weekly", "7d")].into_iter()
            .filter_map(|(key, label)| {
                let f = q.get(&format!("{family}-{key}"))?.get("remaining_fraction")?.as_f64()?;
                Some(left(label, f * 100.0))
            })
            .collect();
    }
    [("five_hour", "5h"), ("seven_day", "7d")].into_iter()
        .filter_map(|(key, label)| Some(left(label, 100.0 - number(j, &["rate_limits", key, "used_percentage"])?)))
        .collect()
}

/// Steer's own settings: `$STEER_HOME/steer.json`, written by the steer-settings mod.
pub fn config() -> Value {
    std::fs::read_to_string(crate::mods::app_dir().join("steer.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

/// `$STEER_HOME/bin/steer`: a two-line script that runs this binary with this
/// home, so mods, agents and the status lines of sessions started from a core
/// (which doesn't share the app's environment) all reach the same Steer.
pub fn install_shim() {
    let Ok(exe) = std::env::current_exe() else { return };
    let dir = crate::mods::app_dir().join("bin");
    let path = dir.join("steer");
    let home = crate::mods::app_dir();
    let text = format!(
        "#!/bin/sh\n# Written by Steer on every start.\nSTEER_HOME={} exec {} \"$@\"\n",
        shell_quote(&home.to_string_lossy()),
        shell_quote(&exe.to_string_lossy())
    );
    if std::fs::read_to_string(&path).ok().as_deref() == Some(text.as_str()) {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    if std::fs::write(&path, text).is_ok() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
        }
    }
}

pub fn shim() -> String {
    crate::mods::app_dir().join("bin/steer").to_string_lossy().into_owned()
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// A TOML basic string (a JSON string is one) for codex's `-c key=value`.
fn toml_string(s: &str) -> String {
    Value::String(s.to_owned()).to_string()
}

/// The collaboration rules a main session starts with (DESIGN.md 7.3), from
/// steer.json's `collab`; the settings screen previews this same text. `me`:
/// the session's own terminal, which its children report to.
pub fn rules(cfg: &Value, me: Option<&str>) -> String {
    let c = cfg.get("collab").cloned().unwrap_or(Value::Null);
    let allowed: Vec<String> = c.get("allowed").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .filter(|a: &Vec<String>| !a.is_empty())
        .unwrap_or_else(|| vec!["claude".into(), "codex".into()]);
    let max = c.get("max").and_then(Value::as_u64).unwrap_or(3);
    let writable = c.get("default_permission").and_then(Value::as_str) == Some("write");
    let new_worktree = c.get("new_worktree").and_then(Value::as_bool).unwrap_or(true);
    let report = c.get("report").and_then(Value::as_bool).unwrap_or(true);
    let shim = shim();
    let first = &allowed[0];
    let mut out = vec![
        "先运行 hc --skill 了解 herdr 的用法。".to_owned(),
        format!("你可以用 hc run --bg 调用子 Agent：只能是 {}，同时最多 {max} 个。", allowed.join(" 或 ")),
        format!("启动子 Agent 时用 {shim} run <agent> --child --task \"<任务>\" 作为命令（例如 hc run --bg --name tests -- {shim} run {first} --child --task \"补对比度测试\"），这样它有统一的状态栏。"),
    ];
    out.push(if writable { "子 Agent 默认可写。".to_owned() } else { "子 Agent 默认只读，只分析和汇报，不改文件。".to_owned() });
    if new_worktree {
        out.push("需要改代码的子 Agent，先用 git worktree add .worktrees/<名字> -b <分支> 新建 worktree（并确认 .git/info/exclude 里有 /.worktrees/，不要改 .gitignore），再用 hc run --cwd 让它在那里工作；不要让多个 Agent 改同一个目录。".to_owned());
    }
    if report {
        out.push(match me.filter(|t| !t.is_empty()) {
            Some(me) => format!("你的终端是 {me}。要求子 Agent 完成或受阻时用 hc send {me} 向你汇报（直接写 {me}，不用再查）。"),
            None => "要求子 Agent 完成或受阻时用 hc send 向你汇报。".to_owned(),
        });
    }
    out.push("用户也可能在 Steer 里直接给你派子 Agent，它们同样会用 hc send 向你汇报；照常接收，汇总进你的工作。".to_owned());
    out.join("\n")
}

/// `steer rules`: the collaboration rules a main session here starts with.
/// `steer rules --send <terminal>`: types them, for that terminal, into the
/// agent running there as one message (a session started with no task has
/// none yet). Refused when the terminal's shell has it: no agent to read them.
pub fn rules_cli(args: &[String]) -> i32 {
    let cfg = config();
    match args {
        [] => {
            println!("{}", rules(&cfg, me().as_deref()));
            0
        }
        [flag, t] if flag == "--send" => {
            let hc = crate::core_bin::path();
            let mut get = std::process::Command::new(&hc);
            get.args(["get", t, "--json"]);
            let Some(d) = output_within(get, std::time::Duration::from_secs(2)).and_then(|o| serde_json::from_slice::<Value>(&o).ok()) else {
                eprintln!("steer rules: cannot read terminal {t}");
                return 1;
            };
            if !agent_runs(&d) {
                eprintln!("steer rules: no agent runs in {t} (its shell is in front): nothing sent");
                return 1;
            }
            let message = rules_message(&cfg, t);
            match std::process::Command::new(&hc).args(["send", t.as_str(), message.as_str()]).output() {
                Ok(o) if o.status.success() => 0,
                Ok(o) => {
                    eprintln!("steer rules: hc send {t}: {}", String::from_utf8_lossy(&o.stderr).trim());
                    1
                }
                Err(e) => {
                    eprintln!("steer rules: cannot run hc: {e}");
                    1
                }
            }
        }
        _ => {
            eprintln!("usage: steer rules [--send <terminal>]");
            2
        }
    }
}

/// The rules for the agent in `terminal`, as one line: one message, not one per line.
fn rules_message(cfg: &Value, terminal: &str) -> String {
    rules(cfg, Some(terminal)).lines().collect::<Vec<_>>().join(" ")
}

/// Whether something other than the terminal's shell is in front
/// (`hc get --json`'s foreground): archive's at_shell, turned around.
fn agent_runs(d: &Value) -> bool {
    !crate::archive::at_shell(d)
}

/// The few rules a child session works by: herdr's skill, the permission the
/// collaboration settings give children, and whom to report to.
pub fn child_rules(cfg: &Value, parent: Option<&str>) -> String {
    let writable = cfg.pointer("/collab/default_permission").and_then(Value::as_str) == Some("write");
    let mut out = vec![
        "先运行 hc --skill 了解 herdr 的用法。".to_owned(),
        if writable {
            "你是子 Agent，可以改文件：只在交给你的目录（worktree）里改。".to_owned()
        } else {
            "你是只读子 Agent：只分析和汇报，不改文件。".to_owned()
        },
    ];
    if let Some(p) = parent.filter(|p| !p.is_empty()) {
        out.push(format!("完成或受阻时用 hc send {p} 向主 Agent 汇报（直接写 {p}，不用再查）。"));
    }
    out.join("\n")
}

/// How Steer starts one agent: the program and the flags that give this
/// session (only this one) Steer's status line and rules.
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    /// Environment set for this agent's process only (on top of the one it inherits).
    pub env: Vec<(String, std::ffi::OsString)>,
}

/// Where a session starts: its own terminal (`me`), the terminal of the main
/// session that started it (`parent`, for a child), and the user's home
/// (where PinGate's `~/.local/bin/agy` is).
pub struct Place<'a> {
    pub me: Option<&'a str>,
    pub parent: Option<&'a str>,
    pub user_home: &'a Path,
}

/// `steer run <agent> [--task TEXT] [--child] [-- extra args]`.
/// `resume`: go on with an earlier conversation, by its id, or the folder's
/// latest (`Some(None)`); nothing is sent to it. The session's terminal and
/// the user's home come from the environment; a child's parent from
/// herdr-core, asked once.
#[allow(clippy::too_many_arguments)]
pub fn launch(agent: &str, task: Option<&str>, child: bool, extra: &[String], cfg: &Value, home: &Path, session: Option<&str>, resume: Option<Option<&str>>) -> Result<Launch, String> {
    let me = me();
    let parent = if child { me.as_deref().and_then(parent_of) } else { None };
    let user_home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let place = Place { me: me.as_deref(), parent: parent.as_deref(), user_home: &user_home };
    launch_in(agent, task, child, extra, cfg, home, session, resume, &place)
}

/// The terminal that started this one (`hc get <terminal> --json`'s `parent`),
/// waiting on the core at most a second.
fn parent_of(terminal: &str) -> Option<String> {
    let mut cmd = std::process::Command::new(crate::core_bin::path());
    cmd.args(["get", terminal, "--json"]);
    let v: Value = serde_json::from_slice(&output_within(cmd, std::time::Duration::from_secs(1))?).ok()?;
    v.get("parent").and_then(Value::as_str).filter(|p| !p.is_empty()).map(str::to_owned)
}

/// A command's stdout, or None when it can't start or runs past `limit`
/// (then it is killed).
fn output_within(mut cmd: std::process::Command, limit: std::time::Duration) -> Option<Vec<u8>> {
    use std::process::Stdio;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out.read_to_end(&mut b);
        b
    });
    let deadline = std::time::Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    reader.join().ok()
}

/// `launch` with the place given.
#[allow(clippy::too_many_arguments)]
fn launch_in(agent: &str, task: Option<&str>, child: bool, extra: &[String], cfg: &Value, home: &Path, session: Option<&str>, resume: Option<Option<&str>>, at: &Place) -> Result<Launch, String> {
    let a = cfg.get("agents").and_then(|v| v.get(agent)).cloned().unwrap_or(Value::Null);
    let model = a.get("model").and_then(Value::as_str).filter(|s| !s.is_empty());
    let effort = a.get("effort").and_then(Value::as_str).filter(|s| !s.is_empty());
    let status = format!("{} statusline {agent}", shell_quote(&shim()));
    let pinned = at.user_home.join(".local/bin/agy");
    // Every session gets its rules: a main session the collaboration rules, a
    // child the few it works by. A resumed conversation has its messages
    // already: only a per-run system prompt (Claude Code, droid) is given
    // again; nothing is sent.
    let new = resume.is_none();
    let rules = if child { child_rules(cfg, at.parent) } else { rules(cfg, at.me) };
    let task = if new { task } else { None };
    // Rules travel in the system prompt where a CLI takes one; else in the
    // first message, ahead of the task.
    // With no task nothing is sent (a blank session costs no turn): its rules
    // can be sent later with `steer rules --send <terminal>`.
    let first_message = task.filter(|_| new).map(|t| format!("{rules}\n\n---\n\n{t}"));
    let user_args = match a.get("args").and_then(Value::as_str) {
        Some(s) => split_args(s).map_err(|e| format!("agents.{agent}.args: {e}"))?,
        None => Vec::new(),
    };
    let mut args: Vec<String> = Vec::new();
    let mut env: Vec<(String, std::ffi::OsString)> = Vec::new();
    let program = match agent {
        "claude" => {
            args.push("--settings".into());
            args.push(serde_json::json!({ "statusLine": { "type": "command", "command": status, "padding": 0 } }).to_string());
            args.extend(["--append-system-prompt".into(), rules.clone()]);
            match resume {
                Some(Some(id)) => args.extend(["--resume".into(), id.into()]),
                Some(None) => args.push("--continue".into()),
                None => if let Some(id) = session { args.extend(["--session-id".into(), id.into()]); },
            }
            if let Some(m) = model { args.extend(["--model".into(), m.into()]); }
            if let Some(e) = effort { args.extend(["--effort".into(), e.into()]); }
            args.extend(user_args);
            args.extend(extra.iter().cloned());
            positional(&mut args, task);
            program_of(&a, "claude")
        }
        "droid" => {
            // droid takes no model or effort flags: they go in the settings
            // file it merges for this run only, as its session defaults.
            let mut settings = serde_json::json!({ "statusLine": { "command": status, "padding": 0 } });
            let mut defaults = serde_json::Map::new();
            if let Some(m) = model { defaults.insert("model".into(), m.into()); }
            if let Some(e) = effort { defaults.insert("reasoningEffort".into(), e.into()); }
            if !defaults.is_empty() {
                settings["sessionDefaultSettings"] = defaults.into();
            }
            let file = home.join("run/droid-statusline.json");
            private_dir(&home.join("run"));
            // Shared by every droid session: a rename, so one starting meanwhile never reads half of it.
            write_atomic(&file, settings.to_string().as_bytes()).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
            args.extend(["--settings".into(), file.to_string_lossy().into_owned()]);
            // droid polls `gh pr view` and `pmset -g systemstate` every 60 s,
            // with no setting to stop it: two small scripts first on this
            // session's PATH answer those exact calls (agents.droid.quiet_polls,
            // on unless false).
            if cfg!(unix) && a.get("quiet_polls").and_then(Value::as_bool) != Some(false) {
                let dir = droid_bin(home)?;
                env.push(("PATH".into(), path_with_first(&dir, std::env::var_os("PATH"))));
            }
            args.extend(["--append-system-prompt".into(), rules.clone()]);
            match resume {
                Some(Some(id)) => args.extend(["--resume".into(), id.into()]),
                Some(None) => args.extend(["--resume".into(), "--last".into()]),
                None => {}
            }
            args.extend(user_args);
            args.extend(extra.iter().cloned());
            positional(&mut args, task);
            program_of(&a, "droid")
        }
        "agy" | "antigravity" => {
            // Always PinGate's script: the agy on PATH goes to Google directly.
            if !pinned.is_file() {
                return Err(format!("{} is missing: Antigravity only runs through PinGate's script", pinned.display()));
            }
            args.push("--settings".into());
            args.push(serde_json::json!({ "statusLine": { "type": "command", "command": status } }).to_string());
            if let Some(m) = model { args.extend(["--model".into(), m.into()]); }
            if let Some(e) = effort { args.extend(["--effort".into(), e.into()]); }
            args.extend(user_args);
            args.extend(extra.iter().cloned());
            match resume {
                Some(Some(id)) => args.extend(["--conversation".into(), id.into()]),
                Some(None) => args.push("--continue".into()),
                // The rules come first, so the message never starts with "-".
                None => if let Some(m) = first_message { args.extend(["--prompt-interactive".into(), m]); },
            }
            pinned.to_string_lossy().into_owned()
        }
        "codex" => {
            match resume {
                Some(Some(id)) => args.extend(["resume".into(), id.into()]),
                Some(None) => args.extend(["resume".into(), "--last".into()]),
                None => {}
            }
            args.extend(["-c".into(), "tui.status_line=[\"run-state\",\"model-with-reasoning\",\"context-used\",\"five-hour-limit\",\"weekly-limit\"]".into()]);
            // Codex's developer instructions, for this session only; a resumed
            // conversation has them already. This replaces (for this run) any
            // developer_instructions the user set in their own Codex config.
            if new {
                args.extend(["-c".into(), format!("developer_instructions={}", toml_string(&rules))]);
            }
            if let Some(m) = model { args.extend(["-m".into(), m.into()]); }
            if let Some(e) = effort { args.extend(["-c".into(), format!("model_reasoning_effort={}", toml_string(e))]); }
            args.extend(user_args);
            args.extend(extra.iter().cloned());
            positional(&mut args, task);
            program_of(&a, "codex")
        }
        "devin" => {
            match resume {
                Some(Some(id)) => args.extend(["--resume".into(), id.into()]),
                Some(None) => args.push("--continue".into()),
                None => {}
            }
            // Devin has a model flag but no effort one. On a resume the model
            // flag would switch the conversation's own model: only new ones.
            if new && let Some(m) = model { args.extend(["--model".into(), m.into()]); }
            args.extend(user_args);
            args.extend(extra.iter().cloned());
            positional(&mut args, first_message.as_deref());
            program_of(&a, "devin")
        }
        other => return Err(format!("unknown agent {other:?}: claude, codex, agy, droid or devin")),
    };
    refuse_unpinned_agy(&program, &pinned)?;
    Ok(Launch { program, args, env })
}

/// Removes the folder the script runs from (`${0%/*}`: the PATH entry it was
/// found through, every time it is there) from PATH and runs the real program
/// of that name, with the same arguments. No other process is started; with
/// no real program it fails as a shell does (127).
const PASS_ON: &str = r#"here=${0%/*}
rest=$PATH:
new=
while [ -n "$rest" ]; do
  p=${rest%%:*}
  rest=${rest#*:}
  [ "$p" = "$here" ] || new=$new:$p
done
PATH=${new#:}
export PATH
command -v "${0##*/}" >/dev/null 2>&1 || { echo "${0##*/}: command not found" >&2; exit 127; }
exec "${0##*/}" "$@"
"#;

/// `$STEER_HOME/run/droid-bin/gh`: answers only droid's footer PR poll.
const DROID_GH: &str = r#"#!/bin/sh
# Steer, for the droid sessions it starts: droid runs
# `gh pr view --json url,number,baseRefName` every 60 s for its footer's PR
# status (and gh then runs git). Steer stops that poll: this exact call gets
# "no pull request" without running gh. Everything else goes to the real gh.
if [ $# -eq 4 ] && [ "$1" = pr ] && [ "$2" = view ] && [ "$3" = --json ] && [ "$4" = url,number,baseRefName ]; then
  echo "no pull requests found for branch" >&2
  exit 1
fi
"#;

/// `$STEER_HOME/run/droid-bin/pmset`: answers only droid's dark-wake probe.
const DROID_PMSET: &str = r#"#!/bin/sh
# Steer, for the droid sessions it starts: droid's automation scheduler runs
# `pmset -g systemstate` every 60 s to see whether the Mac is in dark wake.
# Steer stops that probe: this exact call gets "fully awake" without running
# pmset. Everything else goes to the real pmset.
if [ $# -eq 2 ] && [ "$1" = -g ] && [ "$2" = systemstate ]; then
  echo "Current Power State: 4"
  echo "Current System Capabilities are: CPU Graphics Audio Network"
  exit 0
fi
"#;

/// Writes droid's two scripts in `$STEER_HOME/run/droid-bin` (0700, a file
/// only rewritten when it differs) and gives the folder.
fn droid_bin(home: &Path) -> Result<std::path::PathBuf, String> {
    let dir = home.join("run/droid-bin");
    private_dir(&dir);
    for (name, head) in [("gh", DROID_GH), ("pmset", DROID_PMSET)] {
        let file = dir.join(name);
        let body = format!("{head}{PASS_ON}");
        let same = std::fs::read(&file).is_ok_and(|b| b == body.as_bytes());
        #[cfg(unix)]
        let same = same && {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(&file).is_ok_and(|m| m.permissions().mode() & 0o7777 == 0o700)
        };
        if !same {
            // A rename: a droid running it meanwhile reads the old or the new one, whole.
            write_atomic_mode(&file, body.as_bytes(), 0o700).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
        }
    }
    Ok(dir)
}

/// `dir` first, then the PATH given (a usual one when there is none).
fn path_with_first(dir: &Path, path: Option<std::ffi::OsString>) -> std::ffi::OsString {
    let mut out = dir.as_os_str().to_owned();
    out.push(":");
    match path.filter(|p| !p.is_empty()) {
        Some(p) => out.push(p),
        None => out.push("/usr/bin:/bin:/usr/sbin:/sbin"),
    }
    out
}

/// Antigravity only through PinGate's script: a program (an `agents.<x>.path`,
/// or a name on PATH) that is, or links to, another agy or Antigravity binary
/// is refused, whatever agent it was set for.
fn refuse_unpinned_agy(program: &str, pinned: &Path) -> Result<(), String> {
    let given = Path::new(program);
    let found = if given.components().count() > 1 {
        Some(given.to_path_buf())
    } else {
        std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(program)).find(|f| f.is_file()))
    };
    let real = found.as_deref().and_then(|f| f.canonicalize().ok());
    let pinned_real = pinned.canonicalize().unwrap_or_else(|_| pinned.to_path_buf());
    let is_agy = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).is_some_and(|n| n == "agy" || n.contains("antigravity"));
    let looks = is_agy(given) || found.as_deref().is_some_and(is_agy) || real.as_deref().is_some_and(is_agy);
    if looks && real.as_deref() != Some(pinned_real.as_path()) {
        return Err(format!("{program} is Antigravity but not PinGate's script {}: refused", pinned.display()));
    }
    Ok(())
}

/// A random (v4) UUID, from the system's random source.
fn new_uuid() -> String {
    let mut b = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut b);
    } else {
        let n = crate::archive::now_ms().to_le_bytes();
        b[..8].copy_from_slice(&n);
        b[8..12].copy_from_slice(&std::process::id().to_le_bytes());
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// `agents.<x>.args`, split like a shell does. A word starting with an
/// unquoted `#` would start a comment there and drop the rest: an error
/// instead (quote it: '#x').
fn split_args(s: &str) -> Result<Vec<String>, String> {
    let (mut quote, mut escaped, mut word_start) = (None, false, true);
    for c in s.chars() {
        if escaped {
            (escaped, word_start) = (false, false);
            continue;
        }
        match (quote, c) {
            (None | Some('"'), '\\') => escaped = true,
            (None, '\'' | '"') => quote = Some(c),
            (Some(q), _) if c == q => quote = None,
            (None, '#') if word_start => return Err(format!("{s:?}: a word starts with #, which a shell reads as a comment; quote it")),
            _ => {}
        }
        word_start = quote.is_none() && !escaped && c.is_whitespace();
    }
    shlex::split(s).ok_or_else(|| format!("unbalanced quotes in {s:?}"))
}

/// The task (or first message), after `--`, so one that starts with "-" is not read as a flag.
fn positional(args: &mut Vec<String>, t: Option<&str>) {
    if let Some(t) = t {
        args.extend(["--".into(), t.into()]);
    }
}

fn program_of(a: &Value, name: &str) -> String {
    a.get("path").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| name.to_owned())
}

/// Runs `steer run ...`: replaces this process with the agent.
pub fn run(args: &[String]) -> i32 {
    let Some(agent) = args.first() else {
        eprintln!("usage: steer run <claude|codex|agy|droid|devin> [--task TEXT] [--child] [-- extra args]");
        return 2;
    };
    let mut task = None;
    let mut task_file = None;
    let mut child = false;
    let mut resume = false;
    let mut extra = Vec::new();
    let mut it = args[1..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--task" => task = it.next().cloned(),
            "--task-file" => task_file = it.next().cloned(),
            "--child" => child = true,
            "--resume" => resume = true,
            "--" => { extra.extend(it.by_ref().cloned()); }
            other => extra.push(other.to_owned()),
        }
    }
    if let Some(f) = task_file {
        match std::fs::read_to_string(&f) {
            Ok(t) => task = Some(t),
            Err(e) => { eprintln!("steer run: cannot read {f}: {e}"); return 1; }
        }
    }
    let cfg = config();
    let terminal = std::env::var("HC_TERMINAL_ID").ok().filter(|t| !t.is_empty());
    let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    // The shell (or program) that runs this, which outlives the agent, and the terminal's identity.
    let origin = terminal.as_deref().map(crate::archive::origin).unwrap_or_default();
    if let Some(t) = &terminal {
        // Steer, not Revive, brings this terminal's agents back.
        crate::archive::label_revive_off(t);
    }
    // Core re-running a lost child's command: go on with its conversation, send nothing.
    let rerun = !resume && terminal.as_deref().is_some_and(|t| crate::archive::rerun_after_loss(t, agent, &origin));
    resume |= rerun;
    if resume && task.is_some() {
        eprintln!("steer run: going on with the earlier conversation; the task is not sent again");
    }
    // Claude Code takes the session id it will use: the archive knows it from the start.
    let session = (agent == "claude" && !resume).then(new_uuid);
    // Going on with a conversation: the archive's, only if it was this agent's.
    let resume_id = if resume { terminal.as_deref().and_then(|t| crate::archive::resume_native(t, agent)) } else { None };
    // Nothing automatic takes the folder's latest conversation (maybe another
    // terminal's); a person resuming by hand still may.
    if rerun && resume_id.is_none() {
        if let Some(t) = &terminal {
            crate::archive::end_lost_segment(t, agent);
        }
        eprintln!("steer run: the lost conversation can't be found; not starting {agent} again");
        return 1;
    }
    let resume_arg = resume.then_some(resume_id.as_deref());
    let launch = match launch(agent, task.as_deref(), child, &extra, &cfg, &crate::mods::app_dir(), session.as_deref(), resume_arg) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("steer run: {e}");
            return 1;
        }
    };
    // Recorded once the start is known to be possible.
    let started = terminal.as_deref().map(|t| {
        if resume {
            crate::archive::resumed_segment(t, agent, &cwd, &origin)
        } else {
            crate::archive::start_segment(t, agent, &cwd, session.as_deref(), &origin)
        }
    });
    let mut cmd = std::process::Command::new(&launch.program);
    cmd.args(&launch.args);
    // Only this agent's process (droid's PATH with its two scripts first).
    for (k, v) in &launch.env {
        cmd.env(k, v);
    }
    // A session Steer starts is its own: nothing from the shell that started Steer.
    for (k, _) in std::env::vars_os() {
        let k = k.to_string_lossy();
        if k == "CLAUDECODE" || k.starts_with("CLAUDE_CODE_") {
            cmd.env_remove(k.as_ref());
        }
    }
    // The agent replaces this process; a detached watcher ends its segment
    // when it exits with its shell still there (the person quit it).
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        if let (Some(t), Some(at)) = (&terminal, started) {
            crate::archive::watch_agent(t, at, &origin);
        }
        let e = cmd.exec();
        eprintln!("steer run: cannot start {}: {e}", launch.program);
        if let (Some(t), Some(at)) = (&terminal, started) {
            crate::archive::end_segment(t, at);
        }
        1
    }
    #[cfg(not(unix))]
    {
        let code = match cmd.status() {
            Ok(s) => s.code().unwrap_or(1),
            Err(e) => { eprintln!("steer run: cannot start {}: {e}", launch.program); 1 }
        };
        if let (Some(t), Some(at)) = (&terminal, started) {
            crate::archive::end_segment(t, at);
        }
        code
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    /// A scratch folder of this test's own (tests run in parallel).
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("steer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn has(args: &[String], pair: [&str; 2]) -> bool {
        args.windows(2).any(|w| w == pair)
    }

    #[test]
    fn resuming_goes_on_with_the_conversation_and_sends_nothing() {
        let home = std::path::Path::new("/tmp/steer-test-home");
        let cfg = Value::Null;
        let c = launch("claude", Some("修复登录"), false, &[], &cfg, home, None, Some(Some("abc"))).unwrap();
        assert!(c.args.windows(2).any(|w| w == ["--resume", "abc"]) && !c.args.iter().any(|a| a == "修复登录" || a == "--session-id"));
        let x = launch("codex", Some("补测试"), false, &[], &cfg, home, None, Some(None)).unwrap();
        assert_eq!(&x.args[..2], ["resume", "--last"]);
        assert!(!x.args.iter().any(|a| a.contains("补测试")));
        let v = launch("devin", Some("看日志"), false, &[], &cfg, home, None, Some(Some("s1"))).unwrap();
        assert!(v.args.windows(2).any(|w| w == ["--resume", "s1"]) && !v.args.iter().any(|a| a == "--"));
        let d = launch("droid", None, false, &[], &cfg, home, None, Some(Some("d1"))).unwrap();
        assert!(d.args.windows(2).any(|w| w == ["--resume", "d1"]));
    }

    #[test]
    fn rules_follow_every_collab_switch() {
        let d = rules(&Value::Null, None);
        assert!(d.contains("只能是 claude 或 codex，同时最多 3 个"), "{d}");
        assert!(d.contains("子 Agent 默认只读，只分析和汇报，不改文件。"));
        assert!(d.contains("git worktree add .worktrees/") && d.contains("确认 .git/info/exclude 里有 /.worktrees/"));
        assert!(d.contains("要求子 Agent 完成或受阻时用 hc send 向你汇报。") && !d.contains("你的终端是"));

        let off = rules(&json!({"collab": {"default_permission": "write", "new_worktree": false, "report": false}}), Some("t4"));
        assert!(off.contains("子 Agent 默认可写。") && !off.contains("默认只读"));
        assert!(!off.contains("git worktree") && !off.contains(".git/info/exclude"));
        assert!(!off.contains("要求子 Agent 完成或受阻") && !off.contains("t4"), "{off}");

        let me = rules(&Value::Null, Some("t4"));
        assert!(me.contains("你的终端是 t4") && me.contains("hc send t4"), "{me}");

        let empty = rules(&json!({"collab": {"allowed": [], "max": 5}}), None);
        assert!(empty.contains("只能是 claude 或 codex，同时最多 5 个"), "{empty}");
        let one = rules(&json!({"collab": {"allowed": ["droid"]}}), None);
        assert!(one.contains("只能是 droid，") && one.contains("run droid --child"), "{one}");
    }

    #[test]
    fn agy_and_droid_launch() {
        let home = scratch("agy-droid");
        let user = home.join("user");
        let null = Value::Null;

        // Antigravity only through PinGate's script in the user's home.
        let missing = launch_in("agy", Some("看看"), false, &[], &null, &home, None, None, &Place { me: None, parent: None, user_home: &user }).err().unwrap();
        assert!(missing.contains(".local/bin/agy"), "{missing}");
        std::fs::create_dir_all(user.join(".local/bin")).unwrap();
        std::fs::write(user.join(".local/bin/agy"), "#!/bin/sh\n").unwrap();
        let a = launch_in("agy", Some("看看"), false, &[], &null, &home, None, None, &Place { me: None, parent: None, user_home: &user }).unwrap();
        assert_eq!(a.program, user.join(".local/bin/agy").to_string_lossy());
        let i = a.args.iter().position(|x| x == "--prompt-interactive").unwrap();
        assert!(a.args[i + 1].starts_with("先运行 hc --skill") && a.args[i + 1].ends_with("看看"));
        assert!(a.args.iter().any(|x| x.contains("statusline agy")));
        let r = launch_in("agy", Some("看看"), false, &[], &null, &home, None, Some(Some("c1")), &Place { me: None, parent: None, user_home: &user }).unwrap();
        assert!(has(&r.args, ["--conversation", "c1"]) && !r.args.iter().any(|x| x.starts_with("--prompt-interactive")));

        // droid: its status line settings in a file of Steer's home.
        let d = launch_in("droid", Some("修"), false, &[], &null, &home, None, None, &Place { me: Some("t2"), parent: None, user_home: &user }).unwrap();
        let file = home.join("run/droid-statusline.json");
        assert!(std::fs::read_to_string(&file).unwrap().contains("statusline droid"));
        let f = file.to_string_lossy().into_owned();
        assert!(has(&d.args, ["--settings", f.as_str()]));
        let i = d.args.iter().position(|x| x == "--append-system-prompt").unwrap();
        assert!(d.args[i + 1].contains("hc send t2"));
        assert_eq!(&d.args[d.args.len() - 2..], ["--", "修"]);
        let last = launch_in("droid", None, false, &[], &null, &home, None, Some(None), &Place { me: None, parent: None, user_home: &user }).unwrap();
        assert!(has(&last.args, ["--resume", "--last"]));

        // The user's own path and arguments, split like a shell does.
        let cfg = json!({"agents": {"droid": {"path": "/opt/droid", "args": "--model 'a b' --x=\"c d\" plain"}}});
        let o = launch_in("droid", None, true, &[], &cfg, &home, None, None, &Place { me: None, parent: None, user_home: &user }).unwrap();
        assert_eq!(o.program, "/opt/droid");
        assert!(has(&o.args, ["--model", "a b"]) && has(&o.args, ["--x=c d", "plain"]), "{:?}", o.args);
        let bad = json!({"agents": {"droid": {"args": "'oops"}}});
        assert!(launch_in("droid", None, true, &[], &bad, &home, None, None, &Place { me: None, parent: None, user_home: &user }).is_err());

        // Claude Code: its own session id on a new session, none on resume.
        let id = "00000000-0000-4000-8000-000000000000";
        let n = launch_in("claude", Some("t"), false, &[], &null, &home, Some(id), None, &Place { me: None, parent: None, user_home: &user }).unwrap();
        assert!(has(&n.args, ["--session-id", id]));
        let c = launch_in("claude", Some("t"), false, &[], &null, &home, Some(id), Some(None), &Place { me: None, parent: None, user_home: &user }).unwrap();
        assert!(c.args.iter().any(|x| x == "--continue") && !c.args.iter().any(|x| x == "--session-id" || x == "t"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn task_starting_with_dash_is_positional() {
        let home = scratch("dash");
        let user = home.join("user");
        std::fs::create_dir_all(user.join(".local/bin")).unwrap();
        std::fs::write(user.join(".local/bin/agy"), "").unwrap();
        for agent in ["claude", "droid", "codex"] {
            let l = launch_in(agent, Some("-v 修"), true, &[], &Value::Null, &home, None, None, &Place { me: None, parent: None, user_home: &user }).unwrap();
            assert_eq!(&l.args[l.args.len() - 2..], ["--", "-v 修"], "{agent}");
        }
        // Devin and agy take it after the rules, in one message that starts with them.
        let v = launch_in("devin", Some("-v 修"), true, &[], &Value::Null, &home, None, None, &Place { me: None, parent: None, user_home: &user }).unwrap();
        assert_eq!(v.args[v.args.len() - 2], "--");
        assert!(v.args.last().unwrap().starts_with("先运行") && v.args.last().unwrap().ends_with("---\n\n-v 修"));
        let a = launch_in("agy", Some("-v 修"), true, &[], &Value::Null, &home, None, None, &Place { me: None, parent: None, user_home: &user }).unwrap();
        let i = a.args.iter().position(|x| x == "--prompt-interactive").unwrap();
        assert!(a.args[i + 1].starts_with("先运行") && a.args[i + 1].ends_with("-v 修"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn rules_injected_without_task() {
        let home = scratch("no-task");
        let user = home.join("user");
        std::fs::create_dir_all(user.join(".local/bin")).unwrap();
        std::fs::write(user.join(".local/bin/agy"), "").unwrap();
        let null = Value::Null;
        let r = rules(&null, Some("t9"));

        let x = launch_in("codex", None, false, &[], &null, &home, None, None, &Place { me: Some("t9"), parent: None, user_home: &user }).unwrap();
        let dev = x.args.iter().find(|a| a.starts_with("developer_instructions=")).expect("codex gets developer instructions");
        assert_eq!(dev, &format!("developer_instructions={}", serde_json::to_string(&r).unwrap()));
        assert!(!dev.contains('\n') && dev.contains("hc send t9"));
        assert!(!x.args.iter().any(|a| a == "--"));
        let xr = launch_in("codex", None, false, &[], &null, &home, None, Some(None), &Place { me: Some("t9"), parent: None, user_home: &user }).unwrap();
        assert!(!xr.args.iter().any(|a| a.starts_with("developer_instructions=")));

        // agy and Devin with no task: nothing sent (no turn); rules + task when there is one.
        let a = launch_in("agy", None, false, &[], &null, &home, None, None, &Place { me: Some("t9"), parent: None, user_home: &user }).unwrap();
        assert!(!a.args.iter().any(|x| x == "--prompt-interactive"), "{:?}", a.args);
        let at = launch_in("agy", Some("任务"), false, &[], &null, &home, None, None, &Place { me: Some("t9"), parent: None, user_home: &user }).unwrap();
        assert!(has(&at.args, ["--prompt-interactive", format!("{r}\n\n---\n\n任务").as_str()]));

        let v = launch_in("devin", None, false, &[], &null, &home, None, None, &Place { me: Some("t9"), parent: None, user_home: &user }).unwrap();
        assert!(!v.args.iter().any(|x| x == "--"), "{:?}", v.args);
        let vt = launch_in("devin", Some("任务"), false, &[], &null, &home, None, None, &Place { me: Some("t9"), parent: None, user_home: &user }).unwrap();
        assert_eq!(&vt.args[vt.args.len() - 2..], ["--".to_owned(), format!("{r}\n\n---\n\n任务")]);
        let vr = launch_in("devin", None, false, &[], &null, &home, None, Some(None), &Place { me: Some("t9"), parent: None, user_home: &user }).unwrap();
        assert!(!vr.args.iter().any(|a| a == "--" || a == &r));

        // A child gets its own few rules with its task.
        let c = launch_in("devin", Some("查"), true, &[], &null, &home, None, None, &Place { me: Some("t9"), parent: Some("t5"), user_home: &user }).unwrap();
        assert_eq!(c.args, ["--".to_owned(), format!("{}\n\n---\n\n查", child_rules(&null, Some("t5")))]);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn rules_sent_on_demand_are_one_message_for_that_terminal() {
        let cfg = json!({"collab": {"allowed": ["droid", "codex"], "max": 4, "default_permission": "write"}});
        let m = rules_message(&cfg, "t4");
        assert!(!m.contains('\n'), "{m}");
        assert!(m.starts_with("先运行 hc --skill") && m.contains("只能是 droid 或 codex，同时最多 4 个") && m.contains("子 Agent 默认可写。"), "{m}");
        assert!(m.contains("你的终端是 t4") && m.contains("hc send t4"), "{m}");
    }

    #[test]
    fn rules_are_sent_only_to_an_agent() {
        assert!(!agent_runs(&json!({"address": "t1"})), "no foreground");
        assert!(!agent_runs(&json!({"foreground": null})));
        assert!(!agent_runs(&json!({"foreground": {"name": "zsh"}})));
        assert!(!agent_runs(&json!({"foreground": {"name": "-bash"}})));
        assert!(agent_runs(&json!({"foreground": {"name": "devin", "argv": ["devin"]}})));
        assert!(agent_runs(&json!({"foreground": {"name": "node"}})));
    }

    #[test]
    fn codex_effort_is_a_toml_string() {
        let cfg = json!({"agents": {"codex": {"effort": "hi\"gh\\"}}});
        let x = launch_in("codex", None, true, &[], &cfg, Path::new("/tmp"), None, None, &Place { me: None, parent: None, user_home: Path::new("/nonexistent") }).unwrap();
        assert!(has(&x.args, ["-c", r#"model_reasoning_effort="hi\"gh\\""#]), "{:?}", x.args);
    }

    fn fresh_states() -> States {
        States { written: Some(StateMap::new()), swept: false }
    }

    #[test]
    fn the_app_keeps_each_terminals_state_for_the_status_line() {
        let root = scratch("states");
        let dir = root.join("run/status");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("app.pid"), std::process::id().to_string()).unwrap();
        // Left by an earlier app that crashed: t7 went meanwhile.
        std::fs::write(dir.join("t7.state"), "working").unwrap();
        std::fs::write(dir.join("t1.state"), "blocked").unwrap();
        let mut states = fresh_states();
        let live = json!({"terminals": [{"address": "t1", "status": {"state": "working"}}, {"address": "t2", "status": null}]});
        note_states_in(&dir, &mut states, &live);
        assert!(!dir.join("t7.state").exists(), "the first snapshot sweeps what an earlier app left");
        assert_eq!(state_of(&dir, "t1").as_deref(), Some("working"));
        assert_eq!(state_of(&dir, "t2"), None);
        // Nothing changed: nothing written (a stray edit stays).
        std::fs::write(dir.join("t1.state"), "x").unwrap();
        note_states_in(&dir, &mut states, &live);
        assert_eq!(state_of(&dir, "t1").as_deref(), Some("x"));
        // t1 done, t2 gone.
        note_states_in(&dir, &mut states, &json!({"terminals": [{"address": "t1", "status": "done"}]}));
        assert_eq!(state_of(&dir, "t1").as_deref(), Some("done"));
        assert!(!dir.join("t2.state").exists());
        // The app quits; an event handled after that writes nothing.
        forget_in(&dir, &mut states);
        assert!(!dir.join("t1.state").exists() && !dir.join("app.pid").exists());
        note_states_in(&dir, &mut states, &live);
        assert!(!dir.join("t1.state").exists(), "nothing written after the quit");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn states_of_an_app_that_is_gone_are_not_shown() {
        let root = scratch("states-dead");
        let dir = root.join("run/status");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("t1.state"), "working").unwrap();
        assert_eq!(state_of(&dir, "t1"), None, "no app.pid: no app keeps it");
        let mut gone = std::process::Command::new("true").spawn().unwrap();
        let pid = gone.id();
        gone.wait().unwrap();
        std::fs::write(dir.join("app.pid"), pid.to_string()).unwrap();
        assert_eq!(state_of(&dir, "t1"), None, "its app crashed");
        std::fs::write(dir.join("app.pid"), std::process::id().to_string()).unwrap();
        assert_eq!(state_of(&dir, "t1").as_deref(), Some("working"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn args_split_like_a_shell_but_never_drop_a_comment() {
        assert_eq!(split_args("--a 'b c' \"d e\" f\\ g x#y").unwrap(), ["--a", "b c", "d e", "f g", "x#y"]);
        assert_eq!(split_args("--tag '#x' \"#y\" \\#z").unwrap(), ["--tag", "#x", "#y", "#z"]);
        assert!(split_args("--tag #x --y").unwrap_err().contains("comment"));
        assert!(split_args("#x").is_err());
        assert!(split_args("'open").unwrap_err().contains("unbalanced"));
    }

    #[test]
    fn status_files_are_rewritten_only_on_change() {
        let root = scratch("record");
        let dir = root.join("run/status");
        let j = json!({"model": {"display_name": "Opus 5.5"}, "user": {"email": "a@b.co"}, "cwd": "/home/a@b.co/x"});
        record(&dir, "remote/t1", "claude", &j, Some("idle"));
        let status = dir.join("remote_t1.json");
        let first = std::fs::read_to_string(&status).unwrap();
        assert!(!first.contains("a@b.co"), "{first}");
        assert!(!dir.join("remote_t1.raw.json").exists(), "the raw CLI JSON is not kept");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&status).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        record(&dir, "remote/t1", "claude", &j, Some("idle"));
        assert_eq!(std::fs::read_to_string(&status).unwrap(), first, "same content: not rewritten (its time stays)");
        record(&dir, "remote/t1", "claude", &j, Some("working"));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&status).unwrap()).unwrap();
        assert_eq!(v["state"], "working");
        assert!(v["at"].as_u64().is_some());
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
        assert!(left.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_child_works_by_a_few_rules_and_reports_to_its_parent() {
        let r = child_rules(&Value::Null, Some("t5"));
        assert!(r.starts_with("先运行 hc --skill") && r.contains("只读子 Agent") && r.contains("hc send t5"), "{r}");
        assert!(!r.contains("hc run --bg"));
        let w = child_rules(&json!({"collab": {"default_permission": "write"}}), None);
        assert!(w.contains("可以改文件") && !w.contains("hc send"), "{w}");
    }

    #[test]
    fn droid_and_devin_take_the_default_model() {
        let home = scratch("models");
        let user = home.join("user");
        let at = Place { me: None, parent: None, user_home: &user };
        let cfg = json!({"agents": {"droid": {"model": "claude-opus-5-5", "effort": "high"}, "devin": {"model": "opus", "effort": "high"}}});
        launch_in("droid", None, false, &[], &cfg, &home, None, None, &at).unwrap();
        let s: Value = serde_json::from_str(&std::fs::read_to_string(home.join("run/droid-statusline.json")).unwrap()).unwrap();
        assert_eq!(s["sessionDefaultSettings"], json!({"model": "claude-opus-5-5", "reasoningEffort": "high"}));
        assert!(s["statusLine"]["command"].as_str().unwrap().contains("statusline droid"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(home.join("run/droid-statusline.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        launch_in("droid", None, false, &[], &Value::Null, &home, None, None, &at).unwrap();
        let s: Value = serde_json::from_str(&std::fs::read_to_string(home.join("run/droid-statusline.json")).unwrap()).unwrap();
        assert!(s.get("sessionDefaultSettings").is_none());
        let v = launch_in("devin", Some("x"), false, &[], &cfg, &home, None, None, &at).unwrap();
        assert!(has(&v.args, ["--model", "opus"]) && !v.args.iter().any(|a| a.contains("effort")));
        let vr = launch_in("devin", None, false, &[], &cfg, &home, None, Some(Some("s1")), &at).unwrap();
        assert!(!vr.args.iter().any(|a| a == "--model"), "a resume keeps the conversation's model");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn antigravity_never_runs_around_pingate() {
        let home = scratch("pingate");
        let user = home.join("user");
        std::fs::create_dir_all(user.join(".local/bin")).unwrap();
        std::fs::write(user.join(".local/bin/agy"), "").unwrap();
        let other = home.join("brew/agy");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        std::fs::write(&other, "").unwrap();
        let disguised = home.join("claude");
        std::os::unix::fs::symlink(&other, &disguised).unwrap();
        let to_pingate = home.join("my-agy");
        std::os::unix::fs::symlink(user.join(".local/bin/agy"), &to_pingate).unwrap();
        let at = Place { me: None, parent: None, user_home: &user };
        for (agent, path) in [("claude", other.to_str().unwrap()), ("codex", "/opt/homebrew/bin/agy"), ("claude", disguised.to_str().unwrap()), ("devin", "/Applications/Antigravity.app/Contents/MacOS/Antigravity")] {
            let cfg = json!({"agents": {agent: {"path": path}}});
            let e = launch_in(agent, None, true, &[], &cfg, &home, None, None, &at).err().unwrap_or_default();
            assert!(e.contains("PinGate"), "{agent} {path}: {e}");
        }
        // PinGate's own script, also through a link, and ordinary programs run.
        let cfg = json!({"agents": {"claude": {"path": to_pingate.to_str().unwrap()}, "droid": {"path": "/opt/droid"}}});
        assert!(launch_in("claude", None, true, &[], &cfg, &home, None, None, &at).is_ok());
        assert!(launch_in("droid", None, true, &[], &cfg, &home, None, None, &at).is_ok());
        assert_eq!(launch_in("agy", None, true, &[], &Value::Null, &home, None, None, &at).unwrap().program, user.join(".local/bin/agy").to_string_lossy());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn droid_context_reads() {
        let j = serde_json::json!({ "model": { "display_name": "Opus 5.5", "reasoning_effort": "medium" }, "context": { "percentage": 2, "token_limit": 400000 } });
        assert_eq!(context_used(&j), Some(2));
        assert_eq!(plain(&line(&j, Some("done"))), "✓ 已完成 │ Opus 5.5 · medium │ Context 2%");
    }

    #[test]
    fn raw_status_drops_emails() {
        let j = serde_json::json!({ "user": { "email": "a@b.co", "id": "x" }, "account": "a@b.co", "model": "m" });
        let out = without_email(&j).to_string();
        assert!(!out.contains("a@b.co") && out.contains("\"model\":\"m\""));
    }

    #[test]
    fn emails_inside_text_are_scrubbed() {
        assert_eq!(scrub_emails("Signed in as a.b+c@mail.example.co (Pro)"), "Signed in as … (Pro)");
        assert_eq!(scrub_emails("Name <x@y.io>, path /a@b/c"), "Name <…>, path /a@b/c");
        assert_eq!(scrub_emails("mail me@163.com or wu.x@corp.example.com."), "mail … or ….");
        // What only looks like an address stays.
        assert_eq!(scrub_emails("me@corp.com: 明天见"), "…: 明天见");
        assert_eq!(scrub_emails("me@corp.com:明天见"), "…:明天见");
        assert_eq!(scrub_emails("git@host.example.org:~/repo"), "git@host.example.org:~/repo");
        for keep in ["git@github.com:org/repo.git", "ssh://git@github.com/org/repo", "react@18.2.0", "npm i @scope/pkg@1.2.3", "pkg@1.2.3-rc.1", "icon@2x.png", "a@1.5x.jpg", "x@y.1"] {
            assert_eq!(scrub_emails(keep), keep);
        }
    }

    fn plain(s: &str) -> String {
        let mut out = String::new();
        let mut esc = false;
        for c in s.chars() {
            match (esc, c) {
                (false, '\x1b') => esc = true,
                (true, 'm') => esc = false,
                (true, _) => {}
                (false, c) => out.push(c),
            }
        }
        out
    }

    #[test]
    fn antigravity_shows_effort_once_and_remaining_quota() {
        let j = json!({"model": {"id": "Gemini 4 Neon (High)", "display_name": "Gemini 4 Neon (High)", "effort": "high"},
            "context_window": {"used_percentage": 34},
            "quota": {"gemini-5h": {"remaining_fraction": 0.19}, "gemini-weekly": {"remaining_fraction": 0.8},
                      "3p-5h": {"remaining_fraction": 1}}});
        assert_eq!(plain(&line(&j, Some("working"))), "● 运行中 │ Gemini 4 Neon · high │ Context 34% │ 5h 19% · 7d 80%");
    }

    #[test]
    fn claude_turns_used_limits_into_what_is_left() {
        let j = json!({"model": {"id": "claude-opus-5-5", "display_name": "Opus 5.5"}, "effort": {"level": "high"},
            "context_window": {"used_percentage": 43.2},
            "rate_limits": {"five_hour": {"used_percentage": 28}, "seven_day": {"used_percentage": 59}}});
        assert_eq!(plain(&line(&j, Some("blocked"))), "◆ 待确认 │ Opus 5.5 · high │ Context 43% │ 5h 72% · 7d 41%");
    }

    #[test]
    fn the_status_line_never_shows_an_email() {
        let j = json!({"model": {"display_name": "Signed in as e2e.user@example.com"}, "context_window": {"used_percentage": 5}});
        assert_eq!(plain(&line(&j, None)), "Signed in as … │ Context 5%");
    }

    #[test]
    fn missing_data_is_left_out() {
        let j = json!({"model": "claude-opus-5-5", "reasoning_effort": "medium"});
        assert_eq!(plain(&line(&j, None)), "claude-opus-5-5 · medium");
        assert_eq!(line(&Value::Null, None), "");
    }

    #[test]
    fn droid_alone_gets_the_quiet_poll_scripts_first_on_path() {
        let home = scratch("droid-bin");
        let user = home.join("user");
        let at = Place { me: None, parent: None, user_home: &user };
        let dir = home.join("run/droid-bin");
        let first = |l: &Launch| {
            let v: Vec<_> = l.env.iter().filter(|(k, _)| k == "PATH").collect();
            assert!(v.len() <= 1);
            v.first().map(|(_, p)| p.to_string_lossy().split(':').next().unwrap().to_owned())
        };
        // New, resumed and child droid sessions alike.
        for (child, resume) in [(false, None), (false, Some(Some("d1"))), (false, Some(None)), (true, None)] {
            let d = launch_in("droid", Some("修"), child, &[], &Value::Null, &home, None, resume, &at).unwrap();
            assert_eq!(first(&d).as_deref(), Some(dir.to_str().unwrap()), "{child} {resume:?}");
            let path = &d.env[0].1;
            if let Some(old) = std::env::var_os("PATH").filter(|p| !p.is_empty()) {
                assert_eq!(path.to_string_lossy(), format!("{}:{}", dir.display(), old.to_string_lossy()));
            }
        }
        // The setting off: no scripts on PATH.
        let off = json!({"agents": {"droid": {"quiet_polls": false}}});
        assert!(launch_in("droid", None, false, &[], &off, &home, None, None, &at).unwrap().env.is_empty());
        let on = json!({"agents": {"droid": {"quiet_polls": true}}});
        assert_eq!(first(&launch_in("droid", None, false, &[], &on, &home, None, None, &at).unwrap()).as_deref(), Some(dir.to_str().unwrap()));
        // No other agent gets them.
        std::fs::create_dir_all(user.join(".local/bin")).unwrap();
        std::fs::write(user.join(".local/bin/agy"), "#!/bin/sh\n").unwrap();
        for agent in ["claude", "codex", "agy", "devin"] {
            assert!(launch_in(agent, Some("x"), false, &[], &Value::Null, &home, None, None, &at).unwrap().env.is_empty(), "{agent}");
        }
        // The scripts: the user's alone, rewritten only when they differ.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
            assert_eq!(mode(dir.as_path()), 0o700);
            for (name, head) in [("gh", DROID_GH), ("pmset", DROID_PMSET)] {
                let f = dir.join(name);
                assert_eq!(std::fs::read_to_string(&f).unwrap(), format!("{head}{PASS_ON}"));
                assert_eq!(mode(f.as_path()), 0o700);
                let ino = |p: &Path| { use std::os::unix::fs::MetadataExt; std::fs::metadata(p).unwrap().ino() };
                let before = ino(f.as_path());
                droid_bin(&home).unwrap();
                assert_eq!(ino(f.as_path()), before, "{name}: the same content is not rewritten");
                std::fs::write(&f, "#!/bin/sh\nold\n").unwrap();
                std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
                droid_bin(&home).unwrap();
                assert_eq!(std::fs::read_to_string(&f).unwrap(), format!("{head}{PASS_ON}"));
                assert_eq!(mode(f.as_path()), 0o700);
            }
        }
        assert!(DROID_GH.contains("Steer") && DROID_GH.contains("footer") && DROID_PMSET.contains("dark wake"));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Runs a script with this PATH; retries while another test's fork still
    /// holds a just-written file open (ETXTBSY on Linux).
    #[cfg(unix)]
    fn run_script(file: &Path, args: &[&str], path: &str) -> std::process::Output {
        for _ in 0..50 {
            match std::process::Command::new(file).args(args).env("PATH", path).output() {
                Err(e) if e.raw_os_error() == Some(26) => std::thread::sleep(std::time::Duration::from_millis(20)),
                r => return r.unwrap(),
            }
        }
        panic!("{} stays busy", file.display());
    }

    #[cfg(unix)]
    #[test]
    fn droid_scripts_answer_only_droids_exact_calls() {
        use std::os::unix::fs::PermissionsExt;
        let home = scratch("droid-sh");
        let bin = droid_bin(&home).unwrap();
        let (fake, empty) = (home.join("fake"), home.join("empty"));
        std::fs::create_dir_all(&fake).unwrap();
        std::fs::create_dir_all(&empty).unwrap();
        // A fake gh and pmset: each argument in <>, then the PATH it got.
        for name in ["gh", "pmset"] {
            let f = fake.join(name);
            std::fs::write(&f, "#!/bin/sh\nfor a; do printf '<%s>' \"$a\"; done\necho\necho \"PATH=$PATH\"\n").unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let (b, f) = (bin.display().to_string(), fake.display().to_string());
        // The scripts' folder twice, as it may be after a nested session.
        let path = format!("{b}:{f}:{b}:/usr/bin:/bin");
        let out = |o: &std::process::Output| (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned());

        let (code, so, se) = out(&run_script(&bin.join("gh"), &["pr", "view", "--json", "url,number,baseRefName"], &path));
        assert_eq!((code, so.as_str()), (Some(1), ""), "{se}");
        assert!(se.contains("no pull requests found"), "{se}");
        let (code, so, se) = out(&run_script(&bin.join("pmset"), &["-g", "systemstate"], &path));
        assert_eq!(code, Some(0), "{se}");
        assert!(so.contains("Current Power State: 4") && !so.contains('<'), "{so}");

        let child_path = format!("PATH={f}:/usr/bin:/bin\n");
        for (name, args) in [
            ("gh", vec!["pr", "view", "--json", "url,number"]),
            ("gh", vec!["pr view", "--json", "url,number,baseRefName"]),
            ("gh", vec!["pr", "view", "--json", "url,number,baseRefName", "-R", "x/y"]),
            ("gh", vec!["api", "a b", "", "*"]),
            ("pmset", vec!["-g", "batt"]),
            ("pmset", vec!["-g", "systemstate", "x"]),
        ] {
            let (code, so, se) = out(&run_script(&bin.join(name), &args, &path));
            let argv: String = args.iter().map(|a| format!("<{a}>")).collect();
            assert_eq!(code, Some(0), "{name} {args:?}: {se}");
            assert_eq!(so, format!("{argv}\n{child_path}"), "{name} {args:?}");
        }
        // No real gh: what a shell says.
        let (code, _, se) = out(&run_script(&bin.join("gh"), &["status"], &format!("{b}:{}", empty.display())));
        assert_eq!(code, Some(127));
        assert!(se.contains("gh: command not found"), "{se}");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn launches_inject_only_into_this_session() {
        let home = scratch("launch");
        let cfg = json!({"agents": {"claude": {"model": "claude-opus-5-5", "effort": "high"}}, "collab": {"allowed": ["codex"], "max": 2}});
        let l = launch("claude", Some("修复登录"), false, &[], &cfg, &home, Some("00000000-0000-4000-8000-000000000000"), None).unwrap();
        assert_eq!(l.program, "claude");
        assert!(l.args.iter().any(|a| a.contains("statusLine") && a.contains("statusline claude")));
        let rules = &l.args[l.args.iter().position(|a| a == "--append-system-prompt").unwrap() + 1];
        assert!(rules.contains("只能是 codex，同时最多 2 个"), "{rules}");
        assert_eq!(l.args.last().unwrap(), "修复登录");
        assert!(l.args.windows(2).any(|w| w == ["--effort", "high"]));

        let child = launch("codex", Some("补测试"), true, &[], &Value::Null, &home, None, None).unwrap();
        assert!(child.args.iter().any(|a| a.contains("model-with-reasoning")));
        assert_eq!(child.args.last().unwrap(), "补测试");
        let dev = child.args.iter().find(|a| a.starts_with("developer_instructions=")).unwrap();
        assert!(dev.contains("只读子 Agent") && !dev.contains("hc run --bg"), "a child gets no orchestration rules: {dev}");

        let devin = launch("devin", Some("看日志"), false, &[], &Value::Null, &home, None, None).unwrap();
        let first = devin.args.last().unwrap();
        assert!(first.starts_with("先运行 hc --skill") && first.ends_with("看日志"));
        assert!(launch("gemini", None, false, &[], &Value::Null, &home, None, None).is_err());
        let _ = std::fs::remove_dir_all(&home);
    }
}
