//! Steer's session archive and handoff (DESIGN.md 7.6).
//!
//! A Steer session is one terminal (`t4`) that may run several agents in turn.
//! `$STEER_HOME/sessions/<terminal>/segments.json` lists them: which CLI, in
//! which folder, from when to when, and the CLI's own session id once known
//! (from `steer run` for Claude Code, from the status line JSON, else found by
//! folder and time in the CLI's local records). Nothing here asks a service:
//! it reads the CLIs' local files, read-only, and herdr's terminal history.
//!
//! `steer history <terminal>` writes the whole conversation, every segment,
//! as Markdown; `steer handoff <terminal> <agent>` writes it, ends the agent
//! in that terminal and starts the next one there, told to read all of it,
//! restate it and wait for the person before going on.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn dir_of(terminal: &str) -> PathBuf {
    crate::mods::app_dir().join("sessions").join(terminal.replace('/', "_"))
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

pub fn segments(terminal: &str) -> Vec<Value> {
    std::fs::read_to_string(dir_of(terminal).join("segments.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

fn save(terminal: &str, segs: &[Value]) {
    let dir = dir_of(terminal);
    let _ = std::fs::create_dir_all(&dir);
    let tmp = dir.join(".segments.tmp");
    if std::fs::write(&tmp, serde_json::to_string_pretty(segs).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, dir.join("segments.json"));
    }
}

/// `steer run` starting an agent in a terminal: a new segment, the last one ended.
/// `shell` is the shell that ran it: still there with no agent means the
/// person quit the agent; gone (core crash, reboot, logout) means it was lost.
pub fn start_segment(terminal: &str, agent: &str, cwd: &str, native: Option<&str>, shell: Option<u32>) {
    let mut segs = segments(terminal);
    let now = now_ms();
    if let Some(last) = segs.last_mut()
        && last.get("ended").map_or(true, Value::is_null)
    {
        last["ended"] = json!(now);
    }
    segs.push(json!({ "agent": agent, "cwd": cwd, "started": now, "ended": null, "native": native, "shell": shell }));
    save(terminal, &segs);
}

/// `steer run --resume`: the open segment goes on, in a new shell.
pub fn resumed_segment(terminal: &str, shell: Option<u32>) -> Option<Value> {
    let mut segs = segments(terminal);
    let last = segs.last_mut()?;
    last["shell"] = json!(shell);
    last["resumed"] = json!(now_ms());
    last["ended"] = Value::Null;
    let out = last.clone();
    save(terminal, &segs);
    Some(out)
}

fn end_segment(terminal: &str) {
    let mut segs = segments(terminal);
    if let Some(last) = segs.last_mut() {
        last["ended"] = json!(now_ms());
        save(terminal, &segs);
    }
}

/// The CLI's own id for a segment's conversation, for resuming it: noted from
/// the status line (Claude Code, droid, Antigravity), else found in the
/// CLI's own records by folder and start time (Codex, Devin).
pub fn native_id(seg: &Value) -> Option<String> {
    if let Some(id) = seg.get("native").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        return Some(id.to_owned());
    }
    let agent = seg.get("agent").and_then(Value::as_str)?;
    let cwd = seg.get("cwd").and_then(Value::as_str).unwrap_or("");
    let started = seg.get("started").and_then(Value::as_u64).unwrap_or(0);
    let h = home();
    match agent {
        "codex" => {
            let mut files = Vec::new();
            files_under(&h.join(".codex/sessions"), 4, "jsonl", &mut files);
            let path = newest(files.into_iter(), started, |p| {
                first_line_json(p).and_then(|d| d.pointer("/payload/cwd").and_then(Value::as_str).map(|c| c == cwd)).unwrap_or(false)
            })?;
            // rollout-<time>-<uuid>.jsonl, and the meta line names it too.
            first_line_json(&path).and_then(|d| d.pointer("/payload/id").and_then(Value::as_str).map(str::to_owned))
                .or_else(|| path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.get(s.len().saturating_sub(36)..)).map(str::to_owned))
        }
        "devin" => {
            let db = h.join(".local/share/devin/cli/sessions.db");
            let q = cwd.replace('\'', "''");
            sqlite(&db, &format!("select id from sessions where working_directory = '{q}' and created_at * 1000 + 1000 >= {started} order by created_at desc limit 1")).into_iter().next()
        }
        _ => None,
    }
}

/// Whether a terminal's shell has it back (`hc get --json`): core reports no
/// foreground then, or the shell itself.
fn at_shell(d: &Value) -> bool {
    match d.get("foreground") {
        None | Some(Value::Null) => true,
        Some(fg) => fg.get("name").and_then(Value::as_str).is_some_and(|n| SHELLS.contains(&n.trim_start_matches('-'))),
    }
}

const SHELLS: &[&str] = &["zsh", "bash", "fish", "sh", "dash", "nu", "elvish", "xonsh", "tcsh", "csh", "ksh"];

/// `steer resume [--auto] [terminal…]`: agents lost with their shell (core
/// crash, reboot, logout) start again in their terminal, on their own
/// conversation, with nothing sent to them. An agent the person quit stays
/// quit. `--auto` follows `archive.auto_resume` (on unless false).
pub fn resume(args: &[String]) -> i32 {
    let auto = args.iter().any(|a| a == "--auto");
    if auto && crate::steer::config().pointer("/archive/auto_resume").and_then(Value::as_bool) == Some(false) {
        return 0;
    }
    let only: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let hc = crate::core_bin::path();
    let run = |a: &[&str]| std::process::Command::new(&hc).args(a).output().ok();
    let Some(ls) = run(&["ls", "--json"]).and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()) else { return 1 };
    let mut out = Vec::new();
    for t in ls.get("terminals").and_then(Value::as_array).into_iter().flatten() {
        let Some(addr) = t.get("address").and_then(Value::as_str) else { continue };
        if addr.contains('/') || (!only.is_empty() && !only.iter().any(|o| o.as_str() == addr)) {
            continue;
        }
        let segs = segments(addr);
        let Some(last) = segs.last() else { continue };
        if !last.get("ended").map_or(true, Value::is_null) {
            continue;
        }
        let Some(d) = run(&["get", addr, "--json"]).and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()) else { continue };
        // Steer brings its sessions back (agy only through the PinGate shim):
        // Revive's switch for the terminal keeps it from starting them again.
        if d.pointer("/labels/revive.auto").and_then(Value::as_str) != Some("off") {
            let _ = run(&["label", addr, "revive.auto=off"]);
        }
        if !at_shell(&d) {
            continue; // the agent (or something else) is running there
        }
        // Only sessions that noted their shell: without it a quit can't be told from a loss.
        let Some(shell) = last.get("shell").and_then(Value::as_u64) else { continue };
        if d.get("pid").and_then(Value::as_u64) == Some(shell) {
            end_segment(addr); // the same shell: the person quit the agent
            continue;
        }
        if last.get("resumed").and_then(Value::as_u64).is_some_and(|r| now_ms().saturating_sub(r) < 120_000) {
            continue; // tried a moment ago; don't loop
        }
        let Some(agent) = last.get("agent").and_then(Value::as_str) else { continue };
        let line = format!("{} run {agent} --resume", crate::steer::shim());
        if run(&["send", addr, &line]).is_some_and(|o| o.status.success()) {
            out.push(json!({ "terminal": addr, "agent": agent }));
        }
    }
    println!("{}", json!({ "resumed": out }));
    0
}

/// The status line saw the CLI's own session id: remember it on the open segment.
pub fn note_native(terminal: &str, agent: &str, id: &str, transcript: Option<&str>) {
    let mut segs = segments(terminal);
    let Some(last) = segs.last_mut() else { return };
    if last.get("agent").and_then(Value::as_str) != Some(agent) {
        return;
    }
    let same = last.get("native").and_then(Value::as_str) == Some(id) && (transcript.is_none() || last.get("transcript").and_then(Value::as_str) == transcript);
    if same {
        return;
    }
    last["native"] = json!(id);
    if let Some(t) = transcript {
        last["transcript"] = json!(t);
    }
    save(terminal, &segs);
}

/// One message of a conversation, whatever CLI it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub role: &'static str, // "user" | "agent" | "tool" | "result"
    pub text: String,
}

const TOOL_CHARS: usize = 1500;

fn clip(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        return s.to_owned();
    }
    let head: String = s.chars().take(n).collect();
    format!("{head}…（共 {} 字，已截断）", s.chars().count())
}

fn content_texts(c: &Value) -> Vec<(String, Value)> {
    match c {
        Value::String(s) => vec![("text".into(), Value::String(s.clone()))],
        Value::Array(items) => items.iter().map(|i| (i.get("type").and_then(Value::as_str).unwrap_or("").to_owned(), i.clone())).collect(),
        _ => vec![],
    }
}

fn str_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(|x| x.get("text").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| str_of(x))).collect::<Vec<_>>().join("\n"),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Claude Code: `~/.claude/projects/<folder>/<session>.jsonl`.
pub fn claude_turns(text: &str) -> Vec<Turn> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Ok(d) = serde_json::from_str::<Value>(line) else { continue };
        if d.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let kind = d.get("type").and_then(Value::as_str).unwrap_or("");
        let Some(msg) = d.get("message") else { continue };
        for (t, item) in content_texts(msg.get("content").unwrap_or(&Value::Null)) {
            match (kind, t.as_str()) {
                ("user", "text") => {
                    let s = item.get("text").map(str_of).unwrap_or_else(|| str_of(&item));
                    if !s.trim().is_empty() && !s.starts_with("<command-") && !s.starts_with("<local-command") {
                        out.push(Turn { role: "user", text: s });
                    }
                }
                ("user", "tool_result") => out.push(Turn { role: "result", text: clip(&str_of(item.get("content").unwrap_or(&Value::Null)), TOOL_CHARS) }),
                ("assistant", "text") => out.push(Turn { role: "agent", text: item.get("text").map(str_of).unwrap_or_default() }),
                ("assistant", "tool_use") => {
                    let name = item.get("name").and_then(Value::as_str).unwrap_or("tool");
                    out.push(Turn { role: "tool", text: format!("{name} {}", clip(&item.get("input").map(Value::to_string).unwrap_or_default(), 600)) });
                }
                _ => {}
            }
        }
    }
    out
}

/// Codex: `~/.codex/sessions/**/rollout-*.jsonl` response items.
pub fn codex_turns(text: &str) -> Vec<Turn> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Ok(d) = serde_json::from_str::<Value>(line) else { continue };
        if d.get("type").and_then(Value::as_str) != Some("response_item") {
            continue;
        }
        let p = d.get("payload").cloned().unwrap_or(Value::Null);
        match p.get("type").and_then(Value::as_str).unwrap_or("") {
            "message" => {
                let role = match p.get("role").and_then(Value::as_str) {
                    Some("user") => "user",
                    Some("assistant") => "agent",
                    _ => continue,
                };
                let s = p.get("content").and_then(Value::as_array).map(|a| a.iter().filter_map(|c| c.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n")).unwrap_or_default();
                // Codex puts its environment and AGENTS.md in user-role messages.
                if s.trim().is_empty() || s.starts_with("<environment_context>") || s.starts_with("# AGENTS.md") || s.starts_with("<user_instructions>") {
                    continue;
                }
                out.push(Turn { role, text: s });
            }
            "function_call" | "custom_tool_call" => {
                let name = p.get("name").and_then(Value::as_str).unwrap_or("tool");
                let args = p.get("arguments").or_else(|| p.get("input")).map(str_of).unwrap_or_default();
                out.push(Turn { role: "tool", text: format!("{name} {}", clip(&args, 600)) });
            }
            "function_call_output" | "custom_tool_call_output" => {
                out.push(Turn { role: "result", text: clip(&str_of(p.get("output").unwrap_or(&Value::Null)), TOOL_CHARS) });
            }
            _ => {}
        }
    }
    out
}

/// droid: `~/.factory/sessions/<folder>/<id>.jsonl` messages.
pub fn droid_turns(text: &str) -> Vec<Turn> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Ok(d) = serde_json::from_str::<Value>(line) else { continue };
        if d.get("type").and_then(Value::as_str) != Some("message") {
            continue;
        }
        let m = d.get("message").cloned().unwrap_or(Value::Null);
        let role = m.get("role").and_then(Value::as_str).unwrap_or("");
        for (t, item) in content_texts(m.get("content").unwrap_or(&Value::Null)) {
            match (role, t.as_str()) {
                ("user", "text") => {
                    let s = item.get("text").map(str_of).unwrap_or_default();
                    if !s.trim().is_empty() && !s.starts_with("<system-reminder>") {
                        out.push(Turn { role: "user", text: s });
                    }
                }
                ("assistant", "text") => out.push(Turn { role: "agent", text: item.get("text").map(str_of).unwrap_or_default() }),
                ("assistant", "tool_use") => out.push(Turn { role: "tool", text: format!("{} {}", item.get("name").and_then(Value::as_str).unwrap_or("tool"), clip(&item.get("input").map(Value::to_string).unwrap_or_default(), 600)) }),
                ("user", "tool_result") => out.push(Turn { role: "result", text: clip(&str_of(item.get("content").unwrap_or(&Value::Null)), TOOL_CHARS) }),
                _ => {}
            }
        }
    }
    out
}

/// Devin: one JSON chat message per row of `message_nodes`.
pub fn devin_turns(rows: &[String]) -> Vec<Turn> {
    let mut out = Vec::new();
    for r in rows {
        let Ok(d) = serde_json::from_str::<Value>(r) else { continue };
        let content = str_of(d.get("content").unwrap_or(&Value::Null));
        match d.get("role").and_then(Value::as_str).unwrap_or("") {
            "user" if !content.trim().is_empty() => out.push(Turn { role: "user", text: content }),
            "assistant" => {
                if !content.trim().is_empty() {
                    out.push(Turn { role: "agent", text: content });
                }
                for c in d.get("tool_calls").and_then(Value::as_array).into_iter().flatten() {
                    let f = c.get("function").unwrap_or(c);
                    out.push(Turn { role: "tool", text: format!("{} {}", f.get("name").and_then(Value::as_str).unwrap_or("tool"), clip(&f.get("arguments").map(str_of).unwrap_or_default(), 600)) });
                }
            }
            "tool" => out.push(Turn { role: "result", text: clip(&content, TOOL_CHARS) }),
            _ => {}
        }
    }
    out
}

/// Antigravity keeps each step as an undocumented protobuf blob. Without its
/// schema, the readable text inside is kept in order: enough for a reader,
/// and herdr's terminal history is added beside it.
pub fn protobuf_strings(blob: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    walk_proto(blob, 0, &mut out);
    out
}

fn walk_proto(b: &[u8], depth: usize, out: &mut Vec<String>) {
    let mut i = 0;
    while i < b.len() {
        let Some((key, n)) = varint(&b[i..]) else { return };
        i += n;
        match key & 7 {
            0 => match varint(&b[i..]) { Some((_, n)) => i += n, None => return },
            1 => i += 8,
            5 => i += 4,
            2 => {
                let Some((len, n)) = varint(&b[i..]) else { return };
                i += n;
                let len = len as usize;
                if i + len > b.len() {
                    return;
                }
                let field = &b[i..i + len];
                i += len;
                let mut nested = Vec::new();
                let nested_ok = depth < 12 && len > 1 && parses(field) && {
                    walk_proto(field, depth + 1, &mut nested);
                    !nested.is_empty()
                };
                if nested_ok {
                    out.extend(nested);
                } else if let Ok(s) = std::str::from_utf8(field) {
                    let s = s.trim();
                    if s.chars().count() >= 2 && s.chars().filter(|c| c.is_control() && *c != '\n' && *c != '\t').count() == 0 {
                        out.push(s.to_owned());
                    }
                }
            }
            _ => return,
        }
    }
}

fn parses(b: &[u8]) -> bool {
    let mut i = 0;
    while i < b.len() {
        let Some((key, n)) = varint(&b[i..]) else { return false };
        if key >> 3 == 0 {
            return false;
        }
        i += n;
        match key & 7 {
            0 => match varint(&b[i..]) { Some((_, n)) => i += n, None => return false },
            1 => i += 8,
            5 => i += 4,
            2 => {
                let Some((len, n)) = varint(&b[i..]) else { return false };
                i += n + len as usize;
            }
            _ => return false,
        }
    }
    i == b.len()
}

fn varint(b: &[u8]) -> Option<(u64, usize)> {
    let mut v = 0u64;
    for (i, byte) in b.iter().take(10).enumerate() {
        v |= ((byte & 0x7f) as u64) << (7 * i);
        if byte & 0x80 == 0 {
            return Some((v, i + 1));
        }
    }
    None
}

/// `/Users/me/Code/app` → `-Users-me-Code-app`, as Claude Code and droid name folders.
pub fn folder_key(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

fn newest(paths: impl Iterator<Item = PathBuf>, after_ms: u64, matches: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    paths
        .filter_map(|p| {
            let m = std::fs::metadata(&p).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
            (m + 1000 >= after_ms).then_some((m, p))
        })
        .filter(|(_, p)| matches(p))
        .max_by_key(|(m, _)| *m)
        .map(|(_, p)| p)
}

fn files_under(dir: &Path, depth: usize, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() && depth > 0 {
            files_under(&p, depth - 1, ext, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some(ext) {
            out.push(p);
        }
    }
}

fn first_line_json(p: &Path) -> Option<Value> {
    use std::io::BufRead;
    let f = std::fs::File::open(p).ok()?;
    let line = std::io::BufReader::new(f).lines().next()?.ok()?;
    serde_json::from_str(&line).ok()
}

fn sqlite(db: &Path, sql: &str) -> Vec<String> {
    let uri = format!("file:{}?immutable=1", db.display());
    std::process::Command::new("sqlite3")
        .args([uri.as_str(), sql])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The turns of one segment, from the CLI's own local record; None if it can't be found.
pub fn segment_turns(seg: &Value) -> Option<(Vec<Turn>, String)> {
    let agent = seg.get("agent").and_then(Value::as_str)?;
    let cwd = seg.get("cwd").and_then(Value::as_str).unwrap_or("");
    let started = seg.get("started").and_then(Value::as_u64).unwrap_or(0);
    let native = seg.get("native").and_then(Value::as_str).filter(|s| !s.is_empty());
    let h = home();
    match agent {
        "claude" => {
            let path = seg.get("transcript").and_then(Value::as_str).map(PathBuf::from)
                .or_else(|| native.map(|id| h.join(".claude/projects").join(folder_key(cwd)).join(format!("{id}.jsonl"))))?;
            let text = std::fs::read_to_string(&path).ok()?;
            Some((claude_turns(&text), path.display().to_string()))
        }
        "codex" => {
            let mut files = Vec::new();
            files_under(&h.join(".codex/sessions"), 4, "jsonl", &mut files);
            let path = newest(files.into_iter(), started, |p| {
                first_line_json(p).and_then(|d| d.pointer("/payload/cwd").and_then(Value::as_str).map(|c| c == cwd)).unwrap_or(false)
            })?;
            Some((codex_turns(&std::fs::read_to_string(&path).ok()?), path.display().to_string()))
        }
        "droid" => {
            let mut files = Vec::new();
            files_under(&h.join(".factory/sessions").join(folder_key(cwd)), 0, "jsonl", &mut files);
            let path = match native {
                Some(id) => files.into_iter().find(|p| p.file_stem().and_then(|s| s.to_str()) == Some(id))?,
                None => newest(files.into_iter(), started, |_| true)?,
            };
            Some((droid_turns(&std::fs::read_to_string(&path).ok()?), path.display().to_string()))
        }
        "devin" => {
            let db = h.join(".local/share/devin/cli/sessions.db");
            let q = cwd.replace('\'', "''");
            let id = sqlite(&db, &format!("select id from sessions where working_directory = '{q}' and created_at * 1000 + 1000 >= {started} order by created_at desc limit 1")).into_iter().next()?;
            let rows = sqlite(&db, &format!("select replace(replace(chat_message, char(10), '\\n'), char(13), '') from message_nodes where session_id = '{}' order by row_id", id.replace('\'', "''")));
            let rows: Vec<String> = rows.into_iter().map(|r| r.replace("\\n", "\n")).collect();
            Some((devin_turns(&rows), format!("{} · {id}", db.display())))
        }
        "agy" | "antigravity" => {
            let dir = h.join(".gemini/antigravity-cli/conversations");
            let mut files = Vec::new();
            files_under(&dir, 0, "db", &mut files);
            let path = match native {
                Some(id) => dir.join(format!("{id}.db")),
                None => newest(files.into_iter(), started, |_| true)?,
            };
            let hex = sqlite(&path, "select hex(step_payload) from steps order by idx");
            let mut turns = Vec::new();
            for h in hex {
                let bytes: Vec<u8> = (0..h.len() / 2).filter_map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).ok()).collect();
                let text = protobuf_strings(&bytes).into_iter().filter(|s| s.chars().count() > 3).collect::<Vec<_>>().join("\n");
                if !text.trim().is_empty() {
                    turns.push(Turn { role: "agent", text: clip(&text, 4000) });
                }
            }
            Some((turns, path.display().to_string()))
        }
        _ => None,
    }
}

pub fn agent_name(agent: &str) -> &'static str {
    match agent {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "agy" | "antigravity" => "Antigravity",
        "droid" => "droid",
        "devin" => "Devin",
        _ => "Agent",
    }
}

fn hm(ms: u64) -> String {
    let out = std::process::Command::new("date").args(["-r", &(ms / 1000).to_string(), "+%m-%d %H:%M"]).output().ok();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default()
}

/// The whole conversation of a terminal, every segment, as Markdown.
/// `terminal_text`: herdr's history of the terminal, added for what a
/// segment's record doesn't hold (Antigravity's, a missing record).
pub fn history_markdown(terminal: &str, segs: &[Value], terminal_text: Option<&str>) -> (String, usize) {
    let mut md = format!("# 会话历史 · {terminal}\n\n由 Steer 从各 CLI 的本地记录导出，按时间顺序。工具输出过长的部分已截断。\n");
    let mut turns_total = 0;
    let mut need_terminal = segs.is_empty();
    for (i, seg) in segs.iter().enumerate() {
        let agent = seg.get("agent").and_then(Value::as_str).unwrap_or("");
        let name = agent_name(agent);
        let from = seg.get("started").and_then(Value::as_u64).map(hm).unwrap_or_default();
        let to = seg.get("ended").and_then(Value::as_u64).map(hm).unwrap_or_else(|| "现在".into());
        md.push_str(&format!("\n## 第 {} 段 · {name} · {from} – {to}\n\n", i + 1));
        match segment_turns(seg) {
            Some((turns, source)) if !turns.is_empty() => {
                md.push_str(&format!("来源：`{source}`\n\n"));
                let users = turns.iter().filter(|t| t.role == "user").count();
                turns_total += users;
                for t in turns {
                    match t.role {
                        "user" => md.push_str(&format!("### 用户\n\n{}\n\n", t.text.trim())),
                        "agent" => md.push_str(&format!("### {name}\n\n{}\n\n", t.text.trim())),
                        "tool" => md.push_str(&format!("> 工具：{}\n\n", t.text.trim().replace('\n', " "))),
                        _ => md.push_str(&format!("```\n{}\n```\n\n", t.text.trim())),
                    }
                }
                if matches!(agent, "agy" | "antigravity") {
                    need_terminal = true;
                }
            }
            _ => {
                md.push_str("（找不到这一段的本地记录，见文末的终端记录。）\n\n");
                need_terminal = true;
            }
        }
    }
    if need_terminal && let Some(text) = terminal_text.filter(|t| !t.trim().is_empty()) {
        md.push_str("\n## 终端记录（herdr）\n\n```\n");
        md.push_str(text.trim_end());
        md.push_str("\n```\n");
    }
    (md, turns_total)
}

fn terminal_text(terminal: &str) -> Option<String> {
    let out = std::process::Command::new(crate::core_bin::path()).args(["read", terminal, "--lines", "4000"]).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `steer history <terminal> [--out FILE]`: writes the history and prints where.
pub fn history(args: &[String]) -> i32 {
    let Some(terminal) = args.first() else {
        eprintln!("usage: steer history <terminal> [--out FILE]");
        return 2;
    };
    let out = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).map(PathBuf::from)
        .unwrap_or_else(|| dir_of(terminal).join("history.md"));
    let segs = segments(terminal);
    let (md, turns) = history_markdown(terminal, &segs, terminal_text(terminal).as_deref());
    if let Some(dir) = out.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&out, &md) {
        eprintln!("steer history: {e}");
        return 1;
    }
    println!("{}", json!({ "path": out, "turns": turns, "segments": segs.len(), "tokens": estimate_tokens(&md) }));
    0
}

/// A rough size for the handoff card: about 4 bytes of English or 1.5 CJK characters a token.
pub fn estimate_tokens(text: &str) -> usize {
    let cjk = text.chars().filter(|c| ('\u{3400}'..='\u{9fff}').contains(c)).count();
    let other = text.len().saturating_sub(cjk * 3);
    cjk * 2 / 3 + other / 4
}

/// What the next agent is told first.
pub fn handoff_prompt(terminal: &str, from: &str, path: &Path, turns: usize, tokens: usize, note: Option<&str>, cfg: &Value) -> String {
    let h = cfg.get("handoff").cloned().unwrap_or(Value::Null);
    let recent = h.get("overflow").and_then(Value::as_str) == Some("recent");
    let restate = h.get("restate").and_then(Value::as_bool).unwrap_or(true);
    let read = if recent {
        "文件很长时可以只读最近的部分，但开头的目标和用户的纠正要找到并读完。"
    } else {
        "从头读到尾，不要只看开头或摘要；文件很长就分段读并记笔记，直到读完。"
    };
    let mut p = format!(
        "你接手终端 {terminal} 的工作，之前由 {from} 进行。\n\
         先完整阅读 {path}（共 {turns} 轮对话，约 {tokens} token）。{read}\n\
         再看当前改动（git status、git diff）和这个会话的子 Agent（hc ls 中父会话是 {terminal} 的终端）。",
        path = path.display()
    );
    p.push('\n');
    p.push_str(if restate {
        "读完后用你自己的话复述：1. 目标；2. 已经定下的决定；3. 用户提过的纠正和约束；4. 已完成的部分；5. 未完成的事项。\n复述后停下，等用户确认理解无误再继续工作。"
    } else {
        "读完后直接继续未完成的事项；遇到不确定的地方先问用户。"
    });
    if let Some(n) = note.filter(|n| !n.trim().is_empty()) {
        p.push_str(&format!("\n\n用户的补充说明：{}", n.trim()));
    }
    p
}

/// `steer handoff <terminal> <agent> [--note TEXT]`: same session, the next agent.
pub fn handoff(args: &[String]) -> i32 {
    let (Some(terminal), Some(to)) = (args.first(), args.get(1)) else {
        eprintln!("usage: steer handoff <terminal> <claude|codex|agy|droid|devin> [--note TEXT]");
        return 2;
    };
    let note = args.iter().position(|a| a == "--note").and_then(|i| args.get(i + 1)).map(String::as_str);
    let hc = crate::core_bin::path();
    let segs = segments(terminal);
    let from = segs.last().and_then(|s| s.get("agent")).and_then(Value::as_str).map(agent_name).unwrap_or("上一个 Agent");
    let (md, turns) = history_markdown(terminal, &segs, terminal_text(terminal).as_deref());
    let dir = dir_of(terminal);
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("history-{}.md", now_ms()));
    if let Err(e) = std::fs::write(&path, &md) {
        eprintln!("steer handoff: {e}");
        return 1;
    }
    let prompt = handoff_prompt(terminal, from, &path, turns, estimate_tokens(&md), note, &crate::steer::config());
    let task = dir.join("handoff-task.md");
    let _ = std::fs::write(&task, &prompt);

    // End the agent in that terminal, back to its shell (Steer runs agents in a
    // shell that stays): stop key, then the CLI's quit keys, until the shell has it.
    let run = |a: &[&str]| std::process::Command::new(&hc).args(a).output().ok();
    let shell_has_it = || {
        run(&["get", terminal, "--json"])
            .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
            .is_some_and(|d| at_shell(&d))
    };
    if !shell_has_it() {
        let _ = run(&["interrupt", terminal]);
    }
    // CLIs quit on a quick second press (Claude Code's window is under a second).
    let ms = |n| std::thread::sleep(std::time::Duration::from_millis(n));
    'quit: for key in ["ctrl+c", "ctrl+d", "ctrl+c"] {
        if shell_has_it() {
            break;
        }
        let _ = run(&["keys", terminal, key]);
        ms(250);
        // A second ctrl+d at the shell would end the terminal itself.
        if shell_has_it() {
            break;
        }
        let _ = run(&["keys", terminal, key]);
        for _ in 0..6 {
            ms(300);
            if shell_has_it() {
                break 'quit;
            }
        }
    }
    if !shell_has_it() {
        eprintln!("steer handoff: the agent in {terminal} did not exit; the history is at {}", path.display());
        return 1;
    }
    let line = format!("{} run {} --task-file {}", crate::steer::shim(), to, shell_word(&task.to_string_lossy()));
    match run(&["send", terminal, &line]) {
        Some(o) if o.status.success() => {
            println!("{}", json!({ "terminal": terminal, "to": to, "history": path, "turns": turns }));
            0
        }
        _ => {
            eprintln!("steer handoff: could not start {to} in {terminal}");
            1
        }
    }
}

fn shell_word(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_records_become_turns() {
        let text = [
            r#"{"type":"user","message":{"role":"user","content":"把状态色拉开 15°"}}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"好的"},{"type":"tool_use","name":"Edit","input":{"file":"tokens.ts"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"ok"}]}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"role":"assistant","content":[{"type":"text","text":"sub"}]}}"#,
        ].join("\n");
        let turns = claude_turns(&text);
        assert_eq!(turns.iter().map(|t| t.role).collect::<Vec<_>>(), ["user", "agent", "tool", "result"]);
        assert_eq!(turns[0].text, "把状态色拉开 15°");
        assert!(turns[2].text.starts_with("Edit "));
    }

    #[test]
    fn codex_skips_its_environment_messages() {
        let text = [
            r#"{"type":"session_meta","payload":{"cwd":"/x"}}"#,
            r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>…"}]}}"#,
            r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"补测试"}]}}"#,
            r#"{"type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"cmd\":\"bun test\"}"}}"#,
            r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"12 通过"}]}}"#,
        ].join("\n");
        let turns = codex_turns(&text);
        assert_eq!(turns.iter().map(|t| t.role).collect::<Vec<_>>(), ["user", "tool", "agent"]);
    }

    #[test]
    fn protobuf_text_comes_out_in_order() {
        // field 1: "hello world", field 2: { field 1: "嵌套文字" }
        let inner = [&[0x0a, 12][..], "嵌套文字".as_bytes()].concat();
        let blob = [&[0x0a, 11][..], b"hello world", &[0x12, inner.len() as u8], &inner].concat();
        assert_eq!(protobuf_strings(&blob), ["hello world", "嵌套文字"]);
    }

    #[test]
    fn folder_keys_match_claude_code() {
        assert_eq!(folder_key("/Users/wuxudong/Code/codex"), "-Users-wuxudong-Code-codex");
        assert_eq!(folder_key("/a/.worktrees/x"), "-a--worktrees-x");
    }

    #[test]
    fn the_handoff_prompt_asks_for_all_of_it_and_a_restatement() {
        let p = handoff_prompt("t4", "Antigravity", Path::new("/h/history.md"), 86, 412_000, Some("状态色以附录为准"), &Value::Null);
        assert!(p.contains("先完整阅读 /h/history.md（共 86 轮对话，约 412000 token）"));
        assert!(p.contains("从头读到尾") && p.contains("git diff") && p.contains("等用户确认"));
        assert!(p.ends_with("用户的补充说明：状态色以附录为准"));
        let q = handoff_prompt("t4", "Codex", Path::new("/h/h.md"), 1, 10, None, &json!({ "handoff": { "overflow": "recent", "restate": false } }));
        assert!(q.contains("最近的部分") && !q.contains("等用户确认"));
    }

    #[test]
    fn a_shell_has_the_terminal_with_no_foreground_or_a_shell_one() {
        assert!(at_shell(&json!({ "pid": 7, "foreground": null })));
        assert!(at_shell(&json!({ "foreground": { "name": "-zsh", "pid": 7 } })));
        assert!(!at_shell(&json!({ "foreground": { "name": "devin", "pid": 9 } })));
    }

    #[test]
    fn history_falls_back_to_the_terminal() {
        let (md, turns) = history_markdown("t9", &[], Some("$ ls\nREADME.md"));
        assert_eq!(turns, 0);
        assert!(md.contains("## 终端记录（herdr）") && md.contains("README.md"));
    }
}
