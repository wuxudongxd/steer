//! Factory droid CLI adapter (`droid`).

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use steer_status::{private_dir, write_atomic, write_atomic_mode};

use super::{AgentAdapter, AgentSpec, LaunchContext, TOOL_CHARS, Turn, clip, content_texts, earliest_born, files_under, folder_key, positional, stem, str_of};
use crate::steer::Launch;

pub static ADAPTER: Adapter = Adapter;

pub struct Adapter;

const SPEC: AgentSpec = AgentSpec {
    key: "droid",
    program: "droid",
    aliases: &["factory-droid"],
    name: "droid",
    letter: "D",
    tone: "accent",
    context_window: None,
    supports_effort: true,
    rules_in_first_message: false,
    append_terminal_fallback: false,
    statusline_mode: "command",
    pin_gate_required: false,
    source_path: ".factory/sessions",
    source_shown: "~/.factory/sessions/",
    source_note: None,
};

impl AgentAdapter for Adapter {
    fn spec(&self) -> &'static AgentSpec {
        &SPEC
    }

    fn build_launch(&self, ctx: &LaunchContext<'_>) -> Result<Launch, String> {
        let mut args = Vec::new();
        let mut env = Vec::new();
        // droid takes no model or effort flags: they go in the settings
        // file it merges for this run only, as its session defaults.
        let mut settings = json!({ "statusLine": { "command": ctx.status_command, "padding": 0 } });
        let mut defaults = serde_json::Map::new();
        if let Some(m) = ctx.model() {
            defaults.insert("model".into(), m.into());
        }
        if let Some(e) = ctx.effort() {
            defaults.insert("reasoningEffort".into(), e.into());
        }
        if !defaults.is_empty() {
            settings["sessionDefaultSettings"] = defaults.into();
        }
        let file = ctx.app_home.join("run/droid-statusline.json");
        private_dir(&ctx.app_home.join("run"));
        // Shared by every droid session: a rename, so one starting meanwhile never reads half of it.
        write_atomic(&file, settings.to_string().as_bytes()).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
        args.extend(["--settings".into(), file.to_string_lossy().into_owned()]);
        // droid polls `gh pr view` and `pmset -g systemstate` every 60 s,
        // with no setting to stop it: two small scripts first on this
        // session's PATH answer those exact calls (agents.droid.quiet_polls,
        // on unless false).
        if cfg!(unix) && ctx.agent_cfg.get("quiet_polls").and_then(Value::as_bool) != Some(false) {
            let dir = droid_bin(ctx.app_home)?;
            let clean_path = std::env::var_os("PATH").map(|p| crate::env_policy::filter_path(&p));
            env.push(("PATH".into(), path_with_first(&dir, clean_path)));
        }
        args.extend(["--append-system-prompt".into(), ctx.rules.to_owned()]);
        match ctx.resume {
            Some(Some(id)) => args.extend(["--resume".into(), id.into()]),
            Some(None) => args.extend(["--resume".into(), "--last".into()]),
            None => {}
        }
        args.extend(ctx.user_args.iter().cloned());
        args.extend(ctx.extra.iter().cloned());
        positional(&mut args, ctx.task);
        Ok(Launch { program: ctx.program_or("droid"), args, env })
    }

    fn find_native(&self, home: &Path, seg: &Value, win: (u64, u64), claimed: &[String]) -> Option<(String, PathBuf)> {
        let cwd = seg.get("cwd").and_then(Value::as_str).unwrap_or("");
        let dir = home.join(".factory/sessions").join(folder_key(cwd));
        if let Some(id) = seg.get("native").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            return Some((id.to_owned(), dir.join(format!("{id}.jsonl"))));
        }
        let mut files = Vec::new();
        files_under(&dir, 0, "jsonl", &mut files);
        let path = earliest_born(files, win, claimed)?;
        Some((stem(&path)?, path))
    }

    fn read_turns(&self, _id: &str, path: &Path) -> Option<(Vec<Turn>, String)> {
        let text = std::fs::read_to_string(path).ok()?;
        Some((droid_turns(&text), path.display().to_string()))
    }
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
                ("assistant", "text") => out.push(Turn {
                    role: "agent",
                    text: item.get("text").map(str_of).unwrap_or_default(),
                }),
                ("assistant", "tool_use") => out.push(Turn {
                    role: "tool",
                    text: format!(
                        "{} {}",
                        item.get("name").and_then(Value::as_str).unwrap_or("tool"),
                        clip(&item.get("input").map(Value::to_string).unwrap_or_default(), 600)
                    ),
                }),
                ("user", "tool_result") => out.push(Turn {
                    role: "result",
                    text: clip(&str_of(item.get("content").unwrap_or(&Value::Null)), TOOL_CHARS),
                }),
                _ => {}
            }
        }
    }
    out
}

/// Removes the folder the script runs from (`${0%/*}`: the PATH entry it was
/// found through, every time it is there) from PATH and runs the real program
/// of that name, with the same arguments. No other process is started; with
/// no real program it fails as a shell does (127).
pub(crate) const PASS_ON: &str = r#"here=${0%/*}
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
pub(crate) const DROID_GH: &str = r#"#!/bin/sh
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
pub(crate) const DROID_PMSET: &str = r#"#!/bin/sh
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
pub(crate) fn droid_bin(home: &Path) -> Result<PathBuf, String> {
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
