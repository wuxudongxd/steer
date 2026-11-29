//! Devin CLI adapter (`devin`).

use serde_json::Value;
use std::path::{Path, PathBuf};

use super::{AgentAdapter, AgentSpec, LaunchContext, TOOL_CHARS, Turn, clip, positional, sql_str, sqlite, str_of, unhex};
use crate::steer::Launch;

pub static ADAPTER: Adapter = Adapter;

pub struct Adapter;

const SPEC: AgentSpec = AgentSpec {
    key: "devin",
    program: "devin",
    aliases: &[],
    name: "Devin",
    letter: "V",
    tone: "foreground",
    context_window: None,
    supports_effort: false,
    rules_in_first_message: true,
    append_terminal_fallback: false,
    statusline_mode: "none",
    pin_gate_required: false,
    source_path: ".local/share/devin/cli/sessions.db",
    source_shown: "~/.local/share/devin/cli/sessions.db",
    source_note: None,
};

impl AgentAdapter for Adapter {
    fn spec(&self) -> &'static AgentSpec {
        &SPEC
    }

    fn build_launch(&self, ctx: &LaunchContext<'_>) -> Result<Launch, String> {
        let mut args = Vec::new();
        match ctx.resume {
            Some(Some(id)) => args.extend(["--resume".into(), id.into()]),
            Some(None) => args.push("--continue".into()),
            None => {}
        }
        // Devin has a model flag but no effort one. On a resume the model
        // flag would switch the conversation's own model: only new ones.
        if ctx.is_new()
            && let Some(m) = ctx.model()
        {
            args.extend(["--model".into(), m.into()]);
        }
        args.extend(ctx.user_args.iter().cloned());
        args.extend(ctx.extra.iter().cloned());
        positional(&mut args, ctx.first_message);
        Ok(Launch { program: ctx.program_or("devin"), args, env: Vec::new() })
    }

    fn find_native(&self, home: &Path, seg: &Value, win: (u64, u64), claimed: &[String]) -> Option<(String, PathBuf)> {
        let cwd = seg.get("cwd").and_then(Value::as_str).unwrap_or("");
        let db = home.join(".local/share/devin/cli/sessions.db");
        if let Some(id) = seg.get("native").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            return Some((id.to_owned(), db));
        }
        let (from, to) = win;
        let taken = if claimed.is_empty() {
            String::new()
        } else {
            format!(" and id not in ({})", claimed.iter().map(|c| sql_str(c)).collect::<Vec<_>>().join(", "))
        };
        let sql = format!(
            "select id from sessions where working_directory = {} and created_at * 1000 >= {from} and created_at * 1000 <= {to}{taken} order by created_at asc limit 1",
            sql_str(cwd)
        );
        let id = sqlite(&db, &sql).into_iter().next().filter(|s| !s.trim().is_empty())?;
        Some((id.trim().to_owned(), db))
    }

    fn read_turns(&self, id: &str, path: &Path) -> Option<(Vec<Turn>, String)> {
        let rows = sqlite(path, &format!("select hex(chat_message) from message_nodes where session_id = {} order by row_id", sql_str(id)));
        Some((devin_turns(&devin_rows(&rows)), format!("{} · {id}", path.display())))
    }
}

/// Devin's rows, read as `hex(chat_message)` so a message with line breaks stays whole.
pub(crate) fn devin_rows(hex: &[String]) -> Vec<String> {
    hex.iter().map(|h| String::from_utf8_lossy(&unhex(h.trim())).into_owned()).collect()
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
                    out.push(Turn {
                        role: "tool",
                        text: format!(
                            "{} {}",
                            f.get("name").and_then(Value::as_str).unwrap_or("tool"),
                            clip(&f.get("arguments").map(str_of).unwrap_or_default(), 600)
                        ),
                    });
                }
            }
            "tool" => out.push(Turn { role: "result", text: clip(&content, TOOL_CHARS) }),
            _ => {}
        }
    }
    out
}
