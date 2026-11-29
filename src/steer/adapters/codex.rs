//! Codex CLI adapter (`codex`).

use serde_json::Value;
use std::path::{Path, PathBuf};

use super::{
    AgentAdapter, AgentSpec, LaunchContext, TOOL_CHARS, Turn, born_ms, clip, files_under, first_line_json, iso_ms, positional, stem, str_of,
    toml_string,
};
use crate::steer::Launch;

pub static ADAPTER: Adapter = Adapter;

pub struct Adapter;

const SPEC: AgentSpec = AgentSpec {
    key: "codex",
    program: "codex",
    aliases: &[],
    name: "Codex",
    letter: "X",
    tone: "done",
    context_window: Some(272_000),
    supports_effort: true,
    rules_in_first_message: false,
    append_terminal_fallback: false,
    statusline_mode: "builtin",
    pin_gate_required: false,
    source_path: ".codex/sessions",
    source_shown: "~/.codex/sessions/",
    source_note: None,
};

impl AgentAdapter for Adapter {
    fn spec(&self) -> &'static AgentSpec {
        &SPEC
    }

    fn build_launch(&self, ctx: &LaunchContext<'_>) -> Result<Launch, String> {
        let mut args = Vec::new();
        match ctx.resume {
            Some(Some(id)) => args.extend(["resume".into(), id.into()]),
            Some(None) => args.extend(["resume".into(), "--last".into()]),
            None => {}
        }
        args.extend([
            "-c".into(),
            "tui.status_line=[\"run-state\",\"model-with-reasoning\",\"context-used\",\"five-hour-limit\",\"weekly-limit\"]".into(),
        ]);
        // Codex's developer instructions, for this session only; a resumed
        // conversation has them already. This replaces (for this run) any
        // developer_instructions the user set in their own Codex config.
        if ctx.is_new() {
            args.extend(["-c".into(), format!("developer_instructions={}", toml_string(ctx.rules))]);
        }
        if let Some(m) = ctx.model() {
            args.extend(["-m".into(), m.into()]);
        }
        if let Some(e) = ctx.effort() {
            args.extend(["-c".into(), format!("model_reasoning_effort={}", toml_string(e))]);
        }
        args.extend(ctx.user_args.iter().cloned());
        args.extend(ctx.extra.iter().cloned());
        positional(&mut args, ctx.task);
        Ok(Launch { program: ctx.program_or("codex"), args, env: Vec::new() })
    }

    fn find_native(&self, home: &Path, seg: &Value, win: (u64, u64), claimed: &[String]) -> Option<(String, PathBuf)> {
        let cwd = seg.get("cwd").and_then(Value::as_str).unwrap_or("");
        let native = seg.get("native").and_then(Value::as_str).filter(|s| !s.is_empty());
        let mut files = Vec::new();
        files_under(&home.join(".codex/sessions"), 4, "jsonl", &mut files);
        if let Some(id) = native {
            // The id is enough to resume; the file is for reading it.
            let path = files.into_iter().find(|p| stem(p).is_some_and(|s| s.ends_with(id))).unwrap_or_default();
            return Some((id.to_owned(), path));
        }
        let (from, to) = win;
        let (_, meta, path) = files
            .into_iter()
            .filter_map(|p| {
                let meta = first_line_json(&p)?;
                (meta.pointer("/payload/cwd").and_then(Value::as_str) == Some(cwd)).then_some(())?;
                let id = meta.pointer("/payload/id").and_then(Value::as_str).map(str::to_owned).or_else(|| stem(&p))?;
                (!claimed.iter().any(|c| id.ends_with(c.as_str()))).then_some(())?;
                let t = meta.pointer("/payload/timestamp").and_then(Value::as_str).and_then(iso_ms).or_else(|| born_ms(&p))?;
                (from..=to).contains(&t).then_some((t, meta, p))
            })
            .min_by_key(|(t, _, _)| *t)?;
        // rollout-<time>-<uuid>.jsonl, and the meta line names it too.
        let id = meta
            .pointer("/payload/id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| stem(&path).and_then(|s| s.get(s.len().saturating_sub(36)..).map(str::to_owned)))?;
        Some((id, path))
    }

    fn read_turns(&self, _id: &str, path: &Path) -> Option<(Vec<Turn>, String)> {
        let text = std::fs::read_to_string(path).ok()?;
        Some((codex_turns(&text), path.display().to_string()))
    }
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
                let s = p
                    .get("content")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|c| c.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n"))
                    .unwrap_or_default();
                // Codex puts its environment and AGENTS.md in user-role messages.
                if s.trim().is_empty()
                    || s.starts_with("<environment_context>")
                    || s.starts_with("# AGENTS.md")
                    || s.starts_with("<user_instructions>")
                {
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
                out.push(Turn {
                    role: "result",
                    text: clip(&str_of(p.get("output").unwrap_or(&Value::Null)), TOOL_CHARS),
                });
            }
            _ => {}
        }
    }
    out
}
