//! Unified adapter layer for every AI coding CLI Steer manages.
//!
//! Adding a new CLI means adding one module under `src/steer/adapters/` that
//! implements [`AgentAdapter`] and registering it in [`ALL`]. Launch flags,
//! status line wiring, native conversation discovery, transcript parsing,
//! install detection and `steer agents --json` metadata all flow from this
//! single registry.

pub mod agy;
pub mod claude;
pub mod codex;
pub mod devin;
pub mod droid;

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

use super::Launch;

/// Static capabilities and metadata for one supported CLI.
#[derive(Debug, Clone, Copy)]
pub struct AgentSpec {
    /// Canonical key used in `steer run <key>`, `steer.json`, and `segments.json`.
    pub key: &'static str,
    /// `herdr-core`'s program key (`"antigravity"` for `"agy"`).
    pub program: &'static str,
    /// Additional names accepted by [`find`] or reported by the CLI.
    pub aliases: &'static [&'static str],
    /// Display name shown in UI and exported Markdown history.
    pub name: &'static str,
    /// Single-letter mark (DESIGN.md 7.2).
    pub letter: &'static str,
    /// Semantic theme token name for the letter tile foreground.
    pub tone: &'static str,
    /// Documented context window in tokens, when fixed.
    pub context_window: Option<u64>,
    /// Whether this CLI supports a reasoning-effort option.
    pub supports_effort: bool,
    /// Whether collaboration rules must be prepended to the first user message.
    pub rules_in_first_message: bool,
    /// Whether `steer history` should also append herdr's terminal output beside parsed turns.
    pub append_terminal_fallback: bool,
    /// Status line mode: `"command"`, `"builtin"`, or `"none"`.
    pub statusline_mode: &'static str,
    /// Whether this CLI may only execute through PinGate (`~/.local/bin/agy`).
    pub pin_gate_required: bool,
    /// Native transcript path relative to `$HOME` (for settings / inspection).
    pub source_path: &'static str,
    /// Human-readable native transcript location.
    pub source_shown: &'static str,
    /// Optional caveat about reading this CLI's native transcript.
    pub source_note: Option<&'static str>,
}

/// One message of a conversation, normalized across all CLIs.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub role: &'static str, // "user" | "agent" | "tool" | "result"
    pub text: String,
}

/// Inputs prepared by `steer::launch_in` for an adapter's [`AgentAdapter::build_launch`].
pub struct LaunchContext<'a> {
    pub task: Option<&'a str>,
    pub extra: &'a [String],
    pub agent_cfg: &'a Value,
    pub app_home: &'a Path,
    pub user_home: &'a Path,
    pub session: Option<&'a str>,
    pub resume: Option<Option<&'a str>>,
    pub rules: &'a str,
    pub first_message: Option<&'a str>,
    pub status_command: &'a str,
    pub user_args: Vec<String>,
}

impl<'a> LaunchContext<'a> {
    pub fn is_new(&self) -> bool {
        self.resume.is_none()
    }

    pub fn model(&self) -> Option<&'a str> {
        self.agent_cfg.get("model").and_then(Value::as_str).filter(|s| !s.is_empty())
    }

    pub fn effort(&self) -> Option<&'a str> {
        self.agent_cfg.get("effort").and_then(Value::as_str).filter(|s| !s.is_empty())
    }

    pub fn program_or(&self, default: &str) -> String {
        self.agent_cfg
            .get("path")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| default.to_owned())
    }
}

/// Contract implemented once per AI coding CLI.
pub trait AgentAdapter: Sync {
    fn spec(&self) -> &'static AgentSpec;

    /// Whether Steer generates a fresh UUID session id upfront on a new run.
    fn generates_session_id(&self) -> bool {
        false
    }

    /// Builds the process command, arguments and session-only env for one run.
    fn build_launch(&self, ctx: &LaunchContext<'_>) -> Result<Launch, String>;

    /// Locates the segment's native conversation id and local backing file/db.
    fn find_native(&self, home: &Path, seg: &Value, win: (u64, u64), claimed: &[String]) -> Option<(String, PathBuf)>;

    /// Reads normalized turns and a display source label from the backing file/db.
    fn read_turns(&self, id: &str, path: &Path) -> Option<(Vec<Turn>, String)>;

    /// Whether the CLI is available to run on this machine.
    fn is_installed(&self, cfg: &Value, _home: &Path) -> bool {
        default_installed(cfg, self.spec().key)
    }

    /// Optional suffix appended when `is_installed` fails (e.g. PinGate guidance).
    fn missing_reason(&self) -> &'static str {
        ""
    }
}

/// All CLI adapters Steer supports, in canonical display order.
pub const ALL: &[&dyn AgentAdapter] = &[
    &claude::ADAPTER,
    &codex::ADAPTER,
    &agy::ADAPTER,
    &droid::ADAPTER,
    &devin::ADAPTER,
];

/// Looks up an adapter by canonical key, herdr program key, or alias (case-insensitive).
pub fn find(name: &str) -> Option<&'static dyn AgentAdapter> {
    let q = name.trim().to_ascii_lowercase();
    if q.is_empty() {
        return None;
    }
    ALL.iter().copied().find(|a| {
        let s = a.spec();
        s.key == q || s.program == q || s.aliases.iter().any(|al| *al == q)
    })
}

/// Human-readable list of canonical agent keys for error messages.
pub fn known_list() -> String {
    let keys: Vec<&str> = ALL.iter().map(|a| a.spec().key).collect();
    match keys.as_slice() {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [head @ .., last] => format!("{} or {last}", head.join(", ")),
    }
}

/// JSON description of every registered adapter (`steer agents --json`).
pub fn specs_json() -> Value {
    Value::Array(
        ALL.iter()
            .map(|a| {
                let s = a.spec();
                json!({
                    "key": s.key,
                    "program": s.program,
                    "aliases": s.aliases,
                    "name": s.name,
                    "letter": s.letter,
                    "tone": s.tone,
                    "window": s.context_window,
                    "supports_effort": s.supports_effort,
                    "rules_in_first_message": s.rules_in_first_message,
                    "append_terminal_fallback": s.append_terminal_fallback,
                    "statusline_mode": s.statusline_mode,
                    "pin_gate_required": s.pin_gate_required,
                    "source": {
                        "path": s.source_path,
                        "shown": s.source_shown,
                        "note": s.source_note,
                    }
                })
            })
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// Shared helpers used across adapters

pub(crate) const TOOL_CHARS: usize = 1500;

/// A TOML basic string (a JSON string is one) for codex's `-c key=value`.
pub(crate) fn toml_string(s: &str) -> String {
    Value::String(s.to_owned()).to_string()
}

/// The task (or first message), after `--`, so one starting with `-` is not read as a flag.
pub(crate) fn positional(args: &mut Vec<String>, t: Option<&str>) {
    if let Some(t) = t {
        args.extend(["--".into(), t.into()]);
    }
}

/// Default install probe: configured `agents.<key>.path`, `PATH`, else login shell.
pub(crate) fn default_installed(cfg: &Value, key: &str) -> bool {
    let program = cfg
        .pointer(&format!("/agents/{key}/path"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(key);
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    if std::env::split_paths(&path).any(|d| d.join(program).is_file()) {
        return true;
    }
    let sh = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into());
    let mut cmd = Command::new(sh);
    cmd.args(["-lic", &format!("command -v {}", crate::archive::shell_word(program))]);
    match crate::archive::run_with_timeout(&mut cmd, crate::archive::HC_MS) {
        Some((ok, out)) => ok
            && String::from_utf8_lossy(&out)
                .lines()
                .any(|l| l.trim() == program || l.trim().ends_with(&format!("/{program}"))),
        None => true,
    }
}

/// `/Users/me/Code/app` → `-Users-me-Code-app`, as Claude Code and droid name folders.
pub fn folder_key(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

pub(crate) fn clip(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        return s.to_owned();
    }
    let head: String = s.chars().take(n).collect();
    format!("{head}…（共 {} 字，已截断）", s.chars().count())
}

pub(crate) fn content_texts(c: &Value) -> Vec<(String, Value)> {
    match c {
        Value::String(s) => vec![("text".into(), Value::String(s.clone()))],
        Value::Array(items) => items
            .iter()
            .map(|i| (i.get("type").and_then(Value::as_str).unwrap_or("").to_owned(), i.clone()))
            .collect(),
        _ => vec![],
    }
}

pub(crate) fn str_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| x.get("text").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| str_of(x)))
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// When a file was made: birth time where the system keeps one, else last change.
pub(crate) fn born_ms(p: &Path) -> Option<u64> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.created().or_else(|_| m.modified()).ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64)
}

/// `2026-11-29T10:00:05.123Z` → ms since the epoch (UTC).
pub(crate) fn iso_ms(s: &str) -> Option<u64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let mut ms = 0;
    if s.as_bytes().get(19) == Some(&b'.') {
        let frac: String = s[20..].chars().take_while(char::is_ascii_digit).take(3).collect();
        ms = format!("{frac:0<3}").parse::<i64>().unwrap_or(0);
    }
    let yy = if mo <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let doy = (153 * ((mo + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    u64::try_from((days * 86_400 + h * 3600 + mi * 60 + se) * 1000 + ms).ok()
}

pub(crate) fn files_under(dir: &Path, depth: usize, ext: &str, out: &mut Vec<PathBuf>) {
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

pub(crate) fn first_line_json(p: &Path) -> Option<Value> {
    use std::io::BufRead;
    let f = std::fs::File::open(p).ok()?;
    let line = std::io::BufReader::new(f).lines().next()?.ok()?;
    serde_json::from_str(&line).ok()
}

pub(crate) fn stem(p: &Path) -> Option<String> {
    p.file_stem().and_then(|s| s.to_str()).map(str::to_owned)
}

/// The earliest file made inside the window whose id no other segment has.
pub(crate) fn earliest_born(files: Vec<PathBuf>, (from, to): (u64, u64), claimed: &[String]) -> Option<PathBuf> {
    files
        .into_iter()
        .filter(|p| stem(p).is_none_or(|s| !claimed.contains(&s)))
        .filter_map(|p| Some((born_ms(&p)?, p)))
        .filter(|(t, _)| (from..=to).contains(t))
        .min_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

pub(crate) fn sql_str(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// A read-only SQLite URI for a path (WAL rows included, unlike `immutable`).
pub(crate) fn sqlite_uri(db: &Path) -> String {
    let mut s = String::from("file:");
    for b in db.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s.push_str("?mode=ro");
    s
}

pub(crate) fn sqlite(db: &Path, sql: &str) -> Vec<String> {
    if !db.is_file() {
        return Vec::new();
    }
    let mut cmd = Command::new("sqlite3");
    cmd.args([sqlite_uri(db).as_str(), sql]);
    crate::archive::run_with_timeout(&mut cmd, crate::archive::READ_MS)
        .map(|(_, o)| String::from_utf8_lossy(&o).lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

pub(crate) fn unhex(h: &str) -> Vec<u8> {
    (0..h.len() / 2)
        .filter_map(|i| u8::from_str_radix(h.get(2 * i..2 * i + 2)?, 16).ok())
        .collect()
}
