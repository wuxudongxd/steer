//! Lightweight status-line renderer and status/native-session recorder for Steer.
//!
//! Kept in a small crate with only `serde_json` (and `libc` on Unix) so CLIs
//! invoking the status line command every few seconds launch a tiny binary with
//! no GUI frameworks (AppKit, Metal, CloudKit, CoreData).

use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The app's home when `--home` is not given: `$STEER_HOME`, else
/// `$HERDR_APP_HOME`, else `$XDG_CONFIG_HOME/steer`, else `~/.config/steer`.
pub fn default_app_dir() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    env("STEER_HOME").or_else(|| env("HERDR_APP_HOME")).unwrap_or_else(|| {
        env("XDG_CONFIG_HOME")
            .unwrap_or_else(|| {
                env("HOME")
                    .or_else(|| env("USERPROFILE"))
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join(".config")
            })
            .join("steer")
    })
}

/// The herdr terminal this runs in, if any.
pub fn me() -> Option<String> {
    std::env::var("HC_TERMINAL_ID").ok().filter(|t| !t.is_empty())
}

pub fn file_name(terminal: &str) -> String {
    terminal.replace('/', "_")
}

/// Reads stdin JSON, updates `$app_dir/run/status/<terminal>.json` and the
/// segment's native session id when changed, and returns the formatted line.
pub fn run_statusline(app_dir: &Path, agent: &str) -> String {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let json: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    statusline_for(app_dir, agent, &json, me().as_deref())
}

pub fn statusline_for(app_dir: &Path, agent: &str, json: &Value, terminal: Option<&str>) -> String {
    let dir = app_dir.join("run/status");
    let raw_state = terminal.and_then(|t| state_of(&dir, t));
    let state = effective_state(agent, raw_state, json);
    if let Some(t) = terminal {
        record(&dir, t, agent, json, state.as_deref());
        let id = text(json, &["session_id"]).or_else(|| text(json, &["conversation_id"]));
        if let Some(id) = id {
            note_native_in(app_dir, t, agent, id, text(json, &["transcript_path"]).filter(|p| p.ends_with(".jsonl")), now_ms());
        }
    }
    line(json, state.as_deref())
}

/// droid calls its status line command right as a turn completes, before
/// herdr-core's screen-idle detector flips the terminal from `working` to
/// `done`, and does not invoke it again while idle. Checking the last line of
/// droid's own `transcript_path` catches `agent_turn_outcome` immediately with
/// zero extra processes or polling.
pub fn effective_state(agent: &str, state: Option<String>, j: &Value) -> Option<String> {
    if agent == "droid"
        && state.as_deref() == Some("working")
        && let Some(path) = text(j, &["transcript_path"])
        && let Some(outcome) = droid_transcript_outcome(Path::new(path))
    {
        return Some(outcome.to_owned());
    }
    state
}

fn droid_transcript_outcome(path: &Path) -> Option<&'static str> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(4096);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::with_capacity((len - start) as usize);
    f.read_to_end(&mut buf).ok()?;
    let tail = std::str::from_utf8(&buf).ok()?;
    let last = tail.lines().rev().find(|l| !l.trim().is_empty())?;
    let v: Value = serde_json::from_str(last).ok()?;
    if v.get("type").and_then(Value::as_str) != Some("agent_turn_outcome") {
        return None;
    }
    match v.get("reason").and_then(Value::as_str) {
        Some("completed") | None => Some("done"),
        _ => Some("idle"),
    }
}

/// What the session info panel shows, from the same JSON the CLI gave its
/// status line: `$STEER_HOME/run/status/<terminal>.json`. Only these fields,
/// never identity fields (Antigravity's email stays out). A file is only
/// rewritten when what it says changed (the CLI calls this every few seconds).
pub fn record(dir: &Path, terminal: &str, agent: &str, j: &Value, state: Option<&str>) {
    let size = number(j, &["context_window", "context_window_size"]).or_else(|| number(j, &["context", "token_limit"]));
    let info = json!({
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
        info["at"] = now_ms().into();
        let _ = write_atomic(&path, info.to_string().as_bytes());
    }
    // The raw JSON the CLI gave (conversation titles, paths) is not kept.
    let _ = std::fs::remove_file(dir.join(format!("{name}.raw.json")));
}

/// Writes through a temporary file of its own and a rename, so a reader (or
/// another status line call at the same moment) never sees half a file. Only
/// the user can read it (0600).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_atomic_mode(path, bytes, 0o600)
}

/// `write_atomic` with the file's mode (0700 for a script only the user runs).
pub fn write_atomic_mode(path: &Path, bytes: &[u8], mode: u32) -> std::io::Result<()> {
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
        f.set_permissions(std::fs::Permissions::from_mode(mode))?;
        return f.write_all(bytes);
    }
    #[cfg(not(unix))]
    open.open(path)?.write_all(bytes)
}

/// A folder only the user can enter (0700 on Unix), with its parents.
pub fn private_dir(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
}

/// `$STEER_HOME/run/status`, and `run` itself, private to the user.
pub fn status_dir(dir: &Path) {
    if let Some(run) = dir.parent().filter(|r| r.ends_with("run")) {
        private_dir(run);
    }
    private_dir(dir);
}

pub fn without_email(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| !k.to_lowercase().contains("email"))
                .map(|(k, v)| (k.clone(), without_email(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(without_email).collect()),
        Value::String(s) => Value::String(scrub_emails(s)),
        other => other.clone(),
    }
}

/// Pure-Rust scanner matching `[A-Za-z0-9._%+-]+@((?:[A-Za-z0-9-]+\.)+([A-Za-z0-9-]+))`
/// with zero regex dependency. Replaces email addresses with `"…"`, keeping
/// scp-style remotes (`git@github.com:org/repo`), versions (`react@18.2.0`),
/// and retina assets (`icon@2x.png`).
pub fn scrub_emails(s: &str) -> String {
    let bytes = s.as_bytes();
    if !bytes.contains(&b'@') {
        return s.to_owned();
    }
    let is_local = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-');
    let is_dom = |b: u8| b.is_ascii_alphanumeric() || b == b'-';

    let mut out = String::with_capacity(s.len());
    let mut pos = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if !is_local(bytes[i]) {
            i += 1;
            continue;
        }
        let local_start = i;
        while i < bytes.len() && is_local(bytes[i]) {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'@' {
            continue;
        }
        let at = i;
        // Match ((?:[A-Za-z0-9-]+\.)+([A-Za-z0-9-]+)) greedily starting at at + 1.
        let dom_start = at + 1;
        let mut j = dom_start;
        let mut last_dot = None;
        let mut last_valid_end = None;
        loop {
            let label_start = j;
            while j < bytes.len() && is_dom(bytes[j]) {
                j += 1;
            }
            if j == label_start {
                break;
            }
            if last_dot.is_some() {
                last_valid_end = Some((last_dot.unwrap(), j));
            }
            if j < bytes.len() && bytes[j] == b'.' {
                last_dot = Some(j);
                j += 1;
            } else {
                break;
            }
        }
        let Some((tld_dot, end)) = last_valid_end else {
            // No valid domain after `@`; continue scanning after `@` so a later
            // `foo@bar@baz.com` still matches `bar@baz.com`.
            i = at + 1;
            continue;
        };
        let domain = &s[dom_start..end];
        let tld = &s[tld_dot + 1..end];
        let head = &domain[..domain.len().saturating_sub(tld.len() + 1)];
        let labels: Vec<&str> = domain.split('.').collect();
        let next = s[end..].chars().next();
        let keep = tld.len() < 2
            || !tld.chars().all(|ch| ch.is_ascii_alphabetic())
            || (next == Some(':') && s[end + 1..].chars().next().is_some_and(|ch| ch.is_ascii_alphanumeric() || "~/._-".contains(ch)))
            || (head.len() > 1 && head.ends_with('x') && head[..head.len() - 1].chars().all(|ch| ch.is_ascii_digit() || ch == '.'))
            || (labels.len() >= 3 && labels[..2].iter().all(|l| !l.is_empty() && l.chars().all(|ch| ch.is_ascii_digit())));
        if !keep {
            out.push_str(&s[pos..local_start]);
            out.push('…');
            pos = end;
        }
        i = end;
    }
    out.push_str(&s[pos..]);
    out
}

/// The agent status herdr-core reports for a terminal (working, blocked,
/// done, idle), as the app last saw it: run/status/<terminal>.state, which the
/// app keeps from the core's events.
pub fn state_of(dir: &Path, terminal: &str) -> Option<String> {
    let pid = std::fs::read_to_string(dir.join("app.pid")).ok()?.trim().parse::<u32>().ok()?;
    if !alive(pid) {
        return None;
    }
    std::fs::read_to_string(dir.join(format!("{}.state", file_name(terminal)))).ok().filter(|s| !s.is_empty())
}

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

pub fn text<'a>(j: &'a Value, path: &[&str]) -> Option<&'a str> {
    path.iter().try_fold(j, |v, k| v.get(*k))?.as_str().filter(|s| !s.is_empty())
}

pub fn number(j: &Value, path: &[&str]) -> Option<f64> {
    path.iter().try_fold(j, |v, k| v.get(*k))?.as_f64()
}

/// `model · effort`. Antigravity's display name already carries the effort in
/// parentheses ("Gemini 4 Neon (High)"); it is shown once, after the dot.
pub fn model(j: &Value) -> Option<String> {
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
pub fn context_used(j: &Value) -> Option<u32> {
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
pub fn quota(j: &Value) -> Vec<String> {
    let left = |label: &str, p: f64| format!("{label} {}%", p.clamp(0.0, 100.0).round() as u32);
    if let Some(q) = j.get("quota").and_then(Value::as_object) {
        // The family in use: Gemini unless the model is a third-party one.
        let model = text(j, &["model", "id"]).unwrap_or("").to_lowercase();
        let family = if model.contains("gemini") || model.is_empty() { "gemini" } else { "3p" };
        return [("5h", "5h"), ("weekly", "7d")]
            .into_iter()
            .filter_map(|(key, label)| {
                let f = q.get(&format!("{family}-{key}"))?.get("remaining_fraction")?.as_f64()?;
                Some(left(label, f * 100.0))
            })
            .collect();
    }
    [("five_hour", "5h"), ("seven_day", "7d")]
        .into_iter()
        .filter_map(|(key, label)| Some(left(label, 100.0 - number(j, &["rate_limits", key, "used_percentage"])?)))
        .collect()
}

// ---------------------------------------------------------------------------
// Native session recording (shared with archive.rs, exact same lock & format)

fn session_dir(app: &Path, terminal: &str) -> PathBuf {
    app.join("sessions").join(file_name(terminal))
}

fn read_segments(app: &Path, terminal: &str) -> Vec<Value> {
    let path = session_dir(app, terminal).join("segments.json");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<Value>>(&t).ok())
        .unwrap_or_default()
}

struct Lock(#[allow(dead_code)] std::fs::File);

fn lock_file(path: &Path) -> Option<Lock> {
    if let Some(d) = path.parent() {
        private_dir(d);
    }
    let mut o = std::fs::OpenOptions::new();
    o.create(true).truncate(false).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let f = o.open(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        // SAFETY: valid open fd; released on close.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) } != 0 {
            return None;
        }
    }
    Some(Lock(f))
}

/// The status line saw the CLI's own session id: remember it on the open segment.
/// Reads first without locking so steady-state calls do zero writes and no flock.
pub fn note_native_in(app: &Path, terminal: &str, agent: &str, id: &str, transcript: Option<&str>, now: u64) {
    let unchanged = |segs: &[Value]| {
        segs.last().is_none_or(|last| {
            last.get("agent").and_then(Value::as_str) != Some(agent)
                || (last.get("native").and_then(Value::as_str) == Some(id)
                    && (transcript.is_none() || last.get("transcript").and_then(Value::as_str) == transcript))
        })
    };
    if unchanged(&read_segments(app, terminal)) {
        return;
    }
    let dir = session_dir(app, terminal);
    if let Some(sessions) = dir.parent() {
        private_dir(sessions);
    }
    private_dir(&dir);
    let _guard = lock_file(&dir.join(".segments.lock"));
    let path = dir.join("segments.json");
    let mut segs: Vec<Value> = match std::fs::read_to_string(&path) {
        Ok(t) => match serde_json::from_str(&t) {
            Ok(v) => v,
            Err(_) => {
                let _ = std::fs::rename(&path, dir.join(format!("segments.broken-{now}.json")));
                Vec::new()
            }
        },
        Err(_) => Vec::new(),
    };
    if unchanged(&segs) {
        return;
    }
    let last = segs.last_mut().expect("checked above");
    last["native"] = json!(id);
    if let Some(t) = transcript {
        last["transcript"] = json!(t);
    }
    if let Ok(text) = serde_json::to_string_pretty(&segs) {
        let _ = write_atomic(&path, text.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_emails_matches_all_rules() {
        assert_eq!(scrub_emails("Signed in as a.b+c@mail.example.co (Pro)"), "Signed in as … (Pro)");
        assert_eq!(scrub_emails("Name <x@y.io>, path /a@b/c"), "Name <…>, path /a@b/c");
        assert_eq!(scrub_emails("mail me@163.com or wu.x@corp.example.com."), "mail … or ….");
        assert_eq!(scrub_emails("me@corp.com: 明天见"), "…: 明天见");
        assert_eq!(scrub_emails("me@corp.com:明天见"), "…:明天见");
        assert_eq!(scrub_emails("git@host.example.org:~/repo"), "git@host.example.org:~/repo");
        for keep in ["git@github.com:org/repo.git", "react@18.2.0", "pkg@1.2.3-rc.1", "icon@2x.png", "icon@1.5x.jpg", "user@localhost", "a@b.1"] {
            assert_eq!(scrub_emails(keep), keep, "keep {keep}");
        }
        assert_eq!(scrub_emails("foo@bar@baz.com"), "foo@…");
    }

    #[test]
    fn droid_transcript_outcome_flips_working_to_done() {
        let dir = std::env::temp_dir().join(format!("steer-status-droid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sess.jsonl");
        let j = json!({ "transcript_path": file.to_string_lossy() });

        // Mid-turn (last line is tool_use): stays working.
        std::fs::write(&file, "{\"type\":\"message\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"tool_use\"}]}}\n").unwrap();
        assert_eq!(effective_state("droid", Some("working".into()), &j).as_deref(), Some("working"));

        // Completed turn (last line is agent_turn_outcome): flips working -> done.
        std::fs::write(&file, "{\"type\":\"message\"}\n{\"type\":\"agent_turn_outcome\",\"reason\":\"completed\"}\n").unwrap();
        assert_eq!(effective_state("droid", Some("working".into()), &j).as_deref(), Some("done"));

        // Interrupted/cancelled turn: flips working -> idle.
        std::fs::write(&file, "{\"type\":\"agent_turn_outcome\",\"reason\":\"cancelled\"}\n").unwrap();
        assert_eq!(effective_state("droid", Some("working".into()), &j).as_deref(), Some("idle"));

        // Non-droid unaffected; non-working state unaffected.
        assert_eq!(effective_state("claude", Some("working".into()), &j).as_deref(), Some("working"));
        assert_eq!(effective_state("droid", Some("blocked".into()), &j).as_deref(), Some("blocked"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
