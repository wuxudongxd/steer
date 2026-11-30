//! Lightweight workspace-scoped shared context board (`steer context`).
//!
//! Zero global hooks: agents read/write entries through the `steer context` CLI
//! (taught by `steer rules`), and `handoff` / `review` automatically include
//! the current workspace's entries in their generated Briefs.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextEntry {
    pub key: String,
    pub value: String,
    pub author: String,
    pub updated_at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextBoard {
    pub workspace: String,
    pub entries: Vec<ContextEntry>,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Resolves the workspace scope root: git toplevel if inside a repo, else the
/// canonicalized (or raw) directory path.
pub fn workspace_root(cwd: &Path) -> PathBuf {
    let git = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let root = git.unwrap_or_else(|| cwd.to_path_buf());
    root.canonicalize().unwrap_or(root)
}

/// Deterministic short hash of the workspace root for the context file name.
fn scope_id(root: &Path) -> String {
    let hash = crate::update::sha256(root.to_string_lossy().as_bytes());
    hash.chars().take(16).collect()
}

/// Path to the workspace's context board JSON under `<app_dir>/context/`.
pub fn board_path(app_dir: &Path, cwd: &Path) -> (PathBuf, PathBuf) {
    let root = workspace_root(cwd);
    let path = app_dir.join("context").join(format!("{}.json", scope_id(&root)));
    (root, path)
}

pub fn load(app_dir: &Path, cwd: &Path) -> ContextBoard {
    let (root, path) = board_path(app_dir, cwd);
    let mut board = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<ContextBoard>(&s).ok())
        .unwrap_or_default();
    if board.workspace.is_empty() {
        board.workspace = root.to_string_lossy().into_owned();
    }
    board
}

pub fn save(app_dir: &Path, cwd: &Path, board: &ContextBoard) -> std::io::Result<PathBuf> {
    let (_, path) = board_path(app_dir, cwd);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(board).unwrap_or_else(|_| "{}".into()) + "\n";
    crate::persist::write_atomic(&path, text.as_bytes())?;
    Ok(path)
}

pub fn set_entry(app_dir: &Path, cwd: &Path, key: &str, value: &str, author: &str) -> Result<ContextBoard, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("context key cannot be empty".into());
    }
    let mut board = load(app_dir, cwd);
    let ts = now_secs();
    if let Some(existing) = board.entries.iter_mut().find(|e| e.key == key) {
        existing.value = value.to_owned();
        existing.author = author.to_owned();
        existing.updated_at = ts;
    } else {
        board.entries.push(ContextEntry {
            key: key.to_owned(),
            value: value.to_owned(),
            author: author.to_owned(),
            updated_at: ts,
        });
    }
    save(app_dir, cwd, &board).map_err(|e| format!("cannot save context board: {e}"))?;
    Ok(board)
}

pub fn remove_entry(app_dir: &Path, cwd: &Path, key: &str) -> Result<bool, String> {
    let mut board = load(app_dir, cwd);
    let before = board.entries.len();
    board.entries.retain(|e| e.key != key);
    let removed = board.entries.len() != before;
    if removed {
        save(app_dir, cwd, &board).map_err(|e| format!("cannot save context board: {e}"))?;
    }
    Ok(removed)
}

pub fn clear_entries(app_dir: &Path, cwd: &Path) -> Result<(), String> {
    let mut board = load(app_dir, cwd);
    board.entries.clear();
    save(app_dir, cwd, &board).map_err(|e| format!("cannot save context board: {e}"))?;
    Ok(())
}

/// Renders the workspace's shared context board as concise Markdown for Briefs.
pub fn render_markdown(app_dir: &Path, cwd: &Path) -> Option<String> {
    let board = load(app_dir, cwd);
    if board.entries.is_empty() {
        return None;
    }
    let mut out = String::new();
    for e in &board.entries {
        out.push_str(&format!("- **{}** (`{}`): {}\n", e.key, e.author, e.value));
    }
    Some(out.trim_end().to_owned())
}

/// `steer context <ls|get|set|rm|clear|path> [options]`
pub fn cli(args: &[String]) -> i32 {
    let app_dir = crate::mods::app_dir();
    cli_in(&app_dir, args)
}

fn take_opt(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
}

fn positional_args(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cwd" | "--author" => i += 2,
            "--json" => i += 1,
            _ => {
                out.push(args[i].clone());
                i += 1;
            }
        }
    }
    out
}

pub fn cli_in(app_dir: &Path, args: &[String]) -> i32 {
    let as_json = args.iter().any(|a| a == "--json");
    let cwd = take_opt(args, "--cwd")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let author = take_opt(args, "--author")
        .or_else(super::me)
        .unwrap_or_else(|| "user".into());
    let pos = positional_args(args);
    let sub = pos.first().map(String::as_str).unwrap_or("ls");

    match sub {
        "ls" | "list" => {
            let board = load(app_dir, &cwd);
            if as_json {
                let (_, path) = board_path(app_dir, &cwd);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "workspace": board.workspace,
                        "path": path.to_string_lossy(),
                        "entries": board.entries,
                    }))
                    .unwrap_or_else(|_| "{}".into())
                );
            } else if board.entries.is_empty() {
                println!("(共享上下文板为空 — 用 `steer context set <key> <value>` 记录契约或结论)");
            } else {
                for e in &board.entries {
                    println!("{} [{}]: {}", e.key, e.author, e.value);
                }
            }
            0
        }
        "get" => {
            let Some(key) = pos.get(1) else {
                eprintln!("usage: steer context get <key> [--cwd DIR] [--json]");
                return 2;
            };
            let board = load(app_dir, &cwd);
            let Some(entry) = board.entries.into_iter().find(|e| e.key == *key) else {
                if as_json {
                    println!("null");
                } else {
                    eprintln!("steer context: key {key:?} not found");
                }
                return 1;
            };
            if as_json {
                println!("{}", serde_json::to_string_pretty(&entry).unwrap_or_else(|_| "{}".into()));
            } else {
                println!("{}", entry.value);
            }
            0
        }
        "set" => {
            let (Some(key), true) = (pos.get(1), pos.len() >= 3) else {
                eprintln!("usage: steer context set <key> <value...> [--cwd DIR] [--author ID]");
                return 2;
            };
            let value = pos[2..].join(" ");
            match set_entry(app_dir, &cwd, key, &value, &author) {
                Ok(board) => {
                    if as_json {
                        println!("{}", serde_json::to_string_pretty(&board).unwrap_or_else(|_| "{}".into()));
                    } else {
                        println!("ok: {} ({} entries)", key, board.entries.len());
                    }
                    0
                }
                Err(e) => {
                    eprintln!("steer context: {e}");
                    1
                }
            }
        }
        "rm" | "del" | "delete" => {
            let Some(key) = pos.get(1) else {
                eprintln!("usage: steer context rm <key> [--cwd DIR]");
                return 2;
            };
            match remove_entry(app_dir, &cwd, key) {
                Ok(true) => {
                    if as_json {
                        println!("{}", json!({"removed": key}));
                    } else {
                        println!("removed: {key}");
                    }
                    0
                }
                Ok(false) => {
                    eprintln!("steer context: key {key:?} not found");
                    1
                }
                Err(e) => {
                    eprintln!("steer context: {e}");
                    1
                }
            }
        }
        "clear" => match clear_entries(app_dir, &cwd) {
            Ok(()) => {
                if as_json {
                    println!("{}", Value::from(true));
                } else {
                    println!("cleared");
                }
                0
            }
            Err(e) => {
                eprintln!("steer context: {e}");
                1
            }
        },
        "path" => {
            let (_, path) = board_path(app_dir, &cwd);
            println!("{}", path.display());
            0
        }
        "-h" | "--help" | "help" => {
            println!("usage: steer context <ls|get|set|rm|clear|path> [args] [--cwd DIR] [--json]");
            0
        }
        other => {
            eprintln!("steer context: unknown subcommand {other:?}\nusage: steer context <ls|get|set|rm|clear|path>");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("steer-ctx-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn set_get_rm_and_render_markdown() {
        let app = scratch("app");
        let work = scratch("work");
        assert!(render_markdown(&app, &work).is_none());

        set_entry(&app, &work, "api_contract", "POST /v1/jobs returns {id}", "t1x").unwrap();
        set_entry(&app, &work, "env_boundary", "use env_policy::hc_command", "t21").unwrap();
        // Update existing key in place.
        let b = set_entry(&app, &work, "api_contract", "POST /v2/jobs returns {id, status}", "t1x").unwrap();
        assert_eq!(b.entries.len(), 2);
        assert_eq!(b.entries[0].value, "POST /v2/jobs returns {id, status}");

        let md = render_markdown(&app, &work).unwrap();
        assert!(md.contains("**api_contract** (`t1x`)"));
        assert!(md.contains("**env_boundary** (`t21`)"));

        assert!(remove_entry(&app, &work, "api_contract").unwrap());
        assert!(!remove_entry(&app, &work, "api_contract").unwrap());
        assert_eq!(load(&app, &work).entries.len(), 1);

        clear_entries(&app, &work).unwrap();
        assert!(load(&app, &work).entries.is_empty());

        let _ = std::fs::remove_dir_all(&app);
        let _ = std::fs::remove_dir_all(&work);
    }
}
