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

pub fn statusline(agent: &str) -> String {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let json: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    let terminal = std::env::var("HC_TERMINAL_ID").ok();
    let state = terminal.as_deref().and_then(state_of);
    if let Some(t) = &terminal {
        record(t, agent, &json, state.as_deref());
        let id = text(&json, &["session_id"]).or_else(|| text(&json, &["conversation_id"]));
        if let Some(id) = id {
            crate::archive::note_native(t, agent, id, text(&json, &["transcript_path"]).filter(|p| p.ends_with(".jsonl")));
        }
    }
    line(agent, &json, state.as_deref())
}

/// What the session info panel shows, from the same JSON the CLI gave its
/// status line: `$STEER_HOME/run/status/<terminal>.json`. Only these fields,
/// never identity fields (Antigravity's email stays out).
fn record(terminal: &str, agent: &str, j: &Value, state: Option<&str>) {
    let size = number(j, &["context_window", "context_window_size"]).or_else(|| number(j, &["context", "token_limit"]));
    let used = context_used(j);
    let info = serde_json::json!({
        "agent": agent,
        "model": model(agent, j),
        "state": state,
        "context_used": used,
        "context_size": size,
        "quota": quota(agent, j),
        "cwd": text(j, &["workspace", "current_dir"]).or_else(|| text(j, &["cwd"])),
        "at": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
    });
    let dir = crate::mods::app_dir().join("run/status");
    let _ = std::fs::create_dir_all(&dir);
    let name = terminal.replace('/', "_");
    let tmp = dir.join(format!(".{name}.tmp"));
    if std::fs::write(&tmp, info.to_string()).is_ok() {
        let _ = std::fs::rename(&tmp, dir.join(format!("{name}.json")));
    }
    // What the CLI gave, for working out its fields; never its account email.
    let _ = std::fs::write(dir.join(format!("{name}.raw.json")), without_email(j).to_string());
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

/// The agent status herdr-core reports for a terminal (working, blocked, done, idle).
fn state_of(terminal: &str) -> Option<String> {
    let out = std::process::Command::new(crate::core_bin::path()).args(["ls", "--json"]).output().ok()?;
    let ls: Value = serde_json::from_slice(&out.stdout).ok()?;
    let t = ls.get("terminals")?.as_array()?.iter().find(|t| t.get("address").and_then(Value::as_str) == Some(terminal))?;
    let status = t.get("status")?;
    status.as_str().or_else(|| status.get("state").and_then(Value::as_str)).map(str::to_owned)
}

const SEP: &str = "\x1b[90m │ \x1b[0m";

pub fn line(agent: &str, j: &Value, state: Option<&str>) -> String {
    let mut parts = Vec::new();
    if let Some(s) = state.and_then(state_part) {
        parts.push(s);
    }
    if let Some(m) = model(agent, j) {
        parts.push(m);
    }
    if let Some(c) = context_used(j) {
        parts.push(format!("Context {c}%"));
    }
    let quota = quota(agent, j);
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
fn model(_agent: &str, j: &Value) -> Option<String> {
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
fn quota(agent: &str, j: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let left = |p: f64| format!("{}%", p.clamp(0.0, 100.0).round() as u32);
    if let Some(q) = j.get("quota").and_then(Value::as_object) {
        // The family in use: Gemini unless the model is a third-party one.
        let model = text(j, &["model", "id"]).unwrap_or("").to_lowercase();
        let family = if model.contains("gemini") || model.is_empty() { "gemini" } else { "3p" };
        for (key, label) in [("5h", "5h"), ("weekly", "7d")] {
            if let Some(f) = q.get(&format!("{family}-{key}")).and_then(|v| v.get("remaining_fraction")).and_then(Value::as_f64) {
                out.push(format!("{label} {}", left(f * 100.0)));
            }
        }
        return out;
    }
    let _ = agent;
    for (key, label) in [("five_hour", "5h"), ("seven_day", "7d")] {
        if let Some(used) = number(j, &["rate_limits", key, "used_percentage"]) {
            out.push(format!("{label} {}", left(100.0 - used)));
        }
    }
    out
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

/// The collaboration rules a main session starts with (DESIGN.md 7.3), from
/// steer.json's `collab`; the settings screen previews this same text.
pub fn rules(cfg: &Value) -> String {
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
    let first = allowed.first().cloned().unwrap_or_else(|| "codex".into());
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
        out.push(match std::env::var("HC_TERMINAL_ID").ok().filter(|t| !t.is_empty()) {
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
/// latest (`Some(None)`); nothing is sent to it.
pub fn launch(agent: &str, task: Option<&str>, child: bool, extra: &[String], cfg: &Value, home: &std::path::Path, session: Option<&str>, resume: Option<Option<&str>>) -> Result<Launch, String> {
    let a = cfg.get("agents").and_then(|v| v.get(agent)).cloned().unwrap_or(Value::Null);
    let model = a.get("model").and_then(Value::as_str).filter(|s| !s.is_empty());
    let effort = a.get("effort").and_then(Value::as_str).filter(|s| !s.is_empty());
    let shim = shim();
    let status = format!("{} statusline {agent}", shell_quote(&shim));
    let rules = (!child).then(|| rules(cfg));
    // A resumed conversation has its rules and task already.
    let task = if resume.is_some() { None } else { task };
    // Rules travel in the system prompt where a CLI takes one; else ahead of the task.
    let first_message = |rules: Option<&String>| match (rules, task) {
        (Some(r), Some(t)) => Some(format!("{r}\n\n---\n\n{t}")),
        (_, t) => t.map(str::to_owned),
    };
    let user_args: Vec<String> = a.get("args").and_then(Value::as_str).map(|s| s.split_whitespace().map(str::to_owned).collect()).unwrap_or_default();
    let mut args = Vec::new();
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
            if let Some(t) = task { args.push(t.into()); }
            program_of(&a, "claude")
        }
        "droid" => {
            let file = home.join("run/droid-statusline.json");
            let _ = std::fs::create_dir_all(file.parent().unwrap());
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
            if let Some(t) = task { args.push(t.into()); }
            program_of(&a, "droid")
        }
        "agy" | "antigravity" => {
            args.push("--settings".into());
            args.push(serde_json::json!({ "statusLine": { "type": "command", "command": status } }).to_string());
            if let Some(m) = model { args.extend(["--model".into(), m.into()]); }
            if let Some(e) = effort { args.extend(["--effort".into(), e.into()]); }
            args.extend(user_args);
            args.extend(extra.iter().cloned());
            match resume {
                Some(Some(id)) => args.extend(["--conversation".into(), id.into()]),
                Some(None) => args.push("--continue".into()),
                None => if let Some(m) = first_message(rules.as_ref()) { args.extend(["--prompt-interactive".into(), m]); },
            }
            // Always PinGate's script: the agy on PATH goes to Google directly.
            let pinned = home_dir().join(".local/bin/agy");
            if !pinned.is_file() {
                return Err(format!("{} is missing: Antigravity only runs through PinGate's script", pinned.display()));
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
            if let Some(m) = model { args.extend(["-m".into(), m.into()]); }
            if let Some(e) = effort { args.extend(["-c".into(), format!("model_reasoning_effort=\"{e}\"")]); }
            args.extend(user_args);
            args.extend(extra.iter().cloned());
            if resume.is_none() && let Some(m) = first_message(rules.as_ref()) { args.push(m); }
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
            if resume.is_none() && let Some(m) = first_message(rules.as_ref()) { args.extend(["--".into(), m]); }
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
        use std::io::Read;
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

fn program_of(a: &Value, name: &str) -> String {
    a.get("path").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| name.to_owned())
}

fn home_dir() -> std::path::PathBuf {
    std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default()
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
    fn droid_context_reads() {
        let j = serde_json::json!({ "model": { "display_name": "Opus 5.5", "reasoning_effort": "medium" }, "context": { "percentage": 2, "token_limit": 400000 } });
        assert_eq!(context_used(&j), Some(2));
        assert_eq!(plain(&line("droid", &j, Some("done"))), "✓ 已完成 │ Opus 5.5 · medium │ Context 2%");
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
    use serde_json::json;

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
        assert_eq!(plain(&line("agy", &j, Some("working"))), "● 运行中 │ Gemini 4 Neon · high │ Context 34% │ 5h 19% · 7d 80%");
    }

    #[test]
    fn claude_turns_used_limits_into_what_is_left() {
        let j = json!({"model": {"id": "claude-opus-5-5", "display_name": "Opus 5.5"}, "effort": {"level": "high"},
            "context_window": {"used_percentage": 43.2},
            "rate_limits": {"five_hour": {"used_percentage": 28}, "seven_day": {"used_percentage": 59}}});
        assert_eq!(plain(&line("claude", &j, Some("blocked"))), "◆ 待确认 │ Opus 5.5 · high │ Context 43% │ 5h 72% · 7d 41%");
    }

    #[test]
    fn missing_data_is_left_out() {
        let j = json!({"model": "claude-opus-5-5", "reasoning_effort": "medium"});
        assert_eq!(plain(&line("droid", &j, None)), "claude-opus-5-5 · medium");
        assert_eq!(line("droid", &Value::Null, None), "");
    }

    #[test]
    fn launches_inject_only_into_this_session() {
        let home = std::env::temp_dir().join(format!("steer-launch-{}", std::process::id()));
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
        assert_eq!(child.args.last().unwrap(), "补测试", "a child gets no orchestration rules");

        let devin = launch("devin", Some("看日志"), false, &[], &Value::Null, &home, None, None).unwrap();
        let first = devin.args.last().unwrap();
        assert!(first.starts_with("先运行 hc --skill") && first.ends_with("看日志"));
        assert!(launch("gemini", None, false, &[], &Value::Null, &home, None, None).is_err());
        let _ = std::fs::remove_dir_all(&home);
    }
}
