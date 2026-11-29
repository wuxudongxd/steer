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
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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
    let _ = std::fs::create_dir_all(dir);
    let name = file_name(terminal);
    let path = dir.join(format!("{name}.json"));
    let old = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|mut v| {
        if let Some(m) = v.as_object_mut() {
            m.remove("at");
        }
        v
    });
    if old.as_ref() != Some(&info) {
        let mut info = info;
        info["at"] = crate::archive::now_ms().into();
        write_atomic(&path, info.to_string().as_bytes());
    }
    // What the CLI gave, for working out its fields; never its account email.
    let raw = without_email(j).to_string();
    let raw_path = dir.join(format!("{name}.raw.json"));
    if std::fs::read_to_string(&raw_path).ok().as_deref() != Some(raw.as_str()) {
        write_atomic(&raw_path, raw.as_bytes());
    }
}

fn file_name(terminal: &str) -> String {
    terminal.replace('/', "_")
}

/// Writes through a temporary file of its own and a rename, so a reader (or
/// another status line call at the same moment) never sees half a file.
fn write_atomic(path: &Path, bytes: &[u8]) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return };
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = dir.join(format!(".{}.{}.{nanos}.tmp", name.to_string_lossy(), std::process::id()));
    if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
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
pub fn scrub_emails(s: &str) -> String {
    static EMAIL: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = EMAIL.get_or_init(|| regex::Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+").unwrap());
    re.replace_all(s, "…").into_owned()
}

/// How long one answer from herdr-core stands for the status line, which the
/// CLI asks for every second or so.
const STATE_TTL: Duration = Duration::from_secs(2);

/// The agent status herdr-core reports for a terminal (working, blocked, done,
/// idle): `hc get <terminal> --json`, at most once per STATE_TTL (cached in
/// run/status/<terminal>.state), and never waiting on the core over a second.
fn state_of(dir: &Path, terminal: &str) -> Option<String> {
    let cache = dir.join(format!("{}.state", file_name(terminal)));
    let fresh = std::fs::metadata(&cache).and_then(|m| m.modified()).ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < STATE_TTL);
    if fresh && let Ok(s) = std::fs::read_to_string(&cache) {
        return Some(s).filter(|s| !s.is_empty());
    }
    let mut cmd = std::process::Command::new(crate::core_bin::path());
    cmd.args(["get", terminal, "--json"]);
    let state = output_within(cmd, Duration::from_secs(1))
        .and_then(|out| serde_json::from_slice::<Value>(&out).ok())
        .and_then(|v| status_in(&v, terminal));
    let _ = std::fs::create_dir_all(dir);
    write_atomic(&cache, state.as_deref().unwrap_or("").as_bytes());
    state
}

/// The status word in `hc get --json` (the terminal itself) or `hc ls --json`
/// (every terminal): `"status": "working"` or `"status": {"state": "working"}`.
fn status_in(v: &Value, terminal: &str) -> Option<String> {
    let t = match v.get("terminals").and_then(Value::as_array) {
        Some(all) => all.iter().find(|t| t.get("address").and_then(Value::as_str) == Some(terminal))?,
        None => v,
    };
    let status = t.get("status")?;
    status.as_str().or_else(|| status.get("state").and_then(Value::as_str)).map(str::to_owned)
}

/// A command's stdout, or None when it can't start or runs past `limit`
/// (then it is killed).
fn output_within(mut cmd: std::process::Command, limit: Duration) -> Option<Vec<u8>> {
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
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    reader.join().ok()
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
    parts.join(SEP)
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

/// How Steer starts one agent: the program and the flags that give this
/// session (only this one) Steer's status line and rules.
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
}

/// `steer run <agent> [--task TEXT] [--child] [-- extra args]`.
/// `resume`: go on with an earlier conversation, by its id, or the folder's
/// latest (`Some(None)`); nothing is sent to it. The session's terminal and
/// the user's home come from the environment.
#[allow(clippy::too_many_arguments)]
pub fn launch(agent: &str, task: Option<&str>, child: bool, extra: &[String], cfg: &Value, home: &Path, session: Option<&str>, resume: Option<Option<&str>>) -> Result<Launch, String> {
    let me = me();
    let user_home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    launch_in(agent, task, child, extra, cfg, home, session, resume, me.as_deref(), &user_home)
}

/// `launch` with the terminal (`me`) and the user's home (`user_home`, where
/// PinGate's `~/.local/bin/agy` is) given.
#[allow(clippy::too_many_arguments)]
fn launch_in(agent: &str, task: Option<&str>, child: bool, extra: &[String], cfg: &Value, home: &Path, session: Option<&str>, resume: Option<Option<&str>>, me: Option<&str>, user_home: &Path) -> Result<Launch, String> {
    let a = cfg.get("agents").and_then(|v| v.get(agent)).cloned().unwrap_or(Value::Null);
    let model = a.get("model").and_then(Value::as_str).filter(|s| !s.is_empty());
    let effort = a.get("effort").and_then(Value::as_str).filter(|s| !s.is_empty());
    let status = format!("{} statusline {agent}", shell_quote(&shim()));
    // A main session always gets the rules. A resumed conversation has its
    // messages already: only a per-run system prompt (Claude Code, droid) is
    // given again; nothing is sent.
    let new = resume.is_none();
    let rules = (!child).then(|| rules(cfg, me));
    let task = if new { task } else { None };
    // Rules travel in the system prompt where a CLI takes one; else as the first
    // message, ahead of the task or on their own.
    let first_message = match (&rules, task) {
        _ if !new => None,
        (Some(r), Some(t)) => Some(format!("{r}\n\n---\n\n{t}")),
        (Some(r), None) => Some(r.clone()),
        (None, t) => t.map(str::to_owned),
    };
    let user_args = match a.get("args").and_then(Value::as_str) {
        Some(s) => shlex::split(s).ok_or_else(|| format!("agents.{agent}.args: unbalanced quotes in {s:?}"))?,
        None => Vec::new(),
    };
    let mut args: Vec<String> = Vec::new();
    let program = match agent {
        "claude" => {
            args.push("--settings".into());
            args.push(serde_json::json!({ "statusLine": { "type": "command", "command": status, "padding": 0 } }).to_string());
            if let Some(r) = &rules {
                args.extend(["--append-system-prompt".into(), r.clone()]);
            }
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
            let file = home.join("run/droid-statusline.json");
            let _ = std::fs::create_dir_all(home.join("run"));
            let text = serde_json::json!({ "statusLine": { "command": status, "padding": 0 } }).to_string();
            std::fs::write(&file, text).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
            args.extend(["--settings".into(), file.to_string_lossy().into_owned()]);
            if let Some(r) = &rules {
                args.extend(["--append-system-prompt".into(), r.clone()]);
            }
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
            let pinned = user_home.join(".local/bin/agy");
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
                // A message that starts with "-" goes in the flag itself, so it isn't read as one.
                None => match first_message {
                    Some(m) if m.starts_with('-') => args.push(format!("--prompt-interactive={m}")),
                    Some(m) => args.extend(["--prompt-interactive".into(), m]),
                    None => {}
                },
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
            // Codex's developer instructions, for this session only.
            if new && let Some(r) = &rules {
                args.extend(["-c".into(), format!("developer_instructions={}", toml_string(r))]);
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
            args.extend(user_args);
            args.extend(extra.iter().cloned());
            positional(&mut args, first_message.as_deref());
            program_of(&a, "devin")
        }
        other => return Err(format!("unknown agent {other:?}: claude, codex, agy, droid or devin")),
    };
    Ok(Launch { program, args })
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
    // Claude Code takes the session id it will use: the archive knows it from the start.
    let session = (agent == "claude" && !resume).then(new_uuid);
    // The shell that runs this (herdr's or the one typed into): it outlives the agent.
    #[cfg(unix)]
    let shell = Some(unsafe { libc::getppid() } as u32);
    #[cfg(not(unix))]
    let shell = None;
    let terminal = std::env::var("HC_TERMINAL_ID").ok();
    let mut resume_id = None;
    if let Some(t) = &terminal {
        // Revive, a herdr mod, also brings agents back from the shell's rc file.
        // In a terminal Steer runs, Steer does it: Revive's own per-terminal
        // switch keeps it from doing it twice. Resuming by hand in Revive stays.
        let _ = std::process::Command::new(crate::core_bin::path()).args(["label", t, "revive.auto=off"]).output();
        if resume {
            resume_id = crate::archive::resumed_segment(t, shell).as_ref().and_then(crate::archive::native_id);
        } else {
            let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            crate::archive::start_segment(t, agent, &cwd, session.as_deref(), shell);
        }
    }
    let resume = resume.then_some(resume_id.as_deref());
    let launch = match launch(agent, task.as_deref(), child, &extra, &cfg, &crate::mods::app_dir(), session.as_deref(), resume) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("steer run: {e}");
            return 1;
        }
    };
    let mut cmd = std::process::Command::new(&launch.program);
    cmd.args(&launch.args);
    // A session Steer starts is its own: nothing from the shell that started Steer.
    for (k, _) in std::env::vars_os() {
        let k = k.to_string_lossy();
        if k == "CLAUDECODE" || k.starts_with("CLAUDE_CODE_") {
            cmd.env_remove(k.as_ref());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let e = cmd.exec();
        eprintln!("steer run: cannot start {}: {e}", launch.program);
        1
    }
    #[cfg(not(unix))]
    match cmd.status() {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => { eprintln!("steer run: cannot start {}: {e}", launch.program); 1 }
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
        let missing = launch_in("agy", Some("看看"), false, &[], &null, &home, None, None, None, &user).err().unwrap();
        assert!(missing.contains(".local/bin/agy"), "{missing}");
        std::fs::create_dir_all(user.join(".local/bin")).unwrap();
        std::fs::write(user.join(".local/bin/agy"), "#!/bin/sh\n").unwrap();
        let a = launch_in("agy", Some("看看"), false, &[], &null, &home, None, None, None, &user).unwrap();
        assert_eq!(a.program, user.join(".local/bin/agy").to_string_lossy());
        let i = a.args.iter().position(|x| x == "--prompt-interactive").unwrap();
        assert!(a.args[i + 1].starts_with("先运行 hc --skill") && a.args[i + 1].ends_with("看看"));
        assert!(a.args.iter().any(|x| x.contains("statusline agy")));
        let r = launch_in("agy", Some("看看"), false, &[], &null, &home, None, Some(Some("c1")), None, &user).unwrap();
        assert!(has(&r.args, ["--conversation", "c1"]) && !r.args.iter().any(|x| x.starts_with("--prompt-interactive")));

        // droid: its status line settings in a file of Steer's home.
        let d = launch_in("droid", Some("修"), false, &[], &null, &home, None, None, Some("t2"), &user).unwrap();
        let file = home.join("run/droid-statusline.json");
        assert!(std::fs::read_to_string(&file).unwrap().contains("statusline droid"));
        let f = file.to_string_lossy().into_owned();
        assert!(has(&d.args, ["--settings", f.as_str()]));
        let i = d.args.iter().position(|x| x == "--append-system-prompt").unwrap();
        assert!(d.args[i + 1].contains("hc send t2"));
        assert_eq!(&d.args[d.args.len() - 2..], ["--", "修"]);
        let last = launch_in("droid", None, false, &[], &null, &home, None, Some(None), None, &user).unwrap();
        assert!(has(&last.args, ["--resume", "--last"]));

        // The user's own path and arguments, split like a shell does.
        let cfg = json!({"agents": {"droid": {"path": "/opt/droid", "args": "--model 'a b' --x=\"c d\" plain"}}});
        let o = launch_in("droid", None, true, &[], &cfg, &home, None, None, None, &user).unwrap();
        assert_eq!(o.program, "/opt/droid");
        assert!(has(&o.args, ["--model", "a b"]) && has(&o.args, ["--x=c d", "plain"]), "{:?}", o.args);
        let bad = json!({"agents": {"droid": {"args": "'oops"}}});
        assert!(launch_in("droid", None, true, &[], &bad, &home, None, None, None, &user).is_err());

        // Claude Code: its own session id on a new session, none on resume.
        let id = "00000000-0000-4000-8000-000000000000";
        let n = launch_in("claude", Some("t"), false, &[], &null, &home, Some(id), None, None, &user).unwrap();
        assert!(has(&n.args, ["--session-id", id]));
        let c = launch_in("claude", Some("t"), false, &[], &null, &home, Some(id), Some(None), None, &user).unwrap();
        assert!(c.args.iter().any(|x| x == "--continue") && !c.args.iter().any(|x| x == "--session-id" || x == "t"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn task_starting_with_dash_is_positional() {
        let home = scratch("dash");
        let user = home.join("user");
        std::fs::create_dir_all(user.join(".local/bin")).unwrap();
        std::fs::write(user.join(".local/bin/agy"), "").unwrap();
        for agent in ["claude", "droid", "codex", "devin"] {
            let l = launch_in(agent, Some("-v 修"), true, &[], &Value::Null, &home, None, None, None, &user).unwrap();
            assert_eq!(&l.args[l.args.len() - 2..], ["--", "-v 修"], "{agent}");
        }
        let a = launch_in("agy", Some("-v 修"), true, &[], &Value::Null, &home, None, None, None, &user).unwrap();
        assert!(a.args.iter().any(|x| x == "--prompt-interactive=-v 修"), "{:?}", a.args);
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

        let x = launch_in("codex", None, false, &[], &null, &home, None, None, Some("t9"), &user).unwrap();
        let dev = x.args.iter().find(|a| a.starts_with("developer_instructions=")).expect("codex gets developer instructions");
        assert_eq!(dev, &format!("developer_instructions={}", serde_json::to_string(&r).unwrap()));
        assert!(!dev.contains('\n') && dev.contains("hc send t9"));
        assert!(!x.args.iter().any(|a| a == "--"));
        let xr = launch_in("codex", None, false, &[], &null, &home, None, Some(None), Some("t9"), &user).unwrap();
        assert!(!xr.args.iter().any(|a| a.starts_with("developer_instructions=")));

        let a = launch_in("agy", None, false, &[], &null, &home, None, None, Some("t9"), &user).unwrap();
        assert!(has(&a.args, ["--prompt-interactive", r.as_str()]));

        let v = launch_in("devin", None, false, &[], &null, &home, None, None, Some("t9"), &user).unwrap();
        assert_eq!(&v.args[v.args.len() - 2..], ["--", r.as_str()]);
        let vr = launch_in("devin", None, false, &[], &null, &home, None, Some(None), Some("t9"), &user).unwrap();
        assert!(!vr.args.iter().any(|a| a == "--" || a == &r));

        // A child gets no rules, and with no task, nothing.
        let c = launch_in("devin", None, true, &[], &null, &home, None, None, Some("t9"), &user).unwrap();
        assert!(c.args.is_empty(), "{:?}", c.args);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn codex_effort_is_a_toml_string() {
        let cfg = json!({"agents": {"codex": {"effort": "hi\"gh\\"}}});
        let x = launch_in("codex", None, true, &[], &cfg, Path::new("/tmp"), None, None, None, Path::new("/nonexistent")).unwrap();
        assert!(has(&x.args, ["-c", r#"model_reasoning_effort="hi\"gh\\""#]), "{:?}", x.args);
    }

    #[test]
    fn hc_status_reads_from_get_or_ls() {
        assert_eq!(status_in(&json!({"address": "t1", "status": {"state": "working", "app": "claude"}}), "t1").as_deref(), Some("working"));
        assert_eq!(status_in(&json!({"status": "blocked"}), "t1").as_deref(), Some("blocked"));
        let ls = json!({"terminals": [{"address": "t0", "status": "idle"}, {"address": "t1", "status": {"state": "done"}}]});
        assert_eq!(status_in(&ls, "t1").as_deref(), Some("done"));
        assert_eq!(status_in(&json!({"status": null}), "t1"), None);
    }

    #[test]
    fn a_fresh_cached_state_is_used() {
        let dir = scratch("state-cache");
        std::fs::write(dir.join("t1.state"), "working").unwrap();
        assert_eq!(state_of(&dir, "t1").as_deref(), Some("working"));
        std::fs::write(dir.join("t1.state"), "").unwrap();
        assert_eq!(state_of(&dir, "t1"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_slow_command_is_cut_off() {
        let mut slow = std::process::Command::new("sleep");
        slow.arg("5");
        let t = std::time::Instant::now();
        assert_eq!(output_within(slow, Duration::from_millis(100)), None);
        assert!(t.elapsed() < Duration::from_secs(3));
        let mut quick = std::process::Command::new("echo");
        quick.arg("hi");
        assert_eq!(output_within(quick, Duration::from_secs(5)).as_deref(), Some(&b"hi\n"[..]));
    }

    #[test]
    fn status_files_are_rewritten_only_on_change() {
        let dir = scratch("record");
        let j = json!({"model": {"display_name": "Opus 5.5"}, "user": {"email": "a@b.co"}, "cwd": "/home/a@b.co/x"});
        record(&dir, "remote/t1", "claude", &j, Some("idle"));
        let status = dir.join("remote_t1.json");
        let first = std::fs::read_to_string(&status).unwrap();
        let raw = std::fs::read_to_string(dir.join("remote_t1.raw.json")).unwrap();
        assert!(!first.contains("a@b.co") && !raw.contains("a@b.co"), "{first} {raw}");
        std::thread::sleep(Duration::from_millis(5));
        record(&dir, "remote/t1", "claude", &j, Some("idle"));
        assert_eq!(std::fs::read_to_string(&status).unwrap(), first, "same content: not rewritten (its time stays)");
        record(&dir, "remote/t1", "claude", &j, Some("working"));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&status).unwrap()).unwrap();
        assert_eq!(v["state"], "working");
        assert!(v["at"].as_u64().is_some());
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
        assert!(left.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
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
    fn missing_data_is_left_out() {
        let j = json!({"model": "claude-opus-5-5", "reasoning_effort": "medium"});
        assert_eq!(plain(&line(&j, None)), "claude-opus-5-5 · medium");
        assert_eq!(line(&Value::Null, None), "");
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
        assert!(!child.args.iter().any(|a| a.starts_with("developer_instructions")), "a child gets no orchestration rules");

        let devin = launch("devin", Some("看日志"), false, &[], &Value::Null, &home, None, None).unwrap();
        let first = devin.args.last().unwrap();
        assert!(first.starts_with("先运行 hc --skill") && first.ends_with("看日志"));
        assert!(launch("gemini", None, false, &[], &Value::Null, &home, None, None).is_err());
        let _ = std::fs::remove_dir_all(&home);
    }
}
