//! Process environment boundaries for Steer.
//!
//! Steer crosses two fundamentally different process boundaries:
//! 1. **Long-lived daemon (`herdr-core` / `hc`)**: must start from a clean
//!    allowlisted base environment so host/runner pollution (e.g. launching
//!    Steer from Codex, Claude Code, or a non-interactive CI shell with
//!    `NO_COLOR=1`, `TERM=dumb`, `CODEX_*`, or temporary `PATH` shims) cannot
//!    poison every terminal for the entire lifetime of the daemon.
//! 2. **Interactive agent launch (`steer run <agent>`)**: inherits the user's
//!    shell environment (so ad-hoc proxies, 3P provider vars, and custom exports
//!    keep working), strips host-runner nesting markers and interactive color
//!    suppression, and finally applies explicit `agents.<name>.env` overrides.

use base64::Engine as _;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// Cached clean PATH fetched from a minimal-env login shell when the current
/// process environment shows host-runner contamination.
static CLEAN_LOGIN_PATH: OnceLock<Option<OsString>> = OnceLock::new();

/// Last observed environment health of the connected `herdr-core` daemon.
static DAEMON_HEALTH: Mutex<Option<DaemonEnvHealth>> = Mutex::new(None);

/// Summary of whether the currently running `herdr-core` daemon has inherited
/// contaminating environment variables from an earlier dirty launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaemonEnvHealth {
    pub dirty: bool,
    pub issues: Vec<String>,
}

/// Pure, testable transformation plan for `steer run <agent>`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentEnvPlan {
    pub remove: Vec<OsString>,
    pub set: Vec<(OsString, OsString)>,
}

/// Claude Code nested-session markers that must be stripped when launching a
/// fresh Steer session, while preserving 3P / Bedrock / Vertex / Foundry /
/// tuning variables (`CLAUDE_CODE_USE_*`, `CLAUDE_CODE_MAX_*`, `ANTHROPIC_*`).
pub(crate) fn is_nested_claude_env(k: &str) -> bool {
    matches!(
        k,
        "CLAUDECODE" | "CLAUDE_CODE_ENTRYPOINT" | "CLAUDE_CODE_SSE_PORT" | "CLAUDE_CODE_SESSION_ID"
    )
}

/// Host/runner runtime markers injected by coding-agent hosts (Codex, Claude
/// Code, Antigravity) that belong to the parent call and must never leak into
/// child sessions or the long-lived core daemon.
pub(crate) fn is_host_runner_var(k: &str) -> bool {
    if is_nested_claude_env(k) {
        return true;
    }
    if matches!(
        k,
        "CODEX_CI"
            | "CODEX_SHELL"
            | "CODEX_THREAD_ID"
            | "CODEX_SESSION_ID"
            | "CODEX_TOOL_CALL_ID"
            | "CODEX_MCP_NODE_PATH"
            | "CODEX_TECTONIC_PATH"
            | "CODEX_PERMISSION_PROFILE"
            | "CODEX_INTERNAL_ORIGINATOR_OVERRIDE"
            | "CODEX_TASK_WORKSPACE_VERIFYING_IDENTITY"
            | "CODEX_VERSION"
            | "BROWSER_USE_ACCESS_PIPE_PATH"
            | "ANTIGRAVITY_SOURCE_METADATA"
            | "STEER_AGY_RULES"
    ) {
        return true;
    }
    k.starts_with("CODEX_APP_")
        || k.starts_with("CODEX_SAGE_")
        || k.starts_with("CODEX_APPLY_PATCH_")
}

/// Non-interactive color/terminal suppression variables imposed by headless
/// tool runners that break TUI rendering inside a real truecolor PTY.
pub(crate) fn is_color_suppression_var(k: &str, v: &str) -> bool {
    match k {
        "NO_COLOR" => true,
        "CLICOLOR" | "CLICOLOR_FORCE" => v == "0",
        "TERM" => v.eq_ignore_ascii_case("dumb"),
        "COLORTERM" => v.is_empty(),
        _ => false,
    }
}

/// Whether a `PATH` entry is an ephemeral host-runner runtime shim directory
/// that should not be baked into a long-lived daemon or child agent `PATH`.
pub(crate) fn is_dirty_path_entry(path: &Path) -> bool {
    let norm = path.to_string_lossy().replace('\\', "/");
    let lower = norm.to_ascii_lowercase();
    lower.contains("/.codex/tmp/")
        || lower.contains("/.cache/codex-runtimes/")
        || lower.ends_with("/codex-path")
        || lower.contains("/codex-path/")
        || lower.contains("/codex-arg0")
        || lower.contains("/applications/chatgpt.app/contents/")
        || lower.contains("/applications/codex.app/contents/")
        || lower.contains("/com.apple.security.cryptexd/codex.")
        || lower.starts_with("/tmp/codex-")
}

/// Returns `true` when the ambient environment shows signs of being launched
/// from a coding-agent host or headless tool runner.
pub(crate) fn has_host_contamination(vars: &[(OsString, OsString)]) -> bool {
    vars.iter().any(|(k, v)| {
        let ks = k.to_string_lossy();
        let vs = v.to_string_lossy();
        is_host_runner_var(&ks)
            || ks == "NO_COLOR"
            || (ks == "TERM" && vs.eq_ignore_ascii_case("dumb"))
            || (ks.eq_ignore_ascii_case("PATH") && std::env::split_paths(v).any(|p| is_dirty_path_entry(&p)))
    })
}

/// Allowlist of variables safe and necessary to pass when launching `hc` /
/// auto-starting the long-lived `herdr-core` daemon.
pub(crate) fn is_daemon_allowed_var(k: &str) -> bool {
    // Steer / herdr-core control, isolation, and test variables.
    if k.starts_with("HC_") || k.starts_with("STEER_") || k.starts_with("HERDR_") {
        return true;
    }
    // Locale & XDG directories.
    if k.starts_with("LC_") || k.starts_with("XDG_") {
        return true;
    }
    // Common cross-platform base + TLS/certs + proxies.
    if matches!(
        k,
        "HOME"
            | "USER"
            | "LOGNAME"
            | "SHELL"
            | "TMPDIR"
            | "LANG"
            | "TZ"
            | "SSH_AUTH_SOCK"
            | "SSL_CERT_FILE"
            | "SSL_CERT_DIR"
            | "NODE_EXTRA_CA_CERTS"
            | "ROOT_CA_PATH"
            | "CERT_PATH_BY_USER"
            | "CERT_HOST_PATH"
            | "HTTP_PROXY"
            | "HTTPS_PROXY"
            | "ALL_PROXY"
            | "NO_PROXY"
            | "http_proxy"
            | "https_proxy"
            | "all_proxy"
            | "no_proxy"
            // macOS text encoding.
            | "__CF_USER_TEXT_ENCODING"
            // Linux desktop/clipboard/browser integration.
            | "DISPLAY"
            | "WAYLAND_DISPLAY"
            | "DBUS_SESSION_BUS_ADDRESS"
            | "XAUTHORITY"
    ) {
        return true;
    }
    // Windows system & user profile variables (case-insensitive).
    is_windows_base_var(k)
}

fn is_windows_base_var(k: &str) -> bool {
    let upper = k.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "SYSTEMROOT"
            | "WINDIR"
            | "COMSPEC"
            | "PATHEXT"
            | "USERPROFILE"
            | "HOMEDRIVE"
            | "HOMEPATH"
            | "APPDATA"
            | "LOCALAPPDATA"
            | "TEMP"
            | "TMP"
            | "PROGRAMDATA"
            | "PROGRAMFILES"
            | "PROGRAMFILES(X86)"
            | "SYSTEMDRIVE"
    )
}

/// Filters dirty host-runner entries out of a `PATH` value while preserving
/// order. Returns the original `PATH` untouched when no dirty entries exist.
pub(crate) fn filter_path(path: &OsStr) -> OsString {
    if !std::env::split_paths(path).any(|d| is_dirty_path_entry(&d)) {
        return path.to_os_string();
    }
    let mut seen = HashSet::new();
    let dirs: Vec<PathBuf> = std::env::split_paths(path)
        .filter(|d| !is_dirty_path_entry(d))
        .filter(|d| seen.insert(d.clone()))
        .collect();
    std::env::join_paths(dirs).unwrap_or_else(|_| path.to_os_string())
}

/// Builds the clean allowlisted environment for spawning `hc` / `herdr-core`.
pub(crate) fn build_daemon_env_from(
    vars: &[(OsString, OsString)],
    clean_login_path: Option<&OsStr>,
    usual: &[PathBuf],
    core_bin: &Path,
) -> BTreeMap<OsString, OsString> {
    let mut env = BTreeMap::new();
    let mut current_path: Option<OsString> = None;
    let mut path_key = OsString::from("PATH");
    for (k, v) in vars {
        let ks = k.to_string_lossy();
        if ks.eq_ignore_ascii_case("PATH") {
            path_key = k.clone();
            current_path = Some(v.clone());
            continue;
        }
        if is_daemon_allowed_var(&ks) {
            env.insert(k.clone(), v.clone());
        }
    }
    let filtered_current = current_path.as_deref().map(filter_path).unwrap_or_default();
    let base_path = if let Some(login) = clean_login_path {
        let filtered_login = filter_path(login);
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&filtered_login).collect();
        dirs.extend_from_slice(usual);
        dirs.extend(std::env::split_paths(&filtered_current));
        let mut seen = HashSet::new();
        dirs.retain(|d| !is_dirty_path_entry(d) && seen.insert(d.clone()));
        std::env::join_paths(dirs).unwrap_or(filtered_current)
    } else {
        filtered_current
    };
    let final_path = crate::core_bin::path_for_core(&base_path, core_bin, &crate::core_bin::hc_names())
        .unwrap_or(base_path);
    if !final_path.is_empty() {
        env.insert(path_key, final_path);
    }
    env
}

/// Computes the clean daemon environment for the current process and `core_bin`.
pub(crate) fn daemon_env_for(core_bin: &Path) -> BTreeMap<OsString, OsString> {
    let vars: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let clean_login = if has_host_contamination(&vars) {
        CLEAN_LOGIN_PATH
            .get_or_init(crate::core_bin::login_shell_path_clean)
            .as_deref()
    } else {
        None
    };
    let usual = crate::core_bin::usual_dirs(&crate::mods::home());
    build_daemon_env_from(&vars, clean_login, &usual, core_bin)
}

/// Same as [`daemon_env_for`], formatted as UTF-8 strings for JSON-RPC
/// `server.restart { environment }`.
pub(crate) fn daemon_env_strings() -> BTreeMap<String, String> {
    daemon_env_for(&crate::core_bin::path())
        .into_iter()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect()
}

fn apply_daemon_env(cmd: &mut Command, bin: &Path) {
    cmd.env_clear();
    cmd.envs(daemon_env_for(bin));
}

/// Command builder for running `herdr-core` (`hc`) with the clean allowlisted
/// daemon environment.
pub(crate) fn hc_command() -> Command {
    hc_command_for(&crate::core_bin::path())
}

/// Like [`hc_command`], targeting an explicit `herdr-core` binary path.
pub(crate) fn hc_command_for(bin: &Path) -> Command {
    let mut cmd = crate::spawn::command(bin);
    apply_daemon_env(&mut cmd, bin);
    cmd
}

/// Detached command builder for running `herdr-core` (`hc`) from mods or
/// background probes with the clean allowlisted daemon environment.
pub(crate) fn hc_detached_command() -> Command {
    let bin = crate::core_bin::path();
    let mut cmd = crate::spawn::detached_command(&bin);
    apply_daemon_env(&mut cmd, &bin);
    cmd
}

/// Computes which variables `steer run <agent>` should strip or override from
/// its inherited environment before applying adapter env and user `agents.<x>.env`.
pub(crate) fn agent_env_plan(vars: &[(OsString, OsString)], interactive: bool) -> AgentEnvPlan {
    let mut plan = AgentEnvPlan::default();
    let has_runner = vars
        .iter()
        .any(|(k, _)| is_host_runner_var(&k.to_string_lossy()));

    for (k, v) in vars {
        let ks = k.to_string_lossy();
        let vs = v.to_string_lossy();
        if is_host_runner_var(&ks) {
            plan.remove.push(k.clone());
            continue;
        }
        // Only strip generic `CI` when host-runner markers are also present,
        // so explicit `CI=true steer run ...` keeps working.
        if ks == "CI" && has_runner {
            plan.remove.push(k.clone());
            continue;
        }
        if interactive && is_color_suppression_var(&ks, &vs) {
            if ks == "TERM" {
                plan.set.push((k.clone(), OsString::from("xterm-256color")));
            } else {
                plan.remove.push(k.clone());
            }
            continue;
        }
        if ks.eq_ignore_ascii_case("PATH") && std::env::split_paths(v).any(|p| is_dirty_path_entry(&p)) {
            let cleaned = filter_path(v);
            if !cleaned.is_empty() {
                plan.set.push((k.clone(), cleaned));
            }
        }
    }
    plan
}

/// Applies the Defense-3 sanitization plan to an agent launch command.
/// Call this BEFORE applying adapter env and explicit `agents.<name>.env` so
/// user configuration always wins.
pub(crate) fn sanitize_for_agent(cmd: &mut Command, interactive: bool) {
    let vars: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let plan = agent_env_plan(&vars, interactive);
    for k in plan.remove {
        cmd.env_remove(k);
    }
    for (k, v) in plan.set {
        cmd.env(k, v);
    }
}

/// Parses probe output (`KEY=VALUE` lines) from `machine.exec` into a
/// [`DaemonEnvHealth`] report.
pub(crate) fn diagnose_daemon_probe(stdout: &str) -> DaemonEnvHealth {
    let mut issues = Vec::new();
    for line in stdout.lines() {
        let Some((k, raw)) = line.split_once('=') else { continue };
        let k = k.trim();
        let v = raw.trim();
        if v == "<unset>" || v == format!("%{k}%") {
            continue;
        }
        match k {
            "NO_COLOR" => issues.push(format!("NO_COLOR={v}")),
            "CODEX_CI" | "CODEX_SHELL" | "CLAUDECODE" if !v.is_empty() => {
                issues.push(format!("{k}={v}"));
            }
            "PATH" => {
                let dirty_count = std::env::split_paths(OsStr::new(v))
                    .filter(|p| is_dirty_path_entry(p))
                    .count();
                if dirty_count > 0 {
                    issues.push(format!("PATH has {dirty_count} host-runner shim(s)"));
                }
            }
            _ => {}
        }
    }
    DaemonEnvHealth { dirty: !issues.is_empty(), issues }
}

/// Runs a lightweight read-only `machine.exec` probe against the connected
/// `herdr-core` daemon to detect inherited environment pollution.
/// Note: `machine.exec` has no PTY and `herdr-core` sets `TERM=dumb` itself,
/// so `TERM` is intentionally not probed here.
pub(crate) fn probe_daemon_env(core: &crate::hc::Core) -> Option<DaemonEnvHealth> {
    let argv: Vec<&str> = if cfg!(windows) {
        vec![
            "cmd",
            "/d",
            "/s",
            "/c",
            "echo NO_COLOR=%NO_COLOR%&echo CODEX_CI=%CODEX_CI%&echo CODEX_SHELL=%CODEX_SHELL%&echo CLAUDECODE=%CLAUDECODE%&echo PATH=%PATH%",
        ]
    } else {
        vec![
            "/bin/sh",
            "-c",
            "printf 'NO_COLOR=%s\\nCODEX_CI=%s\\nCODEX_SHELL=%s\\nCLAUDECODE=%s\\nPATH=%s\\n' \"${NO_COLOR-<unset>}\" \"${CODEX_CI-<unset>}\" \"${CODEX_SHELL-<unset>}\" \"${CLAUDECODE-<unset>}\" \"${PATH-<unset>}\"",
        ]
    };
    let reply = core
        .call_timeout("machine.exec", json!({ "argv": argv, "timeout": 3.0 }), Duration::from_secs(4))
        .ok()?;
    let b64 = reply.get("stdout").and_then(Value::as_str)?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(diagnose_daemon_probe(&text))
}

pub(crate) fn set_daemon_health(health: Option<DaemonEnvHealth>) {
    if let Some(h) = &health
        && h.dirty
    {
        tracing::warn!(
            issues = ?h.issues,
            "connected herdr-core daemon has polluted environment; run `steer do app.restart_core_clean` to refresh it without stopping terminals"
        );
    }
    *DAEMON_HEALTH
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = health;
}

pub(crate) fn daemon_health() -> Option<DaemonEnvHealth> {
    DAEMON_HEALTH
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

pub(crate) fn daemon_health_json() -> Value {
    match daemon_health() {
        Some(h) if h.dirty => json!({
            "dirty": true,
            "issues": h.issues,
            "hint": "run `steer do app.restart_core_clean` to restart herdr-core with a clean environment (terminals keep running)"
        }),
        Some(h) => json!({ "dirty": false, "issues": h.issues }),
        None => json!({ "dirty": false, "issues": [], "checked": false }),
    }
}

/// Restarts `herdr-core` with Steer's clean allowlisted environment while
/// keeping running terminals alive (`server.restart` RPC with `environment`,
/// falling back to clean-env `hc server restart` for older cores).
pub(crate) fn restart_core_clean(core: &crate::hc::Core) -> anyhow::Result<()> {
    let env = daemon_env_strings();
    if env.keys().any(|k| k.eq_ignore_ascii_case("PATH"))
        && core
            .call_timeout("server.restart", json!({ "environment": env }), Duration::from_secs(5))
            .is_ok()
    {
        return Ok(());
    }
    let out = hc_command()
        .args(["server", "restart"])
        .stdin(std::process::Stdio::null())
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        anyhow::bail!(
            "hc server restart failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(items: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        items.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect()
    }

    #[test]
    fn daemon_allowlist_strips_host_pollution_and_keeps_core_and_proxy_vars() {
        let dirty_path = std::env::join_paths([
            "/Applications/ChatGPT.app/Contents/Resources/codex-cli/codex-path",
            "/Users/alice/.codex/tmp/arg0-macos/codex-arg0XYZ",
            "/opt/homebrew/bin",
            "/usr/bin",
        ])
        .unwrap();
        let login_path = std::env::join_paths(["/Users/alice/.local/bin", "/opt/homebrew/bin", "/usr/bin"]).unwrap();
        let vars = vec![
            (OsString::from("HOME"), OsString::from("/Users/alice")),
            (OsString::from("USER"), OsString::from("alice")),
            (OsString::from("SHELL"), OsString::from("/bin/zsh")),
            (OsString::from("LANG"), OsString::from("en_US.UTF-8")),
            (OsString::from("LC_ALL"), OsString::from("en_US.UTF-8")),
            (OsString::from("XDG_STATE_HOME"), OsString::from("/tmp/state")),
            (OsString::from("HC_SESSION"), OsString::from("test-1")),
            (OsString::from("STEER_HOME"), OsString::from("/tmp/steer")),
            (OsString::from("HERDR_CORE_DIRS"), OsString::from("/tmp/core")),
            (OsString::from("HTTPS_PROXY"), OsString::from("http://127.0.0.1:7890")),
            (OsString::from("no_proxy"), OsString::from("localhost,127.0.0.1")),
            (OsString::from("ROOT_CA_PATH"), OsString::from("/Users/alice/root.crt")),
            // Pollution that must NOT survive into the daemon:
            (OsString::from("NO_COLOR"), OsString::from("1")),
            (OsString::from("TERM"), OsString::from("dumb")),
            (OsString::from("COLORTERM"), OsString::from("")),
            (OsString::from("CODEX_CI"), OsString::from("1")),
            (OsString::from("CODEX_SHELL"), OsString::from("1")),
            (OsString::from("CODEX_THREAD_ID"), OsString::from("t-1")),
            (OsString::from("CLAUDECODE"), OsString::from("1")),
            (OsString::from("CI"), OsString::from("true")),
            (OsString::from("RANDOM_UNKNOWN_RUNNER_FLAG"), OsString::from("yes")),
            (OsString::from("PATH"), dirty_path),
        ];

        assert!(has_host_contamination(&vars));
        let env = build_daemon_env_from(
            &vars,
            Some(&login_path),
            &[PathBuf::from("/usr/local/bin")],
            Path::new("/Users/alice/.local/bin/herdr-core"),
        );

        for kept in [
            "HOME",
            "USER",
            "SHELL",
            "LANG",
            "LC_ALL",
            "XDG_STATE_HOME",
            "HC_SESSION",
            "STEER_HOME",
            "HERDR_CORE_DIRS",
            "HTTPS_PROXY",
            "no_proxy",
            "ROOT_CA_PATH",
            "PATH",
        ] {
            assert!(env.contains_key(OsStr::new(kept)), "must preserve {kept}");
        }
        for dropped in [
            "NO_COLOR",
            "TERM",
            "COLORTERM",
            "CODEX_CI",
            "CODEX_SHELL",
            "CODEX_THREAD_ID",
            "CLAUDECODE",
            "CI",
            "RANDOM_UNKNOWN_RUNNER_FLAG",
        ] {
            assert!(!env.contains_key(OsStr::new(dropped)), "must drop {dropped}");
        }
        let path_dirs: Vec<PathBuf> = std::env::split_paths(env.get(OsStr::new("PATH")).unwrap()).collect();
        assert!(!path_dirs.iter().any(|p| is_dirty_path_entry(p)), "dirty PATH leaked: {path_dirs:?}");
        assert!(path_dirs.contains(&PathBuf::from("/Users/alice/.local/bin")));
        assert!(path_dirs.contains(&PathBuf::from("/opt/homebrew/bin")));
    }

    #[test]
    fn agent_plan_respects_tty_preserves_3p_and_manual_ci() {
        // Non-interactive pipe without host runner: keep NO_COLOR and explicit CI.
        let clean_pipe = pairs(&[
            ("NO_COLOR", "1"),
            ("CI", "true"),
            ("CLAUDE_CODE_USE_BEDROCK", "1"),
            ("ANTHROPIC_BASE_URL", "http://127.0.0.1:3425"),
            ("CODEX_HOME", "/Users/alice/.codex"),
        ]);
        let pipe_plan = agent_env_plan(&clean_pipe, false);
        assert!(pipe_plan.remove.is_empty(), "non-interactive should preserve NO_COLOR and manual CI: {pipe_plan:?}");

        // Interactive session launched from dirty Codex host: strip Codex markers,
        // host-coupled CI, NO_COLOR, fix TERM=dumb, and preserve 3P + CODEX_HOME.
        let dirty_interactive = pairs(&[
            ("NO_COLOR", "1"),
            ("CLICOLOR", "0"),
            ("TERM", "dumb"),
            ("COLORTERM", ""),
            ("CI", "1"),
            ("CODEX_CI", "1"),
            ("CODEX_SHELL", "1"),
            ("CODEX_APP_TOOLS_PIPE_PATH", "/tmp/codex.sock"),
            ("CLAUDECODE", "1"),
            ("CLAUDE_CODE_USE_BEDROCK", "1"),
            ("CLAUDE_CODE_MAX_OUTPUT_TOKENS", "64000"),
            ("ANTHROPIC_BASE_URL", "http://127.0.0.1:3425"),
            ("CODEX_HOME", "/Users/alice/.codex"),
            ("HTTP_PROXY", "http://127.0.0.1:7890"),
        ]);
        let plan = agent_env_plan(&dirty_interactive, true);
        let removed: HashSet<String> = plan.remove.iter().map(|s| s.to_string_lossy().into_owned()).collect();
        for should_remove in [
            "NO_COLOR",
            "CLICOLOR",
            "COLORTERM",
            "CI",
            "CODEX_CI",
            "CODEX_SHELL",
            "CODEX_APP_TOOLS_PIPE_PATH",
            "CLAUDECODE",
        ] {
            assert!(removed.contains(should_remove), "should remove {should_remove}, got {removed:?}");
        }
        for should_keep in [
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
            "ANTHROPIC_BASE_URL",
            "CODEX_HOME",
            "HTTP_PROXY",
        ] {
            assert!(!removed.contains(should_keep), "must preserve {should_keep}");
        }
        assert!(plan.set.contains(&(OsString::from("TERM"), OsString::from("xterm-256color"))));
    }

    #[test]
    fn diagnose_probe_detects_dirty_and_clean_daemons() {
        // Non-PTY machine.exec always sets TERM=dumb; must not false-positive.
        let clean = diagnose_daemon_probe(
            "NO_COLOR=<unset>\nCODEX_CI=<unset>\nCODEX_SHELL=<unset>\nCLAUDECODE=<unset>\nTERM=dumb\nPATH=/opt/homebrew/bin:/usr/bin\n",
        );
        assert!(!clean.dirty);
        assert!(clean.issues.is_empty());

        let dirty = diagnose_daemon_probe(
            "NO_COLOR=1\nCODEX_CI=1\nCODEX_SHELL=1\nCLAUDECODE=<unset>\nPATH=/Users/a/.codex/tmp/arg0/bin:/usr/bin\n",
        );
        assert!(dirty.dirty);
        assert!(dirty.issues.iter().any(|i| i == "NO_COLOR=1"));
        assert!(dirty.issues.iter().any(|i| i == "CODEX_CI=1"));
        assert!(dirty.issues.iter().any(|i| i.contains("host-runner shim")));
    }
}
