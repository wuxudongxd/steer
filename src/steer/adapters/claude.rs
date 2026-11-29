//! Claude Code CLI adapter (`claude`).

use serde_json::{Value, json};
use std::path::{Path, PathBuf};

use super::{AgentAdapter, AgentSpec, LaunchContext, TOOL_CHARS, Turn, clip, content_texts, folder_key, positional, str_of};
use crate::steer::Launch;

pub static ADAPTER: Adapter = Adapter;

pub struct Adapter;

const SPEC: AgentSpec = AgentSpec {
    key: "claude",
    program: "claude",
    aliases: &["claude-code"],
    name: "Claude Code",
    letter: "C",
    tone: "blocked",
    context_window: Some(1_000_000),
    supports_effort: true,
    rules_in_first_message: false,
    append_terminal_fallback: false,
    statusline_mode: "command",
    pin_gate_required: false,
    source_path: ".claude/projects",
    source_shown: "~/.claude/projects/",
    source_note: None,
};

impl AgentAdapter for Adapter {
    fn spec(&self) -> &'static AgentSpec {
        &SPEC
    }

    fn generates_session_id(&self) -> bool {
        true
    }

    fn build_launch(&self, ctx: &LaunchContext<'_>) -> Result<Launch, String> {
        let mut args = Vec::new();
        args.push("--settings".into());
        args.push(json!({ "statusLine": { "type": "command", "command": ctx.status_command, "padding": 0 } }).to_string());
        args.extend(["--append-system-prompt".into(), ctx.rules.to_owned()]);
        match ctx.resume {
            Some(Some(id)) => args.extend(["--resume".into(), id.into()]),
            Some(None) => args.push("--continue".into()),
            None => {
                if let Some(id) = ctx.session {
                    args.extend(["--session-id".into(), id.into()]);
                }
            }
        }
        if let Some(m) = ctx.model() {
            args.extend(["--model".into(), m.into()]);
        }
        if let Some(e) = ctx.effort() {
            args.extend(["--effort".into(), e.into()]);
        }
        args.extend(ctx.user_args.iter().cloned());
        args.extend(ctx.extra.iter().cloned());
        positional(&mut args, ctx.task);
        Ok(Launch { program: ctx.program_or("claude"), args, env: Vec::new() })
    }

    fn find_native(&self, home: &Path, seg: &Value, _win: (u64, u64), _claimed: &[String]) -> Option<(String, PathBuf)> {
        let id = seg.get("native").and_then(Value::as_str).filter(|s| !s.is_empty())?;
        let cwd = seg.get("cwd").and_then(Value::as_str).unwrap_or("");
        let path = seg
            .get("transcript")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".claude/projects").join(folder_key(cwd)).join(format!("{id}.jsonl")));
        Some((id.to_owned(), path))
    }

    fn read_turns(&self, _id: &str, path: &Path) -> Option<(Vec<Turn>, String)> {
        let text = std::fs::read_to_string(path).ok()?;
        Some((claude_turns(&text), path.display().to_string()))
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
                ("user", "tool_result") => out.push(Turn {
                    role: "result",
                    text: clip(&str_of(item.get("content").unwrap_or(&Value::Null)), TOOL_CHARS),
                }),
                ("assistant", "text") => out.push(Turn {
                    role: "agent",
                    text: item.get("text").map(str_of).unwrap_or_default(),
                }),
                ("assistant", "tool_use") => {
                    let name = item.get("name").and_then(Value::as_str).unwrap_or("tool");
                    out.push(Turn {
                        role: "tool",
                        text: format!("{name} {}", clip(&item.get("input").map(Value::to_string).unwrap_or_default(), 600)),
                    });
                }
                _ => {}
            }
        }
    }
    out
}
