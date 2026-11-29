//! Steer's session archive and handoff (DESIGN.md 7.6).
//!
//! A Steer session is one terminal (`t4`) that may run several agents in turn.
//! `$STEER_HOME/sessions/<terminal>/segments.json` lists them: which CLI, in
//! which folder, from when to when, and the CLI's own session id once known
//! (from `steer run` for Claude Code, from the status line JSON, else found by
//! folder and time in the CLI's local records, then kept). Nothing here asks a
//! service: it reads the CLIs' local files, read-only, and herdr's terminal
//! history.
//!
//! `steer history <terminal>` writes the whole conversation, every segment,
//! as Markdown; `steer handoff <terminal> <agent>` writes it, ends the agent
//! in that terminal and starts the next one there, told to read all of it,
//! restate it and wait for the person before going on.

use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// How long one `hc` call may take before it is given up (and killed).
const HC_MS: u64 = 5_000;
/// `hc keys` / `hc interrupt` / `hc send` wait for ~3 s of quiet first.
const KEYS_MS: u64 = 10_000;
const SEND_MS: u64 = 15_000;
const READ_MS: u64 = 10_000;
/// A resume typed less than this ago is not typed again.
const RESUME_GAP_MS: u64 = 120_000;
/// Resume lines typed without the agent coming back before giving up.
const RESUME_TRIES: u64 = 2;
/// How long one `steer resume` may take (the mod gives it 60 s).
const RESUME_BUDGET_MS: u64 = 45_000;

/// The agents a handoff may start.
const AGENTS: &[&str] = &["claude", "codex", "agy", "droid", "devin"];

/// herdr-core's `hc`, behind a seam so resume and handoff can be tested.
pub trait Core {
    /// Runs `hc <args>`: whether it succeeded and what it printed; None if it
    /// could not start or took longer than `timeout_ms` (then it is killed).
    fn run(&self, args: &[&str], timeout_ms: u64) -> Option<(bool, Vec<u8>)>;
}

struct HcCore(PathBuf);

impl HcCore {
    fn new() -> Self {
        HcCore(crate::core_bin::path())
    }
}

impl Core for HcCore {
    fn run(&self, args: &[&str], timeout_ms: u64) -> Option<(bool, Vec<u8>)> {
        run_with_timeout(Command::new(&self.0).args(args), timeout_ms)
    }
}

/// Runs a command with a deadline; its output is read as it comes, so a big
/// one never blocks it. Killed when the deadline passes.
fn run_with_timeout(cmd: &mut Command, timeout_ms: u64) -> Option<(bool, Vec<u8>)> {
    use std::io::Read;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = stdout.read_to_end(&mut b);
        b
    });
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    Some((status.success(), reader.join().unwrap_or_default()))
}

/// Everything resume, history and handoff touch outside themselves.
pub struct Ctx<'a> {
    pub app: PathBuf,
    pub home: PathBuf,
    pub shim: String,
    pub cfg: Value,
    pub core: &'a dyn Core,
    pub now: Box<dyn Fn() -> u64 + 'a>,
    pub sleep: Box<dyn Fn(u64) + 'a>,
    /// Whether a process (pid, its recorded start time) still runs: None
    /// when that can't be told (it runs, but its start time is unknown).
    pub alive: Box<dyn Fn(u32, Option<u64>) -> Option<bool> + 'a>,
    /// Whether an agent's CLI can be started (handoff checks before quitting).
    pub installed: Box<dyn Fn(&str) -> bool + 'a>,
}

fn with_real_ctx<R>(f: impl FnOnce(&Ctx) -> R) -> R {
    let core = HcCore::new();
    let cx = Ctx {
        app: crate::mods::app_dir(),
        home: home(),
        shim: crate::steer::shim(),
        cfg: crate::steer::config(),
        core: &core,
        now: Box::new(now_ms),
        sleep: Box::new(|ms: u64| std::thread::sleep(Duration::from_millis(ms))),
        alive: Box::new(process_alive),
        installed: Box::new(|agent: &str| installed(&crate::steer::config(), &home(), agent)),
    };
    f(&cx)
}

impl Ctx<'_> {
    fn json(&self, args: &[&str]) -> Option<Value> {
        let (ok, out) = self.core.run(args, HC_MS)?;
        ok.then(|| serde_json::from_slice(&out).ok()).flatten()
    }

    fn ok(&self, args: &[&str], timeout_ms: u64) -> bool {
        self.core.run(args, timeout_ms).is_some_and(|(ok, _)| ok)
    }
}

// ---------------------------------------------------------------------------
// Processes

#[cfg(target_os = "macos")]
fn bsdinfo(pid: u32) -> Option<libc::proc_bsdinfo> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: the buffer is a zeroed proc_bsdinfo of the size given.
    let n = unsafe { libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast::<libc::c_void>(), size) };
    (n == size).then_some(info)
}

/// When a process started, to tell it from a later one with the same pid.
#[cfg(target_os = "macos")]
fn proc_start(pid: u32) -> Option<u64> {
    bsdinfo(pid).map(|i| i.pbi_start_tvsec * 1_000_000 + i.pbi_start_tvusec)
}

#[cfg(target_os = "macos")]
fn proc_ppid(pid: u32) -> Option<u32> {
    bsdinfo(pid).map(|i| i.pbi_ppid)
}

/// Field 22 of `/proc/<pid>/stat` (clock ticks since boot), told apart
/// between boots by the boot id.
#[cfg(target_os = "linux")]
fn proc_start(pid: u32) -> Option<u64> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let ticks: u64 = s.get(s.rfind(')')? + 1..)?.split_whitespace().nth(19)?.parse().ok()?;
    let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default();
    Some(fnv(boot.trim()).wrapping_mul(1_000_003) ^ ticks)
}

#[cfg(target_os = "linux")]
fn proc_ppid(pid: u32) -> Option<u32> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    s.get(s.rfind(')')? + 1..)?.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn proc_start(pid: u32) -> Option<u64> {
    let o = Command::new("ps").args(["-o", "lstart=", "-p", &pid.to_string()]).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout).trim().to_owned();
    (!s.is_empty()).then(|| fnv(&s))
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn proc_ppid(pid: u32) -> Option<u32> {
    let o = Command::new("ps").args(["-o", "ppid=", "-p", &pid.to_string()]).output().ok()?;
    String::from_utf8_lossy(&o.stdout).trim().parse().ok()
}

/// FNV-1a: equal text, equal number.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// A process's name (`zsh`), to tell a shell from a program that started Steer.
#[cfg(target_os = "macos")]
fn proc_name(pid: u32) -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer and its size match.
    let n = unsafe { libc::proc_name(pid as libc::c_int, buf.as_mut_ptr().cast::<libc::c_void>(), buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

#[cfg(target_os = "linux")]
fn proc_name(pid: u32) -> Option<String> {
    std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn proc_name(pid: u32) -> Option<String> {
    let o = Command::new("ps").args(["-o", "comm=", "-p", &pid.to_string()]).output().ok()?;
    Some(String::from_utf8_lossy(&o.stdout).into_owned())
}

fn is_shell_name(name: &str) -> bool {
    let name = name.trim();
    let base = name.rsplit('/').next().unwrap_or(name).trim_start_matches('-');
    SHELLS.contains(&base)
}

/// The shell `steer run` runs under: its parent, or the nearest shell above
/// it (`make`, `npm run`, `uv run` in between), never above the terminal's
/// own program (`root`). None: no shell, `steer run` or what started it is
/// the terminal's program (a child agent `hc run` started).
fn shell_above(parent: u32, root: Option<u32>) -> Option<u32> {
    // Without the terminal's own program to stop at, only the parent counts:
    // walking up could leave the terminal.
    if root.is_none() {
        return proc_name(parent).is_some_and(|n| is_shell_name(&n)).then_some(parent);
    }
    let mut p = parent;
    for _ in 0..8 {
        if p <= 1 || Some(std::process::id()) == root {
            return None;
        }
        if proc_name(p).is_some_and(|n| is_shell_name(&n)) {
            return Some(p);
        }
        if Some(p) == root {
            return None;
        }
        p = proc_ppid(p)?;
    }
    None
}

/// Whether a process still runs as the same one: Some(false) when no
/// process of ours has its pid (a recorded shell or agent is always ours,
/// so one we may not signal is another's), Some(same start time) when both
/// start times are known, None otherwise (it runs, but may be a later
/// process with its pid).
fn process_alive(pid: u32, start: Option<u64>) -> Option<bool> {
    #[cfg(unix)]
    {
        if pid == 0 || pid > i32::MAX as u32 {
            return Some(false);
        }
        // SAFETY: signal 0 only checks that the process exists and is ours.
        if unsafe { libc::kill(pid as libc::pid_t, 0) } != 0 {
            return Some(false);
        }
        Some(start? == proc_start(pid)?)
    }
    #[cfg(not(unix))]
    {
        let _ = (pid, start);
        None
    }
}

/// Whether `agent`'s CLI is there to start: the configured path or the name
/// on PATH, else what the person's login shell finds. Unknown counts as there.
fn installed(cfg: &Value, home: &Path, agent: &str) -> bool {
    if agent == "agy" {
        return home.join(".local/bin/agy").is_file();
    }
    let program = cfg.pointer(&format!("/agents/{agent}/path")).and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(agent);
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    if std::env::split_paths(&path).any(|d| d.join(program).is_file()) {
        return true;
    }
    let sh = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into());
    match run_with_timeout(Command::new(sh).args(["-lic", &format!("command -v {}", shell_word(program))]), HC_MS) {
        Some((ok, out)) => ok && String::from_utf8_lossy(&out).lines().any(|l| l.trim() == program || l.trim().ends_with(&format!("/{program}"))),
        None => true,
    }
}

/// An exclusive `flock` on a file, held until dropped. `wait`: block for it,
/// else None when someone else has it.
struct Lock(#[allow(dead_code)] std::fs::File);

fn lock(path: &Path, wait: bool) -> Option<Lock> {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let f = private_options().create(true).truncate(false).write(true).open(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        let op = if wait { libc::LOCK_EX } else { libc::LOCK_EX | libc::LOCK_NB };
        // SAFETY: a valid open descriptor; released when the file closes.
        if unsafe { libc::flock(f.as_raw_fd(), op) } != 0 {
            return None;
        }
    }
    #[cfg(not(unix))]
    let _ = wait;
    Some(Lock(f))
}

// ---------------------------------------------------------------------------
// Segments

fn dir_of(app: &Path, terminal: &str) -> PathBuf {
    app.join("sessions").join(terminal.replace('/', "_"))
}

/// Archives hold whole conversations: only their owner reads them.
fn private_options() -> std::fs::OpenOptions {
    #[allow(unused_mut)]
    let mut o = std::fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o
}

fn set_mode(path: &Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
}

/// A file only its owner reads (0600), also when it was there before.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = private_options().create(true).truncate(true).write(true).open(path)?;
    set_mode(path, 0o600);
    f.write_all(text.as_bytes())
}

/// The terminal's archive folder, made (and kept) 0700 with `sessions/` itself.
fn private_dir(app: &Path, terminal: &str) -> PathBuf {
    let dir = dir_of(app, terminal);
    let _ = std::fs::create_dir_all(&dir);
    set_mode(&app.join("sessions"), 0o700);
    set_mode(&dir, 0o700);
    dir
}

fn is_open(seg: &Value) -> bool {
    seg.get("ended").is_none_or(Value::is_null)
}

/// The segments as they are now, for reading only.
fn read_segments(app: &Path, terminal: &str) -> Vec<Value> {
    std::fs::read_to_string(dir_of(app, terminal).join("segments.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

/// Read, change and write the segments under the terminal's lock. `f` says
/// whether it changed them. A file that doesn't parse is kept aside
/// (`segments.json.corrupt-<ms>`), never written over.
fn with_segments<R>(app: &Path, terminal: &str, now: u64, f: impl FnOnce(&mut Vec<Value>) -> (bool, R)) -> R {
    let dir = private_dir(app, terminal);
    let _guard = lock(&dir.join(".segments.lock"), true);
    let file = dir.join("segments.json");
    let mut writable = true;
    let mut segs = match std::fs::read_to_string(&file) {
        Ok(t) => match serde_json::from_str::<Value>(&t) {
            Ok(Value::Array(a)) => a,
            _ => {
                writable = std::fs::rename(&file, dir.join(format!("segments.json.corrupt-{now}"))).is_ok();
                Vec::new()
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => {
            writable = false;
            Vec::new()
        }
    };
    let (changed, out) = f(&mut segs);
    if changed && writable {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let tmp = dir.join(format!(".segments.{}.{nanos}.tmp", std::process::id()));
        if write_private(&tmp, &serde_json::to_string_pretty(&segs).unwrap_or_default()).is_ok() && std::fs::rename(&tmp, &file).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    out
}

/// Where `steer run` runs: the shell that started it (it outlives the agent),
/// when that shell started (a later process may get its pid), and the
/// terminal's own creation time (a later terminal may get its address).
#[derive(Debug, Clone, Default)]
pub struct Origin {
    /// The shell that runs `steer run` (it outlives the agent), else its parent.
    pub shell: Option<u32>,
    pub shell_start: Option<u64>,
    pub terminal_created: Option<u64>,
    /// Whether there is such a shell. None of its own (a child agent `hc run`
    /// started directly): nothing is ever typed into its terminal.
    pub in_shell: Option<bool>,
    /// This process, which becomes the agent (exec keeps the pid), and its start time.
    pub agent_pid: Option<u32>,
    pub agent_start: Option<u64>,
    /// Whether core replaces the terminal's lost program with a shell
    /// (`keep`) rather than running its command again.
    pub keep: Option<bool>,
}

/// This process's origin in `terminal`.
pub fn origin(terminal: &str) -> Origin {
    #[cfg(unix)]
    // SAFETY: getppid has no preconditions.
    let parent = Some(unsafe { libc::getppid() } as u32);
    #[cfg(not(unix))]
    let parent = None;
    let d = HcCore::new()
        .run(&["get", terminal, "--json"], HC_MS)
        .filter(|(ok, _)| *ok)
        .and_then(|(_, o)| serde_json::from_slice::<Value>(&o).ok())
        .unwrap_or(Value::Null);
    let root = d.get("pid").and_then(Value::as_u64).map(|p| p as u32);
    let shell = parent.and_then(|p| shell_above(p, root));
    let shell_or_parent = shell.or(parent);
    let me = std::process::id();
    Origin {
        shell: shell_or_parent,
        shell_start: shell_or_parent.and_then(proc_start),
        terminal_created: d.get("created_ms").and_then(Value::as_u64),
        in_shell: parent.map(|_| shell.is_some()),
        agent_pid: Some(me),
        agent_start: proc_start(me),
        keep: d.get("keep").and_then(Value::as_bool),
    }
}

fn apply_origin(seg: &mut Value, o: &Origin) {
    seg["shell"] = json!(o.shell);
    seg["shell_start"] = json!(o.shell_start);
    if o.terminal_created.is_some() {
        seg["terminal_created"] = json!(o.terminal_created);
    }
    seg["in_shell"] = json!(o.in_shell);
    seg["agent_pid"] = json!(o.agent_pid);
    seg["agent_start"] = json!(o.agent_start);
}

/// `steer run <agent>` (not `--resume`) started by core, not a shell, where
/// this agent's segment, also started that way, is still open and the
/// process that ran it is gone, in the same terminal: core is re-running a
/// lost child's command (`hc run` without `--keep`, after a core restart). It
/// goes on with its conversation and sends nothing. In a shell this never
/// applies: what a person types runs as typed.
pub fn rerun_after_loss(terminal: &str, agent: &str, origin: &Origin) -> bool {
    rerun_after_loss_in(&crate::mods::app_dir(), terminal, agent, origin, &process_alive)
}

fn rerun_after_loss_in(app: &Path, terminal: &str, agent: &str, origin: &Origin, alive: &dyn Fn(u32, Option<u64>) -> Option<bool>) -> bool {
    // In a shell, or in a terminal core gives a shell after a loss: never.
    if origin.in_shell != Some(false) || origin.keep == Some(true) {
        return false;
    }
    let segs = read_segments(app, terminal);
    let Some(last) = segs.last().filter(|s| is_open(s) && s.get("agent").and_then(Value::as_str) == Some(agent)) else { return false };
    if last.get("in_shell").and_then(Value::as_bool) != Some(false) {
        return false;
    }
    let Some(shell) = last.get("shell").and_then(Value::as_u64) else { return false };
    if origin.shell.map(u64::from) == Some(shell) && origin.shell_start == last.get("shell_start").and_then(Value::as_u64) {
        return false; // the same parent again: not a re-run
    }
    // Another terminal with this address: its own fresh start.
    if let (Some(was), Some(is)) = (last.get("terminal_created").and_then(Value::as_u64), origin.terminal_created)
        && was != is
    {
        return false;
    }
    alive(shell as u32, last.get("shell_start").and_then(Value::as_u64)) == Some(false)
}

/// Revive (a herdr mod) also brings agents back from the shell's rc file. In
/// a terminal Steer runs, Steer does it: Revive's own per-terminal switch
/// keeps it from doing it twice. Resuming by hand in Revive stays.
pub fn label_revive_off(terminal: &str) {
    let _ = HcCore::new().run(&["label", terminal, "revive.auto=off"], HC_MS);
}

/// `steer run` starting an agent in a terminal: a new segment, the last one
/// ended. Returns when the new one started (its key with the agent's pid).
pub fn start_segment(terminal: &str, agent: &str, cwd: &str, native: Option<&str>, origin: &Origin) -> u64 {
    start_segment_in(&crate::mods::app_dir(), terminal, agent, cwd, native, origin, now_ms())
}

fn start_segment_in(app: &Path, terminal: &str, agent: &str, cwd: &str, native: Option<&str>, origin: &Origin, now: u64) -> u64 {
    with_segments(app, terminal, now, |segs| {
        if let Some(last) = segs.last_mut()
            && is_open(last)
        {
            last["ended"] = json!(now);
        }
        let mut seg = json!({ "agent": agent, "cwd": cwd, "started": now, "ended": null, "native": native });
        apply_origin(&mut seg, origin);
        segs.push(seg);
        (true, now)
    })
}

/// The conversation `steer run <agent> --resume` goes on with: the last
/// segment's, only when it was this same agent; found in the CLI's records
/// once, then kept. None: not known (a person resuming may still take the
/// folder's latest; nothing automatic does).
pub fn resume_native(terminal: &str, agent: &str) -> Option<String> {
    resume_native_in(&crate::mods::app_dir(), &home(), terminal, agent, now_ms())
}

fn resume_native_in(app: &Path, home: &Path, terminal: &str, agent: &str, now: u64) -> Option<String> {
    // One guess at a time across terminals: two can't take the same conversation.
    let _claim = lock(&app.join("sessions/.claim.lock"), true);
    let segs = read_segments(app, terminal);
    let last = segs.last().filter(|s| s.get("agent").and_then(Value::as_str) == Some(agent))?;
    let (id, _) = find_native(home, last, now, &claimed_natives(app))?;
    remember_native(app, terminal, last, &id, now);
    Some(id)
}

/// `steer run <agent> --resume` started: the open segment goes on in a new
/// shell (given up on or not), or, when the last one was another agent, a
/// new segment begins. Returns when that segment started.
pub fn resumed_segment(terminal: &str, agent: &str, cwd: &str, native: Option<&str>, origin: &Origin) -> u64 {
    resumed_segment_in(&crate::mods::app_dir(), terminal, agent, cwd, native, origin, now_ms())
}

fn resumed_segment_in(app: &Path, terminal: &str, agent: &str, cwd: &str, native: Option<&str>, origin: &Origin, now: u64) -> u64 {
    let same = with_segments(app, terminal, now, |segs| match segs.last_mut() {
        Some(last) if last.get("agent").and_then(Value::as_str) == Some(agent) => {
            apply_origin(last, origin);
            if let Some(id) = native.filter(|s| !s.is_empty()) {
                last["native"] = json!(id);
            }
            last["resumed"] = json!(now);
            last["resume_tries"] = json!(0);
            last["ended"] = Value::Null;
            if let Some(m) = last.as_object_mut() {
                m.remove("unresumable");
                m.remove("resume_sent");
            }
            (true, last.get("started").and_then(Value::as_u64))
        }
        _ => (false, None),
    });
    match same {
        Some(started) => started,
        None => start_segment_in(app, terminal, agent, cwd, native, origin, now),
    }
}

/// Core re-ran a lost child whose conversation can't be found: its segment
/// ends, marked, instead of starting it afresh with its task again.
pub fn end_lost_segment(terminal: &str, agent: &str) {
    let now = now_ms();
    with_segments(&crate::mods::app_dir(), terminal, now, |segs| match segs.last_mut() {
        Some(last) if is_open(last) && last.get("agent").and_then(Value::as_str) == Some(agent) => {
            last["ended"] = json!(now);
            last["unresumable"] = json!(true);
            (true, ())
        }
        _ => (false, ()),
    });
}

/// `steer run` could not start the agent: the segment it recorded ends.
pub fn end_segment(terminal: &str, started: u64) {
    end_segment_if(&crate::mods::app_dir(), terminal, Some(&json!(started)), Some(&json!(std::process::id())), now_ms(), false);
}

#[cfg(test)]
fn end_segment_in(app: &Path, terminal: &str, now: u64) {
    with_segments(app, terminal, now, |segs| match segs.last_mut() {
        Some(last) if is_open(last) => {
            last["ended"] = json!(now);
            (true, ())
        }
        _ => (false, ()),
    });
}

/// Ends the last segment only if it is still the one that started at
/// `started`, run by `agent_pid`, and still open: someone may have started
/// or reopened it meanwhile.
fn end_segment_if(app: &Path, terminal: &str, started: Option<&Value>, agent_pid: Option<&Value>, now: u64, unresumable: bool) {
    with_segments(app, terminal, now, |segs| match segs.last_mut() {
        Some(last) if is_open(last) && last.get("started") == started && last.get("agent_pid") == agent_pid => {
            last["ended"] = json!(now);
            if unresumable {
                last["unresumable"] = json!(true);
            }
            (true, ())
        }
        _ => (false, ()),
    });
}

/// What the watcher does once the agent's process is gone: its shell still
/// there means the person quit it (or it ended); the shell gone too (core
/// crash, logout) means it was lost, and the segment stays open for resume.
fn after_agent_exit(app: &Path, terminal: &str, started: u64, agent_pid: u32, shell_alive: Option<bool>, now: u64) {
    if shell_alive == Some(true) {
        end_segment_if(app, terminal, Some(&json!(started)), Some(&json!(agent_pid)), now, false);
    }
}

/// Before `steer run` becomes the agent: a detached `steer watch-exit` (its
/// own session, in `/`, no terminal, no inherited files, no output) that
/// sleeps until the agent's process or its shell ends, woken by the kernel
/// (kqueue / pidfd), never polling on macOS or Linux 5.3+. Forked twice so it
/// is never the agent's child; between fork and exec only async-signal-safe
/// calls, everything they use made beforehand.
#[cfg(unix)]
pub fn watch_agent(terminal: &str, started: u64, origin: &Origin) {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let (Some(agent), Some(shell)) = (origin.agent_pid, origin.shell) else { return };
    let Ok(exe) = std::env::current_exe() else { return };
    let opt = |v: Option<u64>| v.map_or_else(|| "-".to_owned(), |n| n.to_string());
    let words = ["steer".to_owned(), "watch-exit".to_owned(), terminal.to_owned(), started.to_string(), agent.to_string(), opt(origin.agent_start), shell.to_string(), opt(origin.shell_start)];
    let Ok(exe) = CString::new(exe.as_os_str().as_bytes()) else { return };
    let Ok(argv) = words.iter().map(|w| CString::new(w.as_str())).collect::<Result<Vec<_>, _>>() else { return };
    let home = crate::mods::app_dir();
    let mut env: Vec<CString> = std::env::vars_os()
        .filter(|(k, _)| k != "STEER_HOME")
        .filter_map(|(k, v)| CString::new([k.as_bytes(), b"=".as_slice(), v.as_bytes()].concat()).ok())
        .collect();
    if let Ok(h) = CString::new([b"STEER_HOME=".as_slice(), home.as_os_str().as_bytes()].concat()) {
        env.push(h);
    }
    let mut argv_p: Vec<*const libc::c_char> = argv.iter().map(|a| a.as_ptr()).collect();
    argv_p.push(std::ptr::null());
    let mut env_p: Vec<*const libc::c_char> = env.iter().map(|e| e.as_ptr()).collect();
    env_p.push(std::ptr::null());
    // SAFETY: after fork only async-signal-safe calls (setsid, fork, open,
    // dup2, close, chdir, execve, _exit) on data made before it.
    unsafe {
        let max_fd = libc::getdtablesize().clamp(64, 1 << 20);
        let pid = libc::fork();
        if pid < 0 {
            return;
        }
        if pid > 0 {
            let mut status = 0;
            libc::waitpid(pid, &mut status, 0);
            return;
        }
        libc::setsid();
        if libc::fork() != 0 {
            libc::_exit(0);
        }
        let null = libc::open(c"/dev/null".as_ptr(), libc::O_RDWR);
        if null >= 0 {
            for fd in 0..3 {
                libc::dup2(null, fd);
            }
        }
        // Nothing of the terminal's (its pty, the shell's pipes) stays open in the watcher.
        for fd in 3..max_fd {
            libc::close(fd);
        }
        libc::chdir(c"/".as_ptr());
        libc::execve(exe.as_ptr(), argv_p.as_ptr(), env_p.as_ptr());
        libc::_exit(0);
    }
}

#[cfg(not(unix))]
pub fn watch_agent(_terminal: &str, _started: u64, _origin: &Origin) {}

/// `steer watch-exit <terminal> <started> <agent pid> <agent start|-> <shell
/// pid> <shell start|->`: what the watcher runs. The agent gone and its shell
/// still there two seconds later: the segment ends at once, not at the next
/// resume. The shell gone first (core crash): it just ends.
pub fn watch_exit(args: &[String]) -> i32 {
    let num = |i: usize| args.get(i).and_then(|a| a.parse::<u64>().ok());
    let (Some(terminal), Some(started), Some(agent), Some(shell)) = (args.first(), num(1), num(2), num(4)) else { return 2 };
    let (agent, shell) = (agent as u32, shell as u32);
    #[cfg(unix)]
    if wait_for_exit(agent, shell) == Some(agent) {
        std::thread::sleep(Duration::from_secs(2));
        after_agent_exit(&crate::mods::app_dir(), terminal, started, agent, process_alive(shell, num(5)), now_ms());
    }
    #[cfg(not(unix))]
    let _ = (terminal, started, agent, shell);
    0
}

/// Sleeps until one of two processes ends; which one. kqueue on macOS.
#[cfg(target_os = "macos")]
fn wait_for_exit(a: u32, b: u32) -> Option<u32> {
    // SAFETY: plain kqueue calls on stack-owned structs.
    unsafe {
        let kq = libc::kqueue();
        if kq < 0 {
            return None;
        }
        for pid in [a, b] {
            let ev = libc::kevent { ident: pid as usize, filter: libc::EVFILT_PROC, flags: libc::EV_ADD | libc::EV_ONESHOT, fflags: libc::NOTE_EXIT, data: 0, udata: std::ptr::null_mut() };
            if libc::kevent(kq, &ev, 1, std::ptr::null_mut(), 0, std::ptr::null()) < 0 {
                return Some(pid); // already gone
            }
        }
        let mut out: libc::kevent = std::mem::zeroed();
        loop {
            let n = libc::kevent(kq, std::ptr::null(), 0, &mut out, 1, std::ptr::null());
            if n > 0 {
                return Some(out.ident as u32);
            }
            if n < 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
                return None;
            }
        }
    }
}

/// Sleeps until one of two processes ends; which one. pidfd on Linux 5.3+,
/// else a check every 5 seconds.
#[cfg(target_os = "linux")]
fn wait_for_exit(a: u32, b: u32) -> Option<u32> {
    // SAFETY: pidfd_open and poll on descriptors this process owns.
    unsafe {
        let fa = libc::syscall(libc::SYS_pidfd_open, a as libc::pid_t, 0) as libc::c_int;
        let fb = libc::syscall(libc::SYS_pidfd_open, b as libc::pid_t, 0) as libc::c_int;
        if fa >= 0 && fb >= 0 {
            let mut fds = [libc::pollfd { fd: fa, events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: fb, events: libc::POLLIN, revents: 0 }];
            loop {
                let n = libc::poll(fds.as_mut_ptr(), 2, -1);
                if n > 0 {
                    return Some(if fds[0].revents != 0 { a } else { b });
                }
                if n < 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
                    return None;
                }
            }
        }
    }
    poll_for_exit(a, b)
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
fn wait_for_exit(a: u32, b: u32) -> Option<u32> {
    poll_for_exit(a, b)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn poll_for_exit(a: u32, b: u32) -> Option<u32> {
    loop {
        for pid in [a, b] {
            // SAFETY: signal 0 only checks that the process exists.
            if unsafe { libc::kill(pid as libc::pid_t, 0) } != 0 {
                return Some(pid);
            }
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// The status line saw the CLI's own session id: remember it on the open segment.
#[allow(dead_code)]
pub fn note_native(terminal: &str, agent: &str, id: &str, transcript: Option<&str>) {
    note_native_in(&crate::mods::app_dir(), terminal, agent, id, transcript, now_ms());
}

fn note_native_in(app: &Path, terminal: &str, agent: &str, id: &str, transcript: Option<&str>, now: u64) {
    steer_status::note_native_in(app, terminal, agent, id, transcript, now);
}

/// A conversation found in the CLI's records is written on its segment, so
/// it is never guessed again.
fn remember_native(app: &Path, terminal: &str, seg: &Value, id: &str, now: u64) {
    if seg.get("native").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) {
        return;
    }
    let (agent, started) = (seg.get("agent").cloned(), seg.get("started").cloned());
    with_segments(app, terminal, now, |segs| {
        let found = segs.iter_mut().find(|s| s.get("agent") == agent.as_ref() && s.get("started") == started.as_ref());
        match found {
            Some(s) if s.get("native").and_then(Value::as_str).is_none_or(str::is_empty) => {
                s["native"] = json!(id);
                (true, ())
            }
            _ => (false, ()),
        }
    });
}

// ---------------------------------------------------------------------------
// Resume

/// Whether a terminal's shell has it back (`hc get --json`): core reports no
/// foreground then, or the shell itself.
pub fn at_shell(d: &Value) -> bool {
    match d.get("foreground") {
        None | Some(Value::Null) => true,
        Some(fg) => fg.get("name").and_then(Value::as_str).is_some_and(|n| SHELLS.contains(&n.trim_start_matches('-'))),
    }
}

/// Stricter, for handoff: the terminal is live and the foreground is a shell
/// by name, or (none reported) the terminal's own program is one.
fn shell_has_terminal(d: &Value) -> bool {
    if d.get("state").and_then(Value::as_str).is_some_and(|s| s != "live") {
        return false;
    }
    match d.pointer("/foreground/name").and_then(Value::as_str) {
        Some(n) => is_shell_name(n),
        None => d.pointer("/argv/0").and_then(Value::as_str).is_some_and(is_shell_name),
    }
}

const SHELLS: &[&str] = &["zsh", "bash", "fish", "sh", "dash", "nu", "elvish", "xonsh", "tcsh", "csh", "ksh"];

/// A word for a POSIX shell line, quoted whatever it holds.
fn shell_word(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// What resume types into a terminal: back to the segment's folder, then the agent.
fn resume_line(shim: &str, agent: &str, cwd: &str) -> String {
    let run = format!("{} run {} --resume", shell_word(shim), shell_word(agent));
    if cwd.is_empty() { run } else { format!("cd {} && {run}", shell_word(cwd)) }
}

/// Result of one `steer resume` pass.
#[derive(Debug, Default)]
pub struct ResumeReport {
    pub resumed: Vec<Value>,
    /// True when at least one recoverable terminal hit a transient failure
    /// (holder restarting, `hc send` / `hc run` failed) and should be retried.
    pub retry: bool,
}

enum Decision {
    Skip,
    Retry,
    Resumed(Value),
}

/// Fast local check: whether any session under `$STEER_HOME/sessions/` has an
/// open segment (avoids spawning `hc` on unrelated terminal events).
fn has_open_segments(app: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(app.join("sessions")) else { return false };
    entries.flatten().any(|e| {
        let p = e.path().join("segments.json");
        std::fs::read_to_string(p).ok()
            .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
            .is_some_and(|segs| segs.last().is_some_and(is_open))
    })
}

/// Decides whether the app's background event loop should trigger an automatic
/// crash-recovery pass: at startup, after stream resync, whenever an existing
/// terminal's pid changes (lost/restarted), or when a terminal newly finishes
/// with `reason == "holder_lost"`.
pub fn crash_resume_needed(
    prev_pids: &mut HashMap<String, Option<u64>>,
    prev_lost: &mut HashSet<String>,
    terminals: &[Value],
    resynced: bool,
    first: &mut bool,
) -> bool {
    let mut pids = HashMap::new();
    let mut lost = HashSet::new();
    for t in terminals {
        let Some(addr) = t.get("address").and_then(Value::as_str) else { continue };
        match t.get("state").and_then(Value::as_str) {
            Some("live") => {
                pids.insert(addr.to_owned(), t.get("pid").and_then(Value::as_u64));
            }
            Some("finished") if t.get("reason").and_then(Value::as_str) == Some("holder_lost") => {
                lost.insert(addr.to_owned());
            }
            _ => {}
        }
    }
    let mut trigger = std::mem::take(first) || resynced;
    if !trigger {
        for (addr, pid) in &pids {
            if prev_pids.get(addr).is_some_and(|old| old != pid) {
                trigger = true;
                break;
            }
        }
    }
    if !trigger && lost.iter().any(|addr| !prev_lost.contains(addr)) {
        trigger = true;
    }
    *prev_pids = pids;
    *prev_lost = lost;
    trigger
}

/// In-process `--auto` pass used by the app's background event loop so core
/// crashes recover even when the window is hidden or occluded (and without
/// spawning an extra app process).
#[cfg_attr(test, allow(dead_code))]
pub fn resume_auto_in_process() -> Option<ResumeReport> {
    let args = [String::from("--auto")];
    with_real_ctx(|cx| resume_in(cx, &args))
}

/// `steer resume [--auto] [terminal…]`: agents lost with their shell (core
/// crash, reboot, logout) start again in their terminal, on their own
/// conversation, with nothing sent to them. An agent the person quit stays
/// quit. `--auto` follows `archive.auto_resume` (on unless false).
pub fn resume(args: &[String]) -> i32 {
    match with_real_ctx(|cx| resume_in(cx, args)) {
        Some(report) => {
            println!("{}", json!({ "resumed": report.resumed, "retry": report.retry }));
            0
        }
        None => 1,
    }
}

fn resume_in(cx: &Ctx, args: &[String]) -> Option<ResumeReport> {
    // Within the mod's time for one run: what is left waits for the next.
    let deadline = Instant::now() + Duration::from_millis(RESUME_BUDGET_MS);
    let auto = args.iter().any(|a| a == "--auto");
    if auto && cx.cfg.pointer("/archive/auto_resume").and_then(Value::as_bool) == Some(false) {
        return Some(ResumeReport::default());
    }
    let only: Vec<&str> = args.iter().filter(|a| !a.starts_with("--")).map(String::as_str).collect();
    if only.is_empty() && !has_open_segments(&cx.app) {
        return Some(ResumeReport::default());
    }
    // One resume at a time: another one running already does this.
    let Some(_guard) = lock(&cx.app.join("run/resume.lock"), false) else { return Some(ResumeReport::default()) };
    let ls = cx.json(&["ls", "--json"])?;
    let live: Vec<&str> = ls.get("terminals")?.as_array()?.iter().filter_map(|t| t.get("address").and_then(Value::as_str)).collect();
    let now = (cx.now)();
    let mut report = ResumeReport::default();
    if only.is_empty() {
        end_finished(cx, now, &mut report);
    }
    for addr in live {
        // One terminal's worst case: get, label, send, and reading files.
        if Instant::now() + Duration::from_millis(2 * HC_MS + SEND_MS + 1_000) > deadline {
            report.retry = true;
            break;
        }
        if addr.contains('/') || (!only.is_empty() && !only.contains(&addr)) {
            continue;
        }
        let segs = read_segments(&cx.app, addr);
        let Some(last) = segs.last().filter(|s| is_open(s)) else { continue };
        let Some(d) = cx.json(&["get", addr, "--json"]) else {
            report.retry = true;
            continue;
        };
        // Steer brings its sessions back (agy only through the PinGate shim):
        // Revive's switch for the terminal keeps it from starting them again.
        if d.pointer("/labels/revive.auto").and_then(Value::as_str) != Some("off") {
            let _ = cx.core.run(&["label", addr, "revive.auto=off"], HC_MS);
        }
        match decide(cx, addr, last, &d, now) {
            Decision::Resumed(r) => report.resumed.push(r),
            Decision::Retry => report.retry = true,
            Decision::Skip => {}
        }
    }
    Some(report)
}

/// The shells a resume line is typed into: POSIX ones and fish (`&&`, `'…'`).
const TYPE_SHELLS: &[&str] = &["zsh", "bash", "sh", "dash", "ksh", "fish"];

/// What the terminal's own program is (`hc get`: the foreground's name, else argv[0]).
fn program_name(d: &Value) -> Option<String> {
    let name = d.pointer("/foreground/name").and_then(Value::as_str)
        .or_else(|| d.pointer("/argv/0").and_then(Value::as_str))?;
    Some(name.trim().rsplit('/').next().unwrap_or(name).trim_start_matches('-').to_owned())
}

/// One terminal whose last segment is open: ended (the person quit the
/// agent, or the terminal is another one now), left alone, deferred for retry,
/// or typed back.
fn decide(cx: &Ctx, addr: &str, last: &Value, d: &Value, now: u64) -> Decision {
    let started = last.get("started");
    let end = |unresumable: bool| end_segment_if(&cx.app, addr, started, last.get("agent_pid"), now, unresumable);
    // Started by core, not a shell (a child agent): handled by end_finished on holder_lost; nothing is typed.
    match last.get("in_shell").and_then(Value::as_bool) {
        Some(false) => return Decision::Skip,
        // Noted before Steer knew: a terminal whose program isn't a shell gets nothing typed.
        None if d.pointer("/argv/0").and_then(Value::as_str).is_some_and(|a| !is_shell_name(a)) => return Decision::Skip,
        _ => {}
    }
    // Another terminal now has this address: the segment's terminal is gone.
    // (Assumes core keeps a terminal's created_ms across its own restart.)
    if let (Some(was), Some(is)) = (last.get("terminal_created").and_then(Value::as_u64), d.get("created_ms").and_then(Value::as_u64))
        && was != is
    {
        end(false);
        return Decision::Skip;
    }
    // Only sessions that noted their shell: without it a quit can't be told from a loss.
    let Some(shell) = last.get("shell").and_then(Value::as_u64) else { return Decision::Skip };
    let shell_alive = (cx.alive)(shell as u32, last.get("shell_start").and_then(Value::as_u64));
    let agent_alive = last.get("agent_pid").and_then(Value::as_u64).and_then(|p| (cx.alive)(p as u32, last.get("agent_start").and_then(Value::as_u64)));
    if !at_shell(d) {
        // (Assumes the CLI runs in the process `steer run` exec'd into, or waits
        // for what it starts: a launcher that forks and exits would look quit.)
        // Something runs there: the agent (or an editor it opened), or what the
        // person ran in the shell after quitting it (vim, ssh). The agent's own
        // process gone and its shell still there tells the second.
        if agent_alive == Some(false) && shell_alive == Some(true) {
            end(false);
        }
        return Decision::Skip;
    }
    if agent_alive == Some(true) {
        return Decision::Skip; // still there (suspended, say): neither quit nor lost
    }
    match shell_alive {
        Some(true) => {
            end(false); // its shell is still there: the person quit the agent
            return Decision::Skip;
        }
        None => return Decision::Skip, // can't tell yet; the next check looks again
        Some(false) => {}
    }
    // While core's holder is still restarting, the terminal isn't live or has no
    // replacement shell pid yet: don't mark resume_sent or send into a dead pty.
    if d.get("state").and_then(Value::as_str).is_some_and(|s| s != "live")
        || d.get("pid").is_some_and(Value::is_null)
    {
        return Decision::Retry;
    }
    let recent = |k: &str| last.get(k).and_then(Value::as_u64).is_some_and(|t| now.saturating_sub(t) < RESUME_GAP_MS);
    if recent("resumed") || recent("resume_sent") {
        return Decision::Skip; // tried a moment ago; don't loop
    }
    let Some(agent) = last.get("agent").and_then(Value::as_str) else { return Decision::Skip };
    let cwd = last.get("cwd").and_then(Value::as_str).unwrap_or("");
    // Typed twice without the agent coming back, or its folder is gone: give up.
    if last.get("resume_tries").and_then(Value::as_u64).unwrap_or(0) >= RESUME_TRIES || (!cwd.is_empty() && !Path::new(cwd).is_dir()) {
        end(true);
        return Decision::Skip;
    }
    if program_name(d).is_some_and(|n| !TYPE_SHELLS.contains(&n.as_str())) {
        return Decision::Skip; // a shell that reads the line differently (nu, elvish…)
    }
    // Only its own conversation: never the folder's latest, which may be another terminal's.
    if resume_native_in(&cx.app, &cx.home, addr, agent, now).is_none() {
        end(true);
        return Decision::Skip;
    }
    // Noted before typing it so a concurrent run won't type twice; rolled back
    // if `hc send` fails (e.g. holder still coming up) so the next attempt succeeds.
    let prev = with_segments(&cx.app, addr, now, |segs| match segs.last_mut() {
        Some(l) if is_open(l) && l.get("started") == started => {
            let prev_sent = l.get("resume_sent").cloned();
            let prev_tries = l.get("resume_tries").cloned();
            let tries = prev_tries.as_ref().and_then(Value::as_u64).unwrap_or(0);
            l["resume_sent"] = json!(now);
            l["resume_tries"] = json!(tries + 1);
            (true, Some((prev_sent, prev_tries)))
        }
        _ => (false, None),
    });
    let Some((prev_sent, prev_tries)) = prev else { return Decision::Skip };
    if cx.ok(&["send", addr, &resume_line(&cx.shim, agent, cwd)], SEND_MS) {
        Decision::Resumed(json!({ "terminal": addr, "agent": agent }))
    } else {
        with_segments(&cx.app, addr, now, |segs| match segs.last_mut() {
            Some(l) if is_open(l) && l.get("started") == started && l.get("resume_sent") == Some(&json!(now)) => {
                if let Some(m) = l.as_object_mut() {
                    match prev_sent {
                        Some(v) => { m.insert("resume_sent".into(), v); }
                        None => { m.remove("resume_sent"); }
                    }
                    match prev_tries {
                        Some(v) => { m.insert("resume_tries".into(), v); }
                        None => { m.remove("resume_tries"); }
                    }
                }
                (true, ())
            }
            _ => (false, ()),
        });
        Decision::Retry
    }
}

/// Segments still open for terminals core lists as finished end — except child
/// agents lost in a core crash (`reason == "holder_lost"`, `in_shell == false`),
/// which core does not re-run: Steer resumes each one in a new child terminal
/// under the same parent/name/cwd with its saved conversation id, sending no task.
fn end_finished(cx: &Ctx, now: u64, report: &mut ResumeReport) {
    let Some(all) = cx.json(&["ls", "--all", "--json"]) else { return };
    let Some(terms) = all.get("terminals").and_then(Value::as_array) else { return };
    let live: Vec<&str> = terms.iter().filter(|t| t.get("state").and_then(Value::as_str) != Some("finished")).filter_map(|t| t.get("address").and_then(Value::as_str)).collect();
    for t in terms {
        let Some(addr) = t.get("address").and_then(Value::as_str) else { continue };
        if addr.contains('/') || t.get("state").and_then(Value::as_str) != Some("finished") || live.contains(&addr) {
            continue;
        }
        let segs = read_segments(&cx.app, addr);
        let Some(last) = segs.last().filter(|s| is_open(s)) else { continue };
        let lost_child = t.get("reason").and_then(Value::as_str) == Some("holder_lost")
            && last.get("in_shell").and_then(Value::as_bool) == Some(false);
        if !lost_child {
            end_segment_if(&cx.app, addr, last.get("started"), last.get("agent_pid"), now, false);
            continue;
        }
        let parent = t.get("parent").and_then(Value::as_str).filter(|p| !p.is_empty());
        // Wait until the parent is live again before respawning its child.
        if let Some(p) = parent
            && !live.contains(&p)
        {
            report.retry = true;
            continue;
        }
        let Some(agent) = last.get("agent").and_then(Value::as_str) else {
            end_segment_if(&cx.app, addr, last.get("started"), last.get("agent_pid"), now, true);
            continue;
        };
        let cwd = t.get("cwd").and_then(Value::as_str).or_else(|| last.get("cwd").and_then(Value::as_str)).unwrap_or("");
        if !cwd.is_empty() && !Path::new(cwd).is_dir() {
            end_segment_if(&cx.app, addr, last.get("started"), last.get("agent_pid"), now, true);
            continue;
        }
        let Some(native_id) = resume_native_in(&cx.app, &cx.home, addr, agent, now) else {
            end_segment_if(&cx.app, addr, last.get("started"), last.get("agent_pid"), now, true);
            continue;
        };
        let started = last.get("started");
        let agent_pid = last.get("agent_pid");
        let claimed = with_segments(&cx.app, addr, now, |segs| match segs.last_mut() {
            Some(l) if is_open(l) && l.get("started") == started && l.get("agent_pid") == agent_pid => {
                l["ended"] = json!(now);
                l["resumed_child"] = json!(true);
                (true, true)
            }
            _ => (false, false),
        });
        if !claimed {
            continue;
        }
        let mut run_args: Vec<&str> = vec!["run", "--bg"];
        if let Some(p) = parent {
            run_args.extend(["--parent", p]);
        }
        let name = t.get("name").and_then(Value::as_str).filter(|n| !n.is_empty());
        if let Some(n) = name {
            run_args.extend(["--name", n]);
        }
        if !cwd.is_empty() {
            run_args.extend(["--cwd", cwd]);
        }
        run_args.extend(["--", &cx.shim, "run", agent, "--child", "--resume-id", &native_id]);
        if cx.ok(&run_args, SEND_MS) {
            report.resumed.push(json!({ "terminal": addr, "agent": agent, "child_resumed": true }));
        } else {
            // Core wasn't ready to start the child yet: roll back so the next pass retries.
            with_segments(&cx.app, addr, now, |segs| match segs.last_mut() {
                Some(l) if l.get("started") == started && l.get("agent_pid") == agent_pid && l.get("resumed_child") == Some(&json!(true)) => {
                    l["ended"] = Value::Null;
                    if let Some(m) = l.as_object_mut() {
                        m.remove("resumed_child");
                    }
                    (true, ())
                }
                _ => (false, ()),
            });
            report.retry = true;
        }
    }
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

/// The window a segment's conversation was created in: from a second before
/// it started until it ended (or now).
fn window(seg: &Value, now: u64) -> (u64, u64) {
    let started = seg.get("started").and_then(Value::as_u64).unwrap_or(0);
    let ended = seg.get("ended").and_then(Value::as_u64).unwrap_or(now);
    (started.saturating_sub(1000), ended.max(started))
}

/// When a file was made: birth time where the system keeps one, else last change.
fn born_ms(p: &Path) -> Option<u64> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.created().or_else(|_| m.modified()).ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64)
}

/// `2026-11-29T10:00:05.123Z` → ms since the epoch (UTC).
fn iso_ms(s: &str) -> Option<u64> {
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

fn stem(p: &Path) -> Option<String> {
    p.file_stem().and_then(|s| s.to_str()).map(str::to_owned)
}

/// The earliest file made inside the window whose id no other segment has.
fn earliest_born(files: Vec<PathBuf>, (from, to): (u64, u64), claimed: &[String]) -> Option<PathBuf> {
    files
        .into_iter()
        .filter(|p| stem(p).is_none_or(|s| !claimed.contains(&s)))
        .filter_map(|p| Some((born_ms(&p)?, p)))
        .filter(|(t, _)| (from..=to).contains(t))
        .min_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

/// The conversations segments already have (every terminal's): a guess never takes one.
fn claimed_natives(app: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(app.join("sessions")) else { return Vec::new() };
    rd.flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("segments.json")).ok())
        .filter_map(|t| serde_json::from_str::<Value>(&t).ok())
        .flat_map(|v| v.as_array().cloned().unwrap_or_default())
        .filter_map(|seg| seg.get("native").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned))
        .collect()
}

fn sql_str(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// A read-only SQLite URI for a path (WAL rows included, unlike `immutable`).
fn sqlite_uri(db: &Path) -> String {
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

fn sqlite(db: &Path, sql: &str) -> Vec<String> {
    if !db.is_file() {
        return Vec::new();
    }
    run_with_timeout(Command::new("sqlite3").args([sqlite_uri(db).as_str(), sql]), READ_MS)
        .map(|(_, o)| String::from_utf8_lossy(&o).lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

fn unhex(h: &str) -> Vec<u8> {
    (0..h.len() / 2).filter_map(|i| u8::from_str_radix(h.get(2 * i..2 * i + 2)?, 16).ok()).collect()
}

/// Devin's rows, read as `hex(chat_message)` so a message with line breaks stays whole.
fn devin_rows(hex: &[String]) -> Vec<String> {
    hex.iter().map(|h| String::from_utf8_lossy(&unhex(h.trim())).into_owned()).collect()
}

/// A segment's conversation in its CLI's own records: its id and where it is.
/// The segment's `native` id when known; else the conversation in its folder
/// made inside its window, earliest first.
fn find_native(home: &Path, seg: &Value, now: u64, claimed: &[String]) -> Option<(String, PathBuf)> {
    let agent = seg.get("agent").and_then(Value::as_str)?;
    let cwd = seg.get("cwd").and_then(Value::as_str).unwrap_or("");
    let native = seg.get("native").and_then(Value::as_str).filter(|s| !s.is_empty());
    let win = window(seg, now);
    match agent {
        "claude" => {
            let id = native?;
            let path = seg.get("transcript").and_then(Value::as_str).map(PathBuf::from)
                .unwrap_or_else(|| home.join(".claude/projects").join(folder_key(cwd)).join(format!("{id}.jsonl")));
            Some((id.to_owned(), path))
        }
        "codex" => {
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
            let id = meta.pointer("/payload/id").and_then(Value::as_str).map(str::to_owned)
                .or_else(|| stem(&path).and_then(|s| s.get(s.len().saturating_sub(36)..).map(str::to_owned)))?;
            Some((id, path))
        }
        "droid" => {
            let dir = home.join(".factory/sessions").join(folder_key(cwd));
            if let Some(id) = native {
                return Some((id.to_owned(), dir.join(format!("{id}.jsonl"))));
            }
            let mut files = Vec::new();
            files_under(&dir, 0, "jsonl", &mut files);
            let path = earliest_born(files, win, claimed)?;
            Some((stem(&path)?, path))
        }
        "devin" => {
            let db = home.join(".local/share/devin/cli/sessions.db");
            if let Some(id) = native {
                return Some((id.to_owned(), db));
            }
            let (from, to) = win;
            let taken = if claimed.is_empty() { String::new() } else { format!(" and id not in ({})", claimed.iter().map(|c| sql_str(c)).collect::<Vec<_>>().join(", ")) };
            let sql = format!(
                "select id from sessions where working_directory = {} and created_at * 1000 >= {from} and created_at * 1000 <= {to}{taken} order by created_at asc limit 1",
                sql_str(cwd)
            );
            let id = sqlite(&db, &sql).into_iter().next().filter(|s| !s.trim().is_empty())?;
            Some((id.trim().to_owned(), db))
        }
        "agy" | "antigravity" => {
            let dir = home.join(".gemini/antigravity-cli/conversations");
            if let Some(id) = native {
                return Some((id.to_owned(), dir.join(format!("{id}.db"))));
            }
            let mut files = Vec::new();
            files_under(&dir, 0, "db", &mut files);
            let path = earliest_born(files, win, claimed)?;
            Some((stem(&path)?, path))
        }
        _ => None,
    }
}

/// The turns of one segment from its CLI's own record, where they came from,
/// and the conversation's id; None if it can't be found.
fn segment_turns(home: &Path, seg: &Value, now: u64, claimed: &[String]) -> Option<(Vec<Turn>, String, String)> {
    let agent = seg.get("agent").and_then(Value::as_str)?;
    let (id, path) = find_native(home, seg, now, claimed)?;
    let read = || std::fs::read_to_string(&path).ok();
    let (turns, source) = match agent {
        "claude" => (claude_turns(&read()?), path.display().to_string()),
        "codex" => (codex_turns(&read()?), path.display().to_string()),
        "droid" => (droid_turns(&read()?), path.display().to_string()),
        "devin" => {
            let rows = sqlite(&path, &format!("select hex(chat_message) from message_nodes where session_id = {} order by row_id", sql_str(&id)));
            (devin_turns(&devin_rows(&rows)), format!("{} · {id}", path.display()))
        }
        "agy" | "antigravity" => {
            let mut turns = Vec::new();
            for h in sqlite(&path, "select hex(step_payload) from steps order by idx") {
                let text = protobuf_strings(&unhex(h.trim())).into_iter().filter(|s| s.chars().count() > 3).collect::<Vec<_>>().join("\n");
                if !text.trim().is_empty() {
                    turns.push(Turn { role: "agent", text: clip(&text, 4000) });
                }
            }
            (turns, path.display().to_string())
        }
        _ => return None,
    };
    Some((turns, source, id))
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

/// `11-29 14:05`, local time.
fn hm(ms: u64) -> String {
    #[cfg(unix)]
    {
        let t = (ms / 1000) as libc::time_t;
        // SAFETY: localtime_r fills the zeroed tm it is given.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return String::new();
        }
        format!("{:02}-{:02} {:02}:{:02}", tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
    }
    #[cfg(not(unix))]
    {
        // UTC: days since the epoch to a civil date.
        let s = (ms / 1000) as i64;
        let z = s.div_euclid(86_400) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        format!("{m:02}-{d:02} {:02}:{:02}", s.rem_euclid(86_400) / 3600, s.rem_euclid(3600) / 60)
    }
}

/// A terminal's whole conversation as Markdown, emails taken out.
struct History {
    md: String,
    turns: usize,
    /// Conversations found by folder and time, to write on their segments.
    found: Vec<(Value, String)>,
}

/// The whole conversation of a terminal, every segment, as Markdown.
/// `terminal_text`: herdr's history of the terminal, added for what a
/// segment's record doesn't hold (Antigravity's, a missing record).
fn history_markdown(home: &Path, terminal: &str, segs: &[Value], terminal_text: Option<&str>, now: u64, claimed: &[String]) -> History {
    let mut md = format!("# 会话历史 · {terminal}\n\n由 Steer 从各 CLI 的本地记录导出，按时间顺序。工具输出过长的部分已截断。\n");
    let mut turns_total = 0;
    let mut found = Vec::new();
    let mut need_terminal = segs.is_empty();
    for (i, seg) in segs.iter().enumerate() {
        let agent = seg.get("agent").and_then(Value::as_str).unwrap_or("");
        let name = agent_name(agent);
        let from = seg.get("started").and_then(Value::as_u64).map(hm).unwrap_or_default();
        let to = seg.get("ended").and_then(Value::as_u64).map(hm).unwrap_or_else(|| "现在".into());
        md.push_str(&format!("\n## 第 {} 段 · {name} · {from} – {to}\n\n", i + 1));
        match segment_turns(home, seg, now, claimed) {
            Some((turns, source, id)) if !turns.is_empty() => {
                if seg.get("native").and_then(Value::as_str).is_none_or(str::is_empty) {
                    found.push((seg.clone(), id));
                }
                md.push_str(&format!("来源：`{source}`\n\n"));
                turns_total += turns.iter().filter(|t| t.role == "user").count();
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
    History { md: crate::steer::scrub_emails(&md), turns: turns_total, found }
}

fn terminal_text(cx: &Ctx, terminal: &str) -> Option<String> {
    let (ok, out) = cx.core.run(&["read", terminal, "--lines", "4000"], READ_MS)?;
    ok.then(|| String::from_utf8_lossy(&out).into_owned())
}

/// The history of a terminal, with the conversations it found kept on their segments.
fn write_history(cx: &Ctx, terminal: &str, segs: &[Value], now: u64) -> History {
    let text = terminal_text(cx, terminal);
    let _claim = lock(&cx.app.join("sessions/.claim.lock"), true);
    let h = history_markdown(&cx.home, terminal, segs, text.as_deref(), now, &claimed_natives(&cx.app));
    for (seg, id) in &h.found {
        remember_native(&cx.app, terminal, seg, id, now);
    }
    h
}

/// `steer history <terminal> [--out FILE]`: writes the history and prints where.
pub fn history(args: &[String]) -> i32 {
    with_real_ctx(|cx| history_in(cx, args))
}

fn history_in(cx: &Ctx, args: &[String]) -> i32 {
    let Some(terminal) = args.first() else {
        eprintln!("usage: steer history <terminal> [--out FILE | --stats]");
        return 2;
    };
    let stats_only = args.iter().any(|a| a == "--stats");
    let segs = read_segments(&cx.app, terminal);
    let h = write_history(cx, terminal, &segs, (cx.now)());
    let tokens = estimate_tokens(&h.md);
    if stats_only {
        println!("{}", json!({ "turns": h.turns, "segments": segs.len(), "tokens": tokens }));
        return 0;
    }
    let out = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).map(PathBuf::from)
        .unwrap_or_else(|| private_dir(&cx.app, terminal).join("history.md"));
    if let Some(dir) = out.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = write_private(&out, &h.md) {
        eprintln!("steer history: {e}");
        return 1;
    }
    println!("{}", json!({ "path": out, "turns": h.turns, "segments": segs.len(), "tokens": tokens }));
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
    with_real_ctx(|cx| handoff_in(cx, args))
}

fn handoff_in(cx: &Ctx, args: &[String]) -> i32 {
    let (Some(terminal), Some(to)) = (args.first(), args.get(1)) else {
        eprintln!("usage: steer handoff <terminal> <claude|codex|agy|droid|devin> [--note TEXT]");
        return 2;
    };
    // The next agent must be able to start before the current one is ended.
    if !AGENTS.contains(&to.as_str()) {
        eprintln!("steer handoff: unknown agent {to:?}: claude, codex, agy, droid or devin");
        return 2;
    }
    if !(cx.installed)(to) {
        let why = if to == "agy" { ": Antigravity only runs through PinGate's script, ~/.local/bin/agy" } else { "" };
        eprintln!("steer handoff: {to} is not installed{why}");
        return 1;
    }
    let segs = read_segments(&cx.app, terminal);
    // A child agent's terminal has no shell to start the next one in (noted
    // before in_shell existed: the terminal's program isn't a shell).
    let in_shell = segs.last().and_then(|s| s.get("in_shell")).and_then(Value::as_bool);
    let no_shell = match in_shell {
        Some(v) => !v,
        None => cx.json(&["get", terminal, "--json"]).and_then(|d| d.pointer("/argv/0").and_then(Value::as_str).map(|a| !is_shell_name(a))).unwrap_or(false),
    };
    if no_shell {
        eprintln!("steer handoff: {terminal} runs a child agent without a shell; hand off its main session instead");
        return 2;
    }
    let note = args.iter().position(|a| a == "--note").and_then(|i| args.get(i + 1)).map(String::as_str);
    let now = (cx.now)();
    let from = segs.last().and_then(|s| s.get("agent")).and_then(Value::as_str).map(agent_name).unwrap_or("上一个 Agent");
    let h = write_history(cx, terminal, &segs, now);
    let dir = private_dir(&cx.app, terminal);
    let path = dir.join(format!("history-{now}.md"));
    if let Err(e) = write_private(&path, &h.md) {
        eprintln!("steer handoff: {e}");
        return 1;
    }
    let prompt = handoff_prompt(terminal, from, &path, h.turns, estimate_tokens(&h.md), note, &cx.cfg);
    let task = dir.join("handoff-task.md");
    if let Err(e) = write_private(&task, &crate::steer::scrub_emails(&prompt)) {
        eprintln!("steer handoff: {e}");
        return 1;
    }

    // End the agent in that terminal, back to its shell (Steer runs agents in a
    // shell that stays): stop key, then the CLI's quit keys, until the shell has it.
    let shell_has_it = || cx.json(&["get", terminal, "--json"]).is_some_and(|d| shell_has_terminal(&d));
    if !shell_has_it() {
        let _ = cx.core.run(&["interrupt", terminal], KEYS_MS);
    }
    // ctrl+c goes twice in quick succession (CLIs quit on a quick second press;
    // at a shell it is harmless). ctrl+d goes once at a time and never once the
    // shell has the terminal: a ctrl+d reaching the shell ends the terminal.
    let mut ctrl_d_unsure = false;
    'quit: for key in ["ctrl+c", "ctrl+d", "ctrl+d", "ctrl+c"] {
        if shell_has_it() {
            break;
        }
        if key == "ctrl+d" {
            if ctrl_d_unsure {
                continue;
            }
            // Gave up waiting: it may still be pressed later, so no other ctrl+d.
            ctrl_d_unsure = cx.core.run(&["keys", terminal, key], KEYS_MS).is_none();
        } else {
            let _ = cx.core.run(&["keys", terminal, key], KEYS_MS);
            (cx.sleep)(250);
            if shell_has_it() {
                break;
            }
            let _ = cx.core.run(&["keys", terminal, key], KEYS_MS);
        }
        for _ in 0..6 {
            (cx.sleep)(300);
            if shell_has_it() {
                break 'quit;
            }
        }
    }
    if !shell_has_it() {
        eprintln!("steer handoff: the agent in {terminal} did not exit; the history is at {}", path.display());
        return 1;
    }
    let line = format!("{} run {} --task-file {}", shell_word(&cx.shim), shell_word(to), shell_word(&task.to_string_lossy()));
    if cx.ok(&["send", terminal, &line], SEND_MS) {
        println!("{}", json!({ "terminal": terminal, "to": to, "history": path, "turns": h.turns }));
        0
    } else {
        eprintln!("steer handoff: could not start {to} in {terminal}");
        1
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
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
        let h = history_markdown(Path::new("/nonexistent-steer-home"), "t9", &[], Some("$ ls\nREADME.md"), NOW, &[]);
        assert_eq!(h.turns, 0);
        assert!(h.md.contains("## 终端记录（herdr）") && h.md.contains("README.md"));
    }

    // ---- seams ----------------------------------------------------------

    const NOW: u64 = 1_800_000_000_000;

    type Answer = Box<dyn Fn(&[String], &[Vec<String>]) -> Option<(bool, Vec<u8>)>>;

    /// A core that answers from a function of the call and the calls before it.
    struct Fake {
        calls: RefCell<Vec<Vec<String>>>,
        answer: Answer,
    }

    impl Core for Fake {
        fn run(&self, args: &[&str], _timeout_ms: u64) -> Option<(bool, Vec<u8>)> {
            let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            let r = (self.answer)(&a, &self.calls.borrow());
            self.calls.borrow_mut().push(a);
            r
        }
    }

    fn fake(answer: impl Fn(&[String], &[Vec<String>]) -> Option<(bool, Vec<u8>)> + 'static) -> Fake {
        Fake { calls: RefCell::new(Vec::new()), answer: Box::new(answer) }
    }

    fn ok_json(v: &Value) -> Option<(bool, Vec<u8>)> {
        Some((true, v.to_string().into_bytes()))
    }

    fn temp(name: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let d = std::env::temp_dir().join(format!("steer-archive-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn ctx<'a>(app: &Path, home: &Path, core: &'a dyn Core, alive: bool, cfg: Value) -> Ctx<'a> {
        Ctx {
            app: app.to_path_buf(),
            home: home.to_path_buf(),
            shim: "/app/bin/steer".into(),
            cfg,
            core,
            now: Box::new(|| NOW),
            sleep: Box::new(|_: u64| {}),
            alive: Box::new(move |_: u32, _: Option<u64>| Some(alive)),
            installed: Box::new(|_: &str| true),
        }
    }

    fn write_segs(app: &Path, terminal: &str, segs: &Value) {
        let d = dir_of(app, terminal);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("segments.json"), segs.to_string()).unwrap();
    }

    fn hexed(s: &str) -> String {
        s.bytes().map(|b| format!("{b:02X}")).collect()
    }

    struct Resumed {
        calls: Vec<Vec<String>>,
        segs: Vec<Value>,
        out: Option<Vec<Value>>,
    }

    /// `steer resume` over one terminal `t1` (or `addr`) holding `seg`, core reporting `get`.
    fn resume_case(addr: &str, seg: Value, get: Value, alive: bool, cfg: Value, args: &[&str]) -> Resumed {
        let app = temp("resume");
        write_segs(&app, addr, &json!([seg]));
        let a = addr.to_owned();
        let core = fake(move |args, _| match args[0].as_str() {
            "ls" => ok_json(&json!({ "terminals": [{ "address": a, "state": "live" }] })),
            "get" => ok_json(&get),
            _ => Some((true, Vec::new())),
        });
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let out = resume_in(&ctx(&app, &app, &core, alive, cfg), &args).map(|r| r.resumed);
        let segs = read_segments(&app, addr);
        let _ = std::fs::remove_dir_all(&app);
        Resumed { calls: core.calls.into_inner(), segs, out }
    }

    fn sends(calls: &[Vec<String>]) -> Vec<String> {
        calls.iter().filter(|c| c[0] == "send").map(|c| c[2].clone()).collect()
    }

    fn open_seg() -> Value {
        json!({ "agent": "codex", "cwd": "/", "started": NOW - 600_000, "ended": null, "shell": 42, "shell_start": 7, "in_shell": true, "native": "x1" })
    }

    fn at_shell_off() -> Value {
        json!({ "foreground": null, "labels": { "revive.auto": "off" } })
    }

    #[test]
    fn resume_decides_quit_vs_lost() {
        // The shell that ran the agent is still there: the person quit it.
        let r = resume_case("t1", open_seg(), at_shell_off(), true, Value::Null, &["--auto"]);
        assert!(sends(&r.calls).is_empty());
        assert_eq!(r.segs[0]["ended"], json!(NOW));

        // Its shell is gone (core crash, reboot): typed back, in its folder, through the shim.
        let r = resume_case("t1", open_seg(), at_shell_off(), false, Value::Null, &["--auto"]);
        assert_eq!(sends(&r.calls), ["cd '/' && '/app/bin/steer' run 'codex' --resume"]);
        assert_eq!(r.segs[0]["resume_tries"], json!(1));
        assert_eq!(r.segs[0]["resume_sent"], json!(NOW));
        assert!(r.segs[0]["ended"].is_null());
        assert_eq!(r.out.unwrap().len(), 1);
        assert!(!r.calls.iter().any(|c| c[0] == "label"), "already off");

        // No shell noted: a quit can't be told from a loss.
        let mut s = open_seg();
        s.as_object_mut().unwrap().remove("shell");
        let r = resume_case("t1", s, at_shell_off(), false, Value::Null, &[]);
        assert!(sends(&r.calls).is_empty() && r.segs[0]["ended"].is_null());

        // Tried a moment ago, by `steer run --resume` or by a resume still on its way.
        for key in ["resumed", "resume_sent"] {
            let mut s = open_seg();
            s[key] = json!(NOW - 1000);
            let r = resume_case("t1", s, at_shell_off(), false, Value::Null, &[]);
            assert!(sends(&r.calls).is_empty(), "{key}");
        }
        let mut s = open_seg();
        s["resume_sent"] = json!(NOW - 200_000);
        assert_eq!(sends(&resume_case("t1", s, at_shell_off(), false, Value::Null, &[]).calls).len(), 1, "long ago");

        // The agent (or anything) runs there.
        let r = resume_case("t1", open_seg(), json!({ "foreground": { "name": "codex" }, "labels": { "revive.auto": "off" } }), false, Value::Null, &[]);
        assert!(sends(&r.calls).is_empty() && r.segs[0]["ended"].is_null());

        // Another machine's terminal: not touched.
        let r = resume_case("m/t2", open_seg(), at_shell_off(), false, Value::Null, &[]);
        assert!(!r.calls.iter().any(|c| c[0] != "ls"), "{:?}", r.calls);

        // Ended: nothing to bring back.
        let mut s = open_seg();
        s["ended"] = json!(NOW - 1000);
        let r = resume_case("t1", s, at_shell_off(), false, Value::Null, &[]);
        assert!(!r.calls.iter().any(|c| c[0] == "get" || c[0] == "send"));

        // A terminal without Revive's switch gets it.
        let r = resume_case("t1", open_seg(), json!({ "foreground": null, "labels": {} }), true, Value::Null, &[]);
        assert!(r.calls.iter().any(|c| c == &["label", "t1", "revive.auto=off"]));

        // Another terminal now has the address: ended, not resumed.
        let mut s = open_seg();
        s["terminal_created"] = json!(5);
        let r = resume_case("t1", s, json!({ "foreground": null, "created_ms": 6, "labels": { "revive.auto": "off" } }), false, Value::Null, &[]);
        assert!(sends(&r.calls).is_empty());
        assert_eq!(r.segs[0]["ended"], json!(NOW));

        // Switched off: `--auto` asks core nothing.
        let r = resume_case("t1", open_seg(), at_shell_off(), false, json!({ "archive": { "auto_resume": false } }), &["--auto"]);
        assert!(r.calls.is_empty() && r.segs[0]["ended"].is_null());
    }

    #[test]
    fn resume_types_once_and_leaves_unlisted_terminals() {
        let app = temp("resume-once");
        write_segs(&app, "t1", &json!([open_seg()]));
        write_segs(&app, "t9", &json!([open_seg()])); // not listed (yet)
        let core = fake(|args, _| match args[0].as_str() {
            "ls" => ok_json(&json!({ "terminals": [{ "address": "t1", "state": "live" }] })),
            "get" => ok_json(&at_shell_off()),
            _ => Some((true, Vec::new())),
        });
        let cx = ctx(&app, &app, &core, false, Value::Null);
        resume_in(&cx, &[]).unwrap();
        resume_in(&cx, &[]).unwrap();
        assert_eq!(sends(&core.calls.borrow()).len(), 1, "the second poll must not type it again");
        assert!(read_segments(&app, "t9")[0]["ended"].is_null(), "missing from the list is not finished");
        assert!(read_segments(&app, "t1")[0]["ended"].is_null());
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn segments_start_resume_end_and_note_native() {
        let app = temp("segs");
        let o = Origin { shell: Some(10), shell_start: Some(99), terminal_created: Some(5), in_shell: Some(true), ..Default::default() };
        start_segment_in(&app, "t1", "claude", "/w", Some("c1"), &o, 1000);
        start_segment_in(&app, "t1", "codex", "/w", None, &o, 2000);
        let s = read_segments(&app, "t1");
        assert_eq!(s.len(), 2);
        assert_eq!(s[0]["ended"], json!(2000));
        assert_eq!((s[1]["shell"].clone(), s[1]["shell_start"].clone(), s[1]["terminal_created"].clone()), (json!(10), json!(99), json!(5)));

        note_native_in(&app, "t1", "claude", "zzz", None, 2500); // not the open agent
        note_native_in(&app, "t1", "codex", "x1", None, 2500);
        let s = read_segments(&app, "t1");
        assert_eq!((s[0]["native"].clone(), s[1]["native"].clone()), (json!("c1"), json!("x1")));

        // Only the same agent goes on with the last conversation.
        assert_eq!(resume_native_in(&app, &app, "t1", "codex", 3000).as_deref(), Some("x1"));
        assert_eq!(resume_native_in(&app, &app, "t1", "claude", 3000), None);

        end_segment_in(&app, "t1", 3000);
        let o2 = Origin { shell: Some(11), shell_start: Some(100), terminal_created: Some(5), in_shell: Some(true), ..Default::default() };
        resumed_segment_in(&app, "t1", "codex", "/w", None, &o2, 4000);
        let s = read_segments(&app, "t1");
        assert_eq!(s.len(), 2);
        assert!(s[1]["ended"].is_null());
        assert_eq!((s[1]["resumed"].clone(), s[1]["shell"].clone()), (json!(4000), json!(11)));

        // Another agent resumed here: a segment of its own.
        resumed_segment_in(&app, "t1", "devin", "/w", None, &o2, 5000);
        let s = read_segments(&app, "t1");
        assert_eq!(s.len(), 3);
        assert_eq!((s[1]["ended"].clone(), s[2]["agent"].clone(), s[2]["native"].clone()), (json!(5000), json!("devin"), Value::Null));

        // A file that doesn't parse is kept aside, not written over.
        std::fs::write(dir_of(&app, "t1").join("segments.json"), "{ not json").unwrap();
        start_segment_in(&app, "t1", "droid", "/w", None, &o, 6000);
        assert_eq!(read_segments(&app, "t1").len(), 1);
        assert_eq!(std::fs::read_to_string(dir_of(&app, "t1").join("segments.json.corrupt-6000")).unwrap(), "{ not json");
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn codex_native_id_from_matching_rollout() {
        let home = temp("codex");
        let app = home.join("app");
        let day = home.join(".codex/sessions/2026/11/29");
        std::fs::create_dir_all(&day).unwrap();
        let rollout = |id: &str, cwd: &str, ts: &str| {
            let p = day.join(format!("rollout-2026-11-29T10-00-00-{id}.jsonl"));
            let meta = json!({ "type": "session_meta", "payload": { "id": id, "cwd": cwd, "timestamp": ts } });
            std::fs::write(&p, format!("{meta}\n")).unwrap();
            p
        };
        rollout("aaaa", "/w", "2026-11-29T09:59:00.000Z"); // before
        rollout("bbbb", "/w", "2026-11-29T10:00:05.000Z"); // the first inside
        let c = rollout("cccc", "/w", "2026-11-29T10:00:30.000Z"); // later inside
        rollout("dddd", "/other", "2026-11-29T10:00:01.000Z"); // another folder
        rollout("eeee", "/w", "2026-11-29T10:05:00.000Z"); // after it ended
        let started = iso_ms("2026-11-29T10:00:00Z").unwrap();
        write_segs(&app, "t1", &json!([{ "agent": "codex", "cwd": "/w", "started": started, "ended": started + 60_000, "native": null }]));
        assert_eq!(resume_native_in(&app, &home, "t1", "codex", NOW).as_deref(), Some("bbbb"));
        assert_eq!(read_segments(&app, "t1")[0]["native"], json!("bbbb"), "kept, never guessed again");
        // Another terminal's segment in the same window doesn't take t1's conversation.
        write_segs(&app, "t5", &json!([{ "agent": "codex", "cwd": "/w", "started": started + 1000, "ended": null, "native": null }]));
        assert_eq!(resume_native_in(&app, &home, "t5", "codex", NOW).as_deref(), Some("cccc"));
        let seg = json!({ "agent": "codex", "cwd": "/w", "started": started, "native": "cccc" });
        assert_eq!(find_native(&home, &seg, NOW, &[]), Some(("cccc".to_owned(), c)));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn devin_messages_with_line_breaks_stay_whole() {
        let escaped = r#"{"role":"user","content":"第一行\n第二行"}"#;
        let pretty = serde_json::to_string_pretty(&json!({ "role": "assistant", "content": "好的\n\n继续", "tool_calls": [] })).unwrap();
        assert!(pretty.contains('\n'));
        let turns = devin_turns(&devin_rows(&[hexed(escaped), format!("{}\n", hexed(&pretty))]));
        assert_eq!(turns, [Turn { role: "user", text: "第一行\n第二行".into() }, Turn { role: "agent", text: "好的\n\n继续".into() }]);
    }

    fn handoff_core(gets_after_ctrl_d: usize) -> Fake {
        fake(move |args, before| match args[0].as_str() {
            "get" => {
                let pressed = before.iter().position(|c| c == &["keys", "t1", "ctrl+d"]);
                let gets = pressed.map_or(0, |i| before[i..].iter().filter(|c| c[0] == "get").count() + 1);
                let shell = pressed.is_some() && gets >= gets_after_ctrl_d;
                ok_json(&if shell { json!({ "foreground": { "name": "-zsh" } }) } else { json!({ "foreground": { "name": "claude" } }) })
            }
            "read" => Some((true, b"signed in as me@mail.example.io\n".to_vec())),
            _ => Some((true, Vec::new())),
        })
    }

    #[test]
    fn handoff_quits_without_double_ctrl_d_then_sends_task_file() {
        for slow in [1, 3] {
            let app = temp("handoff");
            write_segs(&app, "t1", &json!([{ "agent": "claude", "cwd": "/w", "started": NOW - 1000, "ended": null }]));
            let core = handoff_core(slow);
            let args: Vec<String> = ["t1", "codex"].iter().map(|s| s.to_string()).collect();
            assert_eq!(handoff_in(&ctx(&app, &app, &core, true, Value::Null), &args), 0);
            let calls = core.calls.into_inner();
            let d = calls.iter().position(|c| c == &["keys", "t1", "ctrl+d"]).expect("one ctrl+d");
            assert_eq!(calls.iter().filter(|c| c[0] == "keys" && c[2] == "ctrl+d").count(), 1, "{calls:?}");
            assert!(!calls[d + 1..].iter().any(|c| c[0] == "keys"), "nothing pressed once the shell has it");
            let task = dir_of(&app, "t1").join("handoff-task.md");
            assert_eq!(sends(&calls), [format!("'/app/bin/steer' run 'codex' --task-file '{}'", task.display())]);
            assert!(std::fs::read_to_string(&task).unwrap().contains("先完整阅读"));
            let _ = std::fs::remove_dir_all(&app);
        }
    }

    #[test]
    fn handoff_rejects_unknown_agent_before_quitting() {
        let app = temp("handoff-reject");
        let core = handoff_core(1);
        let args = |to: &str| vec!["t1".to_owned(), to.to_owned()];
        assert_eq!(handoff_in(&ctx(&app, &app, &core, true, Value::Null), &args("gemini; rm -rf ~")), 2);
        // Antigravity only through PinGate's script, missing in this home.
        let mut cx = ctx(&app, &app, &core, true, Value::Null);
        let home = app.clone();
        cx.installed = Box::new(move |a: &str| installed(&Value::Null, &home, a));
        assert_eq!(handoff_in(&cx, &args("agy")), 1);
        assert!(core.calls.borrow().is_empty(), "nothing quit, nothing written");
        assert!(!dir_of(&app, "t1").exists());
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn history_files_have_no_emails() {
        let home = temp("emails");
        let app = home.join("app");
        let proj = home.join(".claude/projects").join(folder_key("/w"));
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::write(proj.join("s1.jsonl"), r#"{"type":"user","message":{"role":"user","content":"mail a.b@corp.example.com the report; push git@github.com:org/repo.git, bump react@18.2.0 and @scope/pkg@1.2.3, add icon@2x.png"}}"#).unwrap();
        // The agy segment has no record here: herdr's terminal text is added, email and all.
        write_segs(&app, "t1", &json!([
            { "agent": "claude", "cwd": "/w", "started": NOW - 9000, "ended": NOW - 5000, "native": "s1" },
            { "agent": "agy", "cwd": "/w", "started": NOW - 5000, "ended": null }
        ]));
        let core = handoff_core(1);
        let cx = ctx(&app, &home, &core, true, Value::Null);
        let out = home.join("preview.md");
        assert_eq!(history_in(&cx, &["t1".into(), "--out".into(), out.to_string_lossy().into_owned()]), 0);
        assert_eq!(handoff_in(&cx, &["t1".into(), "codex".into(), "--note".into(), "cc x@y.io".into()]), 0);
        let mut files = vec![out];
        files.extend(std::fs::read_dir(dir_of(&app, "t1")).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "md")));
        assert!(files.len() >= 3, "{files:?}");
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap();
            for email in ["a.b@corp.example.com", "me@mail.example.io", "x@y.io"] {
                assert!(!text.contains(email), "{}: {text}", f.display());
            }
            assert!(text.contains('…'), "{}", f.display());
            if text.contains("the report") {
                for keep in ["git@github.com:org/repo.git", "react@18.2.0", "@scope/pkg@1.2.3", "icon@2x.png"] {
                    assert!(text.contains(keep), "{keep} in {}", f.display());
                }
            }
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn times_and_uris_need_no_system_tools() {
        let t = hm(NOW);
        assert_eq!((t.chars().count(), t.chars().nth(2), t.chars().nth(5), t.chars().nth(8)), (11, Some('-'), Some(' '), Some(':')), "{t}");
        assert_eq!(iso_ms("1970-01-01T00:00:01.5Z"), Some(1500));
        assert_eq!(iso_ms("2000-03-01T00:00:00Z"), Some(951_868_800_000));
        assert_eq!(sqlite_uri(Path::new("/a b/x?y#.db")), "file:/a%20b/x%3Fy%23.db?mode=ro");
        assert_eq!(resume_line("/s/steer", "codex", "/it's"), r#"cd '/it'\''s' && '/s/steer' run 'codex' --resume"#);
    }

    #[test]
    fn a_lost_child_rerun_by_core_resumes_but_a_quit_one_starts_afresh() {
        let app = temp("rerun");
        let was = Origin { shell: Some(40), shell_start: Some(1), terminal_created: Some(5), in_shell: Some(false), ..Default::default() };
        let now = Origin { shell: Some(41), shell_start: Some(2), terminal_created: Some(5), in_shell: Some(false), ..Default::default() };
        start_segment_in(&app, "t3", "codex", "/w", Some("x1"), &was, 1000);
        let dead = |_: u32, _: Option<u64>| Some(false);
        let alive = |_: u32, _: Option<u64>| Some(true);
        assert!(rerun_after_loss_in(&app, "t3", "codex", &now, &dead), "core re-ran the lost child's command");
        assert!(!rerun_after_loss_in(&app, "t3", "codex", &now, &alive), "the agent's parent still runs");
        assert!(!rerun_after_loss_in(&app, "t3", "droid", &now, &dead), "another agent starts afresh");
        assert!(!rerun_after_loss_in(&app, "t3", "codex", &was, &dead), "the same parent again");
        let other = Origin { terminal_created: Some(6), ..now.clone() };
        assert!(!rerun_after_loss_in(&app, "t3", "codex", &other, &dead), "a new terminal with the old address");
        let kept = Origin { keep: Some(true), ..now.clone() };
        assert!(!rerun_after_loss_in(&app, "t3", "codex", &kept, &dead), "core gives a kept terminal a shell, never re-runs");
        end_segment_in(&app, "t3", 2000); // quit: run again by hand
        assert!(!rerun_after_loss_in(&app, "t3", "codex", &now, &dead));
        assert!(!rerun_after_loss_in(&app, "t9", "codex", &now, &dead), "nothing recorded");
        // In a shell, what a person types runs as typed, even right after a crash.
        let typed_was = Origin { in_shell: Some(true), ..was.clone() };
        let typed_now = Origin { in_shell: Some(true), ..now.clone() };
        start_segment_in(&app, "t4", "claude", "/w", Some("c1"), &typed_was, 1000);
        assert!(!rerun_after_loss_in(&app, "t4", "claude", &typed_now, &dead), "steer run claude --task typed by hand");
        assert!(!rerun_after_loss_in(&app, "t4", "claude", &now, &dead), "the old segment was a shell's");
        let _ = std::fs::remove_dir_all(&app);

        // resume never types into a terminal with no shell of its own.
        let mut s = open_seg();
        s["in_shell"] = json!(false);
        let r = resume_case("t1", s, at_shell_off(), false, Value::Null, &[]);
        assert!(sends(&r.calls).is_empty() && r.segs[0]["ended"].is_null());
        assert!(is_shell_name("-zsh") && is_shell_name("/bin/bash\n") && !is_shell_name("herdr-core"));
    }


    #[test]
    fn resume_gives_up_and_leaves_what_it_cannot_tell() {
        // Typed twice without the agent coming back: ended, marked.
        let mut s = open_seg();
        s["resume_tries"] = json!(2);
        let r = resume_case("t1", s, at_shell_off(), false, Value::Null, &[]);
        assert!(sends(&r.calls).is_empty());
        assert_eq!((r.segs[0]["ended"].clone(), r.segs[0]["unresumable"].clone()), (json!(NOW), json!(true)));
        // Its folder is gone.
        let mut s = open_seg();
        s["cwd"] = json!("/nonexistent-steer-folder");
        let r = resume_case("t1", s, at_shell_off(), false, Value::Null, &[]);
        assert!(sends(&r.calls).is_empty() && r.segs[0]["unresumable"] == json!(true));
        // A shell that reads `cd … && …` differently.
        let r = resume_case("t1", open_seg(), json!({ "foreground": { "name": "nu" }, "labels": { "revive.auto": "off" } }), false, Value::Null, &[]);
        assert!(sends(&r.calls).is_empty() && r.segs[0]["ended"].is_null());
        // Noted before in_shell existed: typed only where the terminal runs a shell.
        let mut s = open_seg();
        s.as_object_mut().unwrap().remove("in_shell");
        let child = json!({ "foreground": null, "argv": ["/a/bin/steer", "run", "codex"], "labels": { "revive.auto": "off" } });
        assert!(sends(&resume_case("t1", s.clone(), child, false, Value::Null, &[]).calls).is_empty());
        let shell = json!({ "foreground": null, "argv": ["/bin/zsh", "-lic"], "labels": { "revive.auto": "off" } });
        assert_eq!(sends(&resume_case("t1", s, shell, false, Value::Null, &[]).calls).len(), 1);

        // The shell runs but its start time can't be read: neither ended nor typed.
        let app = temp("unknown");
        write_segs(&app, "t1", &json!([open_seg()]));
        let core = fake(|args, _| match args[0].as_str() {
            "ls" => ok_json(&json!({ "terminals": [{ "address": "t1" }] })),
            "get" => ok_json(&at_shell_off()),
            _ => Some((true, Vec::new())),
        });
        let mut cx = ctx(&app, &app, &core, false, Value::Null);
        cx.alive = Box::new(|_: u32, _: Option<u64>| None);
        resume_in(&cx, &[]).unwrap();
        assert!(sends(&core.calls.borrow()).is_empty() && read_segments(&app, "t1")[0]["ended"].is_null());
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn an_agent_quit_before_vim_is_not_brought_back() {
        for agent_alive in [false, true] {
            let app = temp("vim");
            let mut s = open_seg();
            s["agent_pid"] = json!(77);
            s["agent_start"] = json!(8);
            write_segs(&app, "t1", &json!([s]));
            let core = fake(|args, _| match args[0].as_str() {
                "ls" => ok_json(&json!({ "terminals": [{ "address": "t1" }] })),
                "get" => ok_json(&json!({ "foreground": { "name": "vim" }, "labels": { "revive.auto": "off" } })),
                _ => Some((true, Vec::new())),
            });
            let mut cx = ctx(&app, &app, &core, true, Value::Null);
            cx.alive = Box::new(move |pid: u32, _: Option<u64>| Some(pid == 42 || agent_alive));
            resume_in(&cx, &[]).unwrap();
            let ended = !read_segments(&app, "t1")[0]["ended"].is_null();
            // Agent gone, its shell running vim: quit. Agent alive (its editor in front): still there.
            assert_eq!(ended, !agent_alive);
            let _ = std::fs::remove_dir_all(&app);
        }
    }

    #[test]
    fn only_terminals_core_lists_as_finished_are_ended() {
        for (all, ended) in [(json!([]), false), (json!([{ "address": "t1", "state": "live" }]), false), (json!([{ "address": "t9", "state": "finished" }]), true)] {
            let app = temp("finished");
            write_segs(&app, "t9", &json!([open_seg()]));
            let core = fake(move |args, _| match args.get(1).map(String::as_str) {
                Some("--all") => ok_json(&json!({ "terminals": all })),
                _ => ok_json(&json!({ "terminals": [] })),
            });
            resume_in(&ctx(&app, &app, &core, false, Value::Null), &[]).unwrap();
            assert_eq!(!read_segments(&app, "t9")[0]["ended"].is_null(), ended);
            let _ = std::fs::remove_dir_all(&app);
        }
    }

    #[test]
    fn segments_survive_writers_at_the_same_time() {
        let app = temp("threads");
        let writers: Vec<_> = (0..2)
            .map(|w| {
                let app = app.clone();
                std::thread::spawn(move || {
                    for i in 0..40 {
                        start_segment_in(&app, "t1", &format!("a{w}-{i}"), "/w", None, &Origin::default(), 1000 + i);
                    }
                })
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }
        assert_eq!(read_segments(&app, "t1").len(), 80);
        let leftovers = std::fs::read_dir(dir_of(&app, "t1")).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).count();
        assert_eq!(leftovers, 0);
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn handoff_refuses_a_missing_cli_or_a_child_terminal() {
        let app = temp("handoff-refuse");
        let core = handoff_core(1);
        let mut cx = ctx(&app, &app, &core, true, Value::Null);
        cx.installed = Box::new(|a: &str| a != "devin");
        assert_eq!(handoff_in(&cx, &["t1".into(), "devin".into()]), 1);
        let mut s = open_seg();
        s["in_shell"] = json!(false);
        write_segs(&app, "t1", &json!([s]));
        assert_eq!(handoff_in(&cx, &["t1".into(), "codex".into()]), 2);
        assert!(core.calls.borrow().is_empty());
        assert!(!installed(&Value::Null, &app, "agy"), "agy only through ~/.local/bin/agy");
        assert!(!installed(&json!({ "agents": { "codex": { "path": "/nonexistent/codex" } } }), &app, "codex"));
        let _ = std::fs::remove_dir_all(&app);
    }


    #[test]
    fn the_watcher_ends_only_a_quit_agent_of_its_own_segment() {
        let app = temp("watcher");
        let o = Origin { agent_pid: Some(500), ..Default::default() };
        let started = start_segment_in(&app, "t1", "codex", "/w", Some("x1"), &o, 1000);
        after_agent_exit(&app, "t1", started, 500, Some(false), 2000); // core crash: kept for resume
        after_agent_exit(&app, "t1", started, 500, None, 2000); // can't tell: kept
        assert!(read_segments(&app, "t1")[0]["ended"].is_null());
        after_agent_exit(&app, "t1", started, 501, Some(true), 2000); // another agent process
        after_agent_exit(&app, "t1", started + 1, 500, Some(true), 2000); // another segment
        assert!(read_segments(&app, "t1")[0]["ended"].is_null());
        after_agent_exit(&app, "t1", started, 500, Some(true), 2000); // quit, shell still there
        assert_eq!(read_segments(&app, "t1")[0]["ended"], json!(2000));

        // A manual --resume reopens it, clearing what resume noted; a decision about the old run doesn't end it.
        with_segments(&app, "t1", 2100, |segs| {
            segs[0]["unresumable"] = json!(true);
            segs[0]["resume_sent"] = json!(2050);
            segs[0]["resume_tries"] = json!(2);
            (true, ())
        });
        let o2 = Origin { agent_pid: Some(600), ..Default::default() };
        assert_eq!(resumed_segment_in(&app, "t1", "codex", "/w", None, &o2, 3000), started);
        let seg = read_segments(&app, "t1")[0].clone();
        assert!(seg.get("unresumable").is_none() && seg.get("resume_sent").is_none() && seg["resume_tries"] == json!(0) && seg["ended"].is_null());
        after_agent_exit(&app, "t1", started, 500, Some(true), 4000);
        assert!(read_segments(&app, "t1")[0]["ended"].is_null());
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn resume_never_takes_a_conversation_it_cannot_name() {
        let mut s = open_seg();
        s["agent"] = json!("devin");
        s["native"] = Value::Null;
        let r = resume_case("t1", s, at_shell_off(), false, Value::Null, &[]);
        assert!(sends(&r.calls).is_empty());
        assert_eq!((r.segs[0]["ended"].clone(), r.segs[0]["unresumable"].clone()), (json!(NOW), json!(true)));
    }

    #[test]
    fn handoff_checks_legacy_child_terminals_and_strict_shells() {
        let app = temp("handoff-legacy");
        write_segs(&app, "t1", &json!([{ "agent": "codex", "cwd": "/w", "started": NOW - 1000, "ended": null }]));
        let core = fake(|args, _| match args[0].as_str() {
            "get" => ok_json(&json!({ "foreground": null, "argv": ["/app/bin/steer", "run", "codex", "--child"] })),
            _ => Some((true, Vec::new())),
        });
        assert_eq!(handoff_in(&ctx(&app, &app, &core, true, Value::Null), &["t1".into(), "claude".into()]), 2);
        assert!(!core.calls.borrow().iter().any(|c| c[0] == "keys" || c[0] == "interrupt" || c[0] == "send"));
        assert!(shell_has_terminal(&json!({ "foreground": { "name": "-zsh" } })));
        assert!(shell_has_terminal(&json!({ "foreground": null, "argv": ["/bin/zsh", "-lic"] })));
        assert!(!shell_has_terminal(&json!({ "state": "finished", "foreground": null, "argv": ["/bin/zsh", "-lic"] })));
        assert!(!shell_has_terminal(&json!({ "foreground": null })));
        assert!(!shell_has_terminal(&json!({ "foreground": { "name": "claude" } })));
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn resume_rolls_back_on_failed_send_and_defers_while_holder_restarts() {
        let app = temp("resume-rollback");
        write_segs(&app, "t1", &json!([open_seg()]));
        // 1. Terminal not live or pid null during restart: deferred without marking resume_sent.
        let restarting = fake(|args, _| match args[0].as_str() {
            "ls" => ok_json(&json!({ "terminals": [{ "address": "t1", "state": "live" }] })),
            "get" => ok_json(&json!({ "state": "live", "pid": null, "foreground": null, "labels": { "revive.auto": "off" } })),
            _ => Some((true, Vec::new())),
        });
        let rep = resume_in(&ctx(&app, &app, &restarting, false, Value::Null), &["--auto".into()]).unwrap();
        assert!(rep.retry && rep.resumed.is_empty());
        let seg = read_segments(&app, "t1")[0].clone();
        assert!(seg.get("resume_sent").is_none() && seg.get("resume_tries").is_none());

        // 2. hc send fails transiently: resume_sent / resume_tries rolled back and retry=true.
        let failing = fake(|args, _| match args[0].as_str() {
            "ls" => ok_json(&json!({ "terminals": [{ "address": "t1", "state": "live" }] })),
            "get" => ok_json(&json!({ "state": "live", "pid": 999, "foreground": null, "labels": { "revive.auto": "off" } })),
            "send" => Some((false, Vec::new())),
            _ => Some((true, Vec::new())),
        });
        let rep = resume_in(&ctx(&app, &app, &failing, false, Value::Null), &["--auto".into()]).unwrap();
        assert!(rep.retry && rep.resumed.is_empty());
        let seg = read_segments(&app, "t1")[0].clone();
        assert!(seg.get("resume_sent").is_none() && seg.get("resume_tries").is_none());

        // 3. Next pass when core is ready: succeeds!
        let ready = fake(|args, _| match args[0].as_str() {
            "ls" => ok_json(&json!({ "terminals": [{ "address": "t1", "state": "live" }] })),
            "get" => ok_json(&json!({ "state": "live", "pid": 999, "foreground": null, "labels": { "revive.auto": "off" } })),
            _ => Some((true, Vec::new())),
        });
        let rep = resume_in(&ctx(&app, &app, &ready, false, Value::Null), &["--auto".into()]).unwrap();
        assert!(!rep.retry && rep.resumed.len() == 1);
        assert_eq!(sends(&ready.calls.borrow()).len(), 1);
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn resume_respawns_holder_lost_child_with_native_id() {
        let app = temp("resume-child");
        let mut child_seg = open_seg();
        child_seg["in_shell"] = json!(false);
        child_seg["agent"] = json!("droid");
        child_seg["native"] = json!("child-conv-1");
        write_segs(&app, "t4d", &json!([child_seg]));

        // Parent live, child finished with reason=holder_lost: respawned via hc run with --resume-id.
        let core = fake(|args, _| match args[0].as_str() {
            "ls" if args.get(1).map(String::as_str) == Some("--all") => ok_json(&json!({
                "terminals": [
                    { "address": "t13", "state": "live" },
                    { "address": "t4d", "state": "finished", "reason": "holder_lost", "parent": "t13", "name": "droid-sub", "cwd": "/" }
                ]
            })),
            "ls" => ok_json(&json!({ "terminals": [{ "address": "t13", "state": "live" }] })),
            _ => Some((true, Vec::new())),
        });
        let rep = resume_in(&ctx(&app, &app, &core, false, Value::Null), &["--auto".into()]).unwrap();
        assert!(!rep.retry && rep.resumed.len() == 1);
        let calls = core.calls.into_inner();
        let run = calls.iter().find(|c| c[0] == "run").expect("hc run spawned lost child");
        assert!(run.windows(2).any(|w| w == ["--parent", "t13"]), "{run:?}");
        assert!(run.windows(2).any(|w| w == ["--name", "droid-sub"]), "{run:?}");
        assert!(run.windows(2).any(|w| w == ["--resume-id", "child-conv-1"]), "{run:?}");
        assert!(run.iter().any(|a| a == "--child"), "{run:?}");
        let seg = read_segments(&app, "t4d")[0].clone();
        assert!(!seg["ended"].is_null() && seg["resumed_child"] == json!(true));
        let _ = std::fs::remove_dir_all(&app);
    }

    #[test]
    fn crash_resume_needed_detects_pid_change_and_holder_lost() {
        let mut prev_pids = HashMap::new();
        let mut prev_lost = HashSet::new();
        let mut first = true;
        let base = vec![json!({ "address": "t1", "state": "live", "pid": 100 })];
        assert!(crash_resume_needed(&mut prev_pids, &mut prev_lost, &base, false, &mut first), "triggers once at startup");
        assert!(!crash_resume_needed(&mut prev_pids, &mut prev_lost, &base, false, &mut first), "no change -> no trigger");
        // Normal new terminal created: no existing pid changed, not holder_lost.
        let with_new = vec![
            json!({ "address": "t1", "state": "live", "pid": 100 }),
            json!({ "address": "t2", "state": "live", "pid": 200 }),
        ];
        assert!(!crash_resume_needed(&mut prev_pids, &mut prev_lost, &with_new, false, &mut first));
        // Core crash: existing terminal loses pid (null), then comes back with new pid.
        let lost = vec![
            json!({ "address": "t1", "state": "live", "pid": null }),
            json!({ "address": "t2", "state": "live", "pid": 200 }),
        ];
        assert!(crash_resume_needed(&mut prev_pids, &mut prev_lost, &lost, false, &mut first));
        let back = vec![
            json!({ "address": "t1", "state": "live", "pid": 300 }),
            json!({ "address": "t2", "state": "live", "pid": 200 }),
        ];
        assert!(crash_resume_needed(&mut prev_pids, &mut prev_lost, &back, false, &mut first));
        assert!(!crash_resume_needed(&mut prev_pids, &mut prev_lost, &back, false, &mut first));
        // Child agent finishes with holder_lost: triggers once.
        let child_lost = vec![
            json!({ "address": "t1", "state": "live", "pid": 300 }),
            json!({ "address": "t2", "state": "live", "pid": 200 }),
            json!({ "address": "t3", "state": "finished", "reason": "holder_lost" }),
        ];
        assert!(crash_resume_needed(&mut prev_pids, &mut prev_lost, &child_lost, false, &mut first));
        assert!(!crash_resume_needed(&mut prev_pids, &mut prev_lost, &child_lost, false, &mut first));
    }

    #[cfg(unix)]
    #[test]
    fn archive_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let home = temp("private");
        let app = home.join("app");
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        start_segment_in(&app, "t1", "claude", "/w", Some("s1"), &Origin::default(), 1000);
        assert_eq!(mode(&dir_of(&app, "t1").join("segments.json")), 0o600);
        assert_eq!(mode(&dir_of(&app, "t1").join(".segments.lock")), 0o600);
        assert_eq!((mode(&app.join("sessions")), mode(&dir_of(&app, "t1"))), (0o700, 0o700));
        // An existing file or folder is made private when touched.
        std::fs::set_permissions(dir_of(&app, "t1"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let core = handoff_core(1);
        assert_eq!(handoff_in(&ctx(&app, &home, &core, true, Value::Null), &["t1".into(), "codex".into()]), 0);
        assert_eq!(mode(&dir_of(&app, "t1")), 0o700);
        for e in std::fs::read_dir(dir_of(&app, "t1")).unwrap().flatten() {
            assert_eq!(mode(&e.path()), 0o600, "{}", e.path().display());
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn a_shell_is_alive_only_as_the_same_process() {
        let me = std::process::id();
        let start = proc_start(me);
        assert!(start.is_some());
        assert_eq!(process_alive(me, start), Some(true));
        assert_eq!(process_alive(me, None), None, "running, but which process can't be told");
        assert_eq!(process_alive(me, start.map(|s| s + 1)), Some(false));
        assert_eq!(process_alive(0, None), Some(false));
        // Not ours (launchd / init): a recorded shell never is, so it is gone.
        // SAFETY: getuid has no preconditions.
        if unsafe { libc::getuid() } != 0 {
            assert_eq!(process_alive(1, None), Some(false));
        }
        assert_eq!(shell_above(std::process::id(), Some(std::process::id())), None, "steer run is the terminal's program");
    }
}
