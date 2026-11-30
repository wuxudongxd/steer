//! Antigravity CLI adapter (`agy`, always routed through PinGate's `~/.local/bin/agy`).

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use steer_status::write_atomic;

use super::{AgentAdapter, AgentSpec, LaunchContext, Turn, clip, earliest_born, files_under, sqlite, stem, unhex};
use crate::steer::Launch;

pub static ADAPTER: Adapter = Adapter;

pub struct Adapter;

const SPEC: AgentSpec = AgentSpec {
    key: "agy",
    program: "antigravity",
    aliases: &[],
    name: "Antigravity",
    letter: "A",
    tone: "working",
    context_window: Some(1_048_576),
    supports_effort: true,
    rules_in_first_message: true,
    append_terminal_fallback: true,
    statusline_mode: "command",
    pin_gate_required: true,
    source_path: ".gemini/antigravity-cli/conversations",
    source_shown: "~/.gemini/antigravity-cli/conversations/",
    source_note: Some("另附终端记录"),
};

impl AgentAdapter for Adapter {
    fn spec(&self) -> &'static AgentSpec {
        &SPEC
    }

    fn build_launch(&self, ctx: &LaunchContext<'_>) -> Result<Launch, String> {
        // Always PinGate's script: the agy on PATH goes to Google directly.
        let pinned = ctx.user_home.join(".local/bin/agy");
        if !pinned.is_file() {
            return Err(format!("{} is missing: Antigravity only runs through PinGate's script", pinned.display()));
        }
        // agy >= 1.5.17 bills custom `--agent` sessions at 4x quota (issue #1890);
        // refuse by default unless explicitly opted in via `agents.agy.allow_custom_agent: true`.
        let allow_custom = ctx.agent_cfg.get("allow_custom_agent").and_then(Value::as_bool) == Some(true);
        if !allow_custom
            && ctx
                .user_args
                .iter()
                .chain(ctx.extra.iter())
                .any(|a| a == "--agent" || a.starts_with("--agent="))
        {
            return Err("agy --agent is blocked by Steer (custom agents consume 4x quota on agy >= 1.5.17; set agents.agy.allow_custom_agent: true in steer.json to override)".into());
        }
        let mut args = Vec::new();
        args.push("--settings".into());
        args.push(json!({ "statusLine": { "type": "command", "command": ctx.status_command } }).to_string());
        if let Some(m) = ctx.model() {
            args.extend(["--model".into(), m.into()]);
        }
        if let Some(e) = ctx.effort() {
            args.extend(["--effort".into(), e.into()]);
        }
        args.extend(ctx.user_args.iter().cloned());
        args.extend(ctx.extra.iter().cloned());
        let mut env = Vec::new();
        match ctx.resume {
            Some(Some(id)) => args.extend(["--conversation".into(), id.into()]),
            Some(None) => args.push("--continue".into()),
            // The rules come first, so the message never starts with "-".
            None => {
                if let Some(m) = ctx.first_message {
                    args.extend(["--prompt-interactive".into(), m.to_owned()]);
                } else {
                    // Blank session: agy lacks --append-system-prompt, so pass
                    // Steer's collaboration rules via the SessionStart hook
                    // (which is a no-op whenever STEER_AGY_RULES is unset).
                    ensure_agy_hook(ctx.user_home, ctx.app_home);
                    env.push(("STEER_AGY_RULES".into(), ctx.rules.into()));
                }
            }
        }
        Ok(Launch { program: pinned.to_string_lossy().into_owned(), args, env })
    }

    fn find_native(&self, home: &Path, seg: &Value, win: (u64, u64), claimed: &[String]) -> Option<(String, PathBuf)> {
        let dir = home.join(".gemini/antigravity-cli/conversations");
        if let Some(id) = seg.get("native").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            return Some((id.to_owned(), dir.join(format!("{id}.db"))));
        }
        let mut files = Vec::new();
        files_under(&dir, 0, "db", &mut files);
        let path = earliest_born(files, win, claimed)?;
        Some((stem(&path)?, path))
    }

    fn read_turns(&self, _id: &str, path: &Path) -> Option<(Vec<Turn>, String)> {
        let mut turns = Vec::new();
        for h in sqlite(path, "select hex(step_payload) from steps order by idx") {
            let text = protobuf_strings(&unhex(h.trim()))
                .into_iter()
                .filter(|s| s.chars().count() > 3)
                .collect::<Vec<_>>()
                .join("\n");
            if !text.trim().is_empty() {
                turns.push(Turn { role: "agent", text: clip(&text, 4000) });
            }
        }
        Some((turns, path.display().to_string()))
    }

    fn is_installed(&self, _cfg: &Value, home: &Path) -> bool {
        home.join(".local/bin/agy").is_file()
    }

    fn missing_reason(&self) -> &'static str {
        ": Antigravity only runs through PinGate's script, ~/.local/bin/agy"
    }
}

/// Ensures `<user_home>/.gemini/config/hooks.json` contains Steer's idempotent
/// `SessionStart` hook entry (`"steer"`), preserving every other hook entry.
/// Best-effort: never fails launch if the file is unreadable or invalid JSON.
pub(crate) fn ensure_agy_hook(user_home: &Path, app_home: &Path) {
    if user_home.as_os_str().is_empty() {
        return;
    }
    let config_dir = user_home.join(".gemini/config");
    let path = config_dir.join("hooks.json");
    let shim = app_home.join("bin/steer");
    let cmd = format!("{} hook agy", crate::steer::shell_quote(&shim.to_string_lossy()));
    let desired = json!({
        "SessionStart": [
            {
                "type": "command",
                "command": cmd,
                "timeout": 5
            }
        ]
    });
    let mut root = match std::fs::read_to_string(&path) {
        Ok(text) if !text.trim().is_empty() => match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(map)) => map,
            _ => return,
        },
        Ok(_) => serde_json::Map::new(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Map::new(),
        Err(_) => return,
    };
    if root.get("steer") == Some(&desired) {
        return;
    }
    root.insert("steer".into(), desired);
    if std::fs::create_dir_all(&config_dir).is_err() {
        return;
    }
    if let Ok(pretty) = serde_json::to_string_pretty(&Value::Object(root)) {
        let _ = write_atomic(&path, format!("{pretty}\n").as_bytes());
    }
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
            0 => match varint(&b[i..]) {
                Some((_, n)) => i += n,
                None => return,
            },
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
                let nested_ok = depth < 12
                    && len > 1
                    && parses(field)
                    && {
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
            0 => match varint(&b[i..]) {
                Some((_, n)) => i += n,
                None => return false,
            },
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
