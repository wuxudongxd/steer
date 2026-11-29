// steer-kit/host: agent metadata, filesystem/config helpers, herdr-core
// messaging, layout queries, worktree cleanup and shared git watcher.
// Zero GPUI UI imports; mirrors Rust's `src/steer/adapters/` registry.
// Copied into each defaults/mods/steer-*/ by scripts/steer-tokens.ts; edit here.

import { readTextFile, exec, hc, home, appHome, window, layout, watchFolder } from "herdr";

// —— agents ——

/**
 * The five agents Steer knows (DESIGN 7.2 Agent 标识). Kept in sync with
 * Rust's `src/steer/adapters/` registry (`steer agents --json`), enforced by
 * unit test `adapter_registry_is_complete_and_matches_frontend_host_js`.
 * `key`: Steer's canonical key (`steer run agy`, steer.json, segments.json).
 * `program`: herdr's program key; `aliases`: other reported names.
 * `window`: context window in tokens, when known.
 */
export const AGENTS = [
  {
    key: "claude", program: "claude", aliases: ["claude-code"], name: "Claude Code", letter: "C", tone: "blocked", window: 1000000,
    supports_effort: true, pin_gate_required: false, statusline_mode: "command",
    source: { path: ".claude/projects", shown: "~/.claude/projects/*.jsonl", note: null },
  },
  {
    key: "codex", program: "codex", aliases: [], name: "Codex", letter: "X", tone: "done", window: 272000,
    supports_effort: true, pin_gate_required: false, statusline_mode: "builtin",
    source: { path: ".codex/sessions", shown: "~/.codex/sessions/**/rollout-*.jsonl", note: null },
  },
  {
    key: "agy", program: "antigravity", aliases: [], name: "Antigravity", letter: "A", tone: "working", window: 1048576,
    supports_effort: true, pin_gate_required: true, statusline_mode: "command",
    source: { path: ".gemini/antigravity-cli/conversations", shown: "~/.gemini/antigravity-cli/conversations/*.db", note: "格式未公开，读不了时改用终端输出" },
  },
  {
    key: "droid", program: "droid", aliases: ["factory-droid"], name: "droid", letter: "D", tone: "accent", window: null,
    supports_effort: true, pin_gate_required: false, statusline_mode: "command",
    source: { path: ".factory/sessions", shown: "~/.factory/sessions/**/*.jsonl", note: null },
  },
  {
    key: "devin", program: "devin", aliases: [], name: "Devin", letter: "V", tone: "foreground", window: null,
    supports_effort: false, pin_gate_required: false, statusline_mode: "none",
    source: { path: ".local/share/devin/cli/sessions.db", shown: "~/.local/share/devin/cli/sessions.db", note: null },
  },
];

/** An agent by Steer's key or herdr's program key ("agy" and "antigravity" alike). */
export function agentByKey(key) {
  const k = key ? String(key).toLowerCase() : "";
  return AGENTS.find((a) => a.key === k || a.program === k || a.aliases.includes(k)) ?? null;
}

/** Which of Steer's agents a terminal runs, from its program key or reported app. */
export function agentOf(program, app) {
  return agentByKey(program?.key) ?? agentByKey(app);
}

/** Whether knownAgents() found this agent installed (undefined while unknown). */
export function installedIn(known, a) {
  return known ? known.some((k) => k.key === a.program && k.installed) : undefined;
}

/** How many non-finished terminals currently run agent `key` (pure in-memory count). */
export function activeAgentCount(list, key) {
  if (!Array.isArray(list) || !key) return 0;
  return list.filter((t) => t?.state !== "finished" && agentOf(t.program, t.app)?.key === key).length;
}

// —— files ——

/** A path under the home folder as ~/… */
export const tilde = (p) => (p && home() && p.startsWith(home()) ? `~${p.slice(home().length)}` : p);

/**
 * Reads a JSON file. A missing file is the fallback; a file that does not
 * parse is the fallback too, with `broken` set so the dialog can say so.
 */
export async function readJson(path, fallback, options) {
  const text = await readTextFile(path, options).catch(() => null);
  if (text === null || text === undefined || !text.trim()) return { value: fallback, broken: false, text: text ?? null };
  try {
    const value = JSON.parse(text);
    return { value: value ?? fallback, broken: false, text };
  } catch {
    return { value: fallback, broken: true, text };
  }
}

export const steerJson = () => `${appHome()}/steer.json`;
/** Steer's settings (steer.json): { value, broken, text }. */
export const readSteerConfig = () => readJson(steerJson(), {});
/** Settings writes this shared key after saving steer.json, so open panels re-read it. */
export const CONFIG_REV = "steer.config.rev";

// —— typing into a terminal ——

const SHELLS = new Set(["zsh", "bash", "fish", "sh", "dash", "nu", "elvish", "xonsh", "tcsh", "csh", "ksh"]);

/**
 * Why nothing may be typed into a terminal (null when an agent runs there):
 * with no foreground program, or a shell, typed text would run as a command.
 */
export async function noAgentIn(terminal) {
  const got = await hc(["get", terminal, "--json"]).catch(() => null);
  let fg;
  try { const j = JSON.parse(got?.stdout || "null"); fg = (j?.terminal ?? j)?.foreground ?? null; } catch { fg = null; }
  const name = String(fg?.name || fg?.argv?.[0] || "").split("/").pop().replace(/^-+/, "");
  // A remote terminal may not report its foreground program: then nothing says an agent runs there.
  if (got?.code === 0 && !name && String(terminal).includes("/")) return "无法确认远程终端里有 Agent 在运行";
  if (got?.code !== 0 || !name || SHELLS.has(name)) return "这个终端里没有在运行的 Agent";
  return null;
}

/**
 * Sends text to the agent in a terminal (`hc send`), only while an agent is
 * what runs there: with no foreground program, or a shell, the text would be
 * typed into the shell and run as a command. Resolves { ok, error }.
 */
export async function sendToAgent(terminal, text) {
  const refused = await noAgentIn(terminal);
  if (refused) return { ok: false, error: refused };
  const r = await hc(["send", terminal, text]).catch((e) => ({ code: 1, stdout: "", stderr: String(e) }));
  return r.code === 0 ? { ok: true, error: null } : { ok: false, error: (r.stderr || r.stdout || "hc send 失败").trim() };
}

// —— layout / window ——

/** Finds a layout node by id. */
export function findNode(node, id) {
  if (node?.id === id) return node;
  for (const child of node?.children ?? []) {
    const found = findNode(child, id);
    if (found) return found;
  }
  return null;
}

/** The window is in front (a missing window, during a check, counts as in front). */
export const windowActive = () => window()?.active !== false;

/**
 * Whether drawer page `id` is on screen: the drawer is open and shows it.
 * A layout without Steer's drawer shows the panel wherever it put it.
 */
export function panelShown(id) {
  const root = layout();
  const panel = findNode(root, "panel"), body = findNode(root, "panel-body");
  if (!panel || !body) return true;
  return panel.hidden !== true && (body.active ?? body.children?.[0]?.id) === id;
}

// —— worktrees & git ——

/** Whether `cwd` is a Steer-managed worktree under `<repo>/.worktrees/<name>`. */
export function isSteerWorktree(cwd) {
  return typeof cwd === "string" && /\/\.worktrees\/[^/]+$/.test(cwd.replace(/\/+$/, ""));
}

/** Removes a Steer-managed worktree and its `steer/*` branch when clean (`force` drops changes). */
export async function cleanupWorktree(exec_, cwd, { force = false } = {}) {
  const dir = cwd.replace(/\/+$/, "");
  const m = dir.match(/^(.*)\/\.worktrees\/([^/]+)$/);
  if (!m) return { ok: false, error: "不是 Steer 管理的 worktree" };
  const [, repo] = m;
  const br = await exec_("git", ["rev-parse", "--abbrev-ref", "HEAD"], { cwd: dir }).catch(() => null);
  const branch = br?.code === 0 ? br.stdout.trim() : "";
  const args = ["worktree", "remove", ...(force ? ["--force"] : []), dir];
  const rm = await exec_("git", args, { cwd: repo }).catch((e) => ({ code: 1, stderr: String(e) }));
  if (rm.code !== 0) return { ok: false, error: (rm.stderr || rm.stdout || "移除 worktree 失败").trim() };
  if (branch.startsWith("steer/")) {
    await exec_("git", ["branch", force ? "-D" : "-d", branch], { cwd: repo }).catch(() => null);
  }
  return { ok: true, error: null };
}

/** Keeps `.worktrees/` out of the repo's changes, locally only (.git/info/exclude, not .gitignore). */
export async function excludeWorktrees(exec_, repo) {
  const script = 'cd "$1" && f=$(git rev-parse --git-path info/exclude) && mkdir -p "$(dirname "$f")" && touch "$f" && (grep -qx "/.worktrees/" "$f" || echo "/.worktrees/" >> "$f")';
  await exec_("sh", ["-c", script, "sh", repo]).catch(() => null);
}

const normalize = (p) => {
  const out = [];
  for (const part of p.split("/")) {
    if (part === "" || part === ".") continue;
    if (part === "..") out.pop(); else out.push(part);
  }
  return `/${out.join("/")}`;
};
const resolve = (from, p) => normalize(p.startsWith("/") ? p : `${from}/${p}`);
const gitDirCache = new Map(); // cwd -> { gitDir, commonDir } (only folders found in a repo)

/**
 * A folder's git directory and the repo's common one (they differ in a
 * worktree), read from the files git leaves; git itself runs only when the
 * folder is inside a repo rather than at its top, and then once per folder.
 */
export async function gitDirs(cwd) {
  if (!cwd) return null;
  if (gitDirCache.has(cwd)) return gitDirCache.get(cwd);
  let found = null;
  const dotGit = await readTextFile(`${cwd}/.git`).catch(() => null);
  if (dotGit && dotGit.startsWith("gitdir:")) {
    const gitDir = resolve(cwd, dotGit.slice(7).trim());
    const common = await readTextFile(`${gitDir}/commondir`).catch(() => null);
    found = { gitDir, commonDir: common ? resolve(gitDir, common.trim()) : gitDir };
  } else if (await readTextFile(`${cwd}/.git/HEAD`).catch(() => null)) {
    found = { gitDir: `${cwd}/.git`, commonDir: `${cwd}/.git` };
  } else {
    const r = await exec("git", ["rev-parse", "--path-format=absolute", "--git-dir", "--git-common-dir"], { cwd }).catch(() => null);
    const [gitDir, commonDir] = r?.code === 0 ? r.stdout.trim().split("\n") : [];
    found = gitDir ? { gitDir, commonDir: commonDir || gitDir } : null;
  }
  if (found) gitDirCache.set(cwd, found); // not a repo yet may become one (git init)
  return found;
}

/** The branch a git directory's HEAD is on, or null when detached or unreadable. No git process. */
export async function headBranch(gitDir, cwd = null) {
  const head = gitDir ? await readTextFile(`${gitDir}/HEAD`).catch(() => null) : null;
  const m = head?.match(/^ref: refs\/heads\/(.+)\s*$/m);
  const branch = m ? m[1].trim() : null;
  // A reftable repo's HEAD names a placeholder: only git knows the branch.
  if (branch === ".invalid" && cwd) {
    const r = await exec("git", ["--no-optional-locks", "branch", "--show-current"], { cwd }).catch(() => null);
    return r?.code === 0 ? r.stdout.trim() || null : null;
  }
  return branch;
}

/** Whether a watch batch touched what a branch and its commits are made of (not the index). */
export const touchesRefs = (paths, root) =>
  paths.some((p) => p === root || /(^|\/)(HEAD|ORIG_HEAD|packed-refs|config)$/.test(p) || p.includes("/refs/") || p.includes("/reftable/") || p.includes("/logs/"));

/**
 * Calls `onChange(paths)` for each batch of changes under `folder` until the
 * returned handle is stopped. Never polls: a watch that cannot start just ends.
 */
export function watchLoop(cx, folder, onChange) {
  const handle = { stopped: false, failed: false, pending: null, stop() { this.stopped = true; this.pending?.cancel(); } };
  cx.spawn(async (cx) => {
    try {
      while (!handle.stopped) {
        handle.pending = watchFolder(folder);
        const paths = await handle.pending;
        if (handle.stopped) break;
        if (paths.length) onChange(paths, cx);
      }
    } catch {
      // Not watchable (gone, or too big): the caller sees `failed` and arms it again later.
      handle.failed = true;
    }
  });
  return handle;
}

// —— the changes and files panels' shared git status ——

const roots = new Map(); // JSON [on, cwd] -> repo top level (only folders found in a repo)

/** True when an exec error means the working folder no longer exists on disk. */
export function isMissingDirError(e) {
  const s = String(e?.message ?? e ?? "");
  return /No such file or directory|ENOENT|cannot find the path|not a directory/i.test(s);
}

/** Drops any cached repo root for a folder (e.g. after the folder is deleted). */
export function clearRepoRoot(cwd, on) {
  roots.delete(JSON.stringify([on ?? null, cwd]));
}

/** The repo a folder is in (`git rev-parse --show-toplevel`, once per folder), or null. */
export async function repoRoot(cwd, on) {
  const key = JSON.stringify([on ?? null, cwd]);
  if (roots.has(key)) return roots.get(key);
  const r = await exec("git", ["rev-parse", "--show-toplevel"], { cwd, on });
  if (r.code !== 0) return null;
  const root = r.stdout.trim();
  roots.set(key, root);
  return root;
}

// JSON [on, root] -> the promise of its ignored folders (relative, with a trailing /): one
// ls-files per repo however many panels ask, until its ignore rules change.
const ignoredCache = new Map();
// JSON [on, root] -> Map<dirPrefix, boolean>: per-repo cache of `git check-ignore`
// answers for directories created after the watch started (e.g. target/, node_modules/).
const checkedDirsCache = new Map();

/** The repo's ignored folders (build output, node_modules), asked once per repo. */
export function ignoredDirs(root, on) {
  const key = JSON.stringify([on ?? null, root]);
  if (!ignoredCache.has(key)) {
    ignoredCache.set(key, exec("git", ["--no-optional-locks", "ls-files", "--others", "--ignored", "--exclude-standard", "--directory", "-z"], { cwd: root, on, timeout: 10000 })
      .then((r) => (r.code === 0 ? r.stdout.split("\0").filter((p) => p.endsWith("/")).slice(0, 500) : []))
      .catch(() => []));
  }
  return ignoredCache.get(key);
}

/** A batch that changed the ignore rules: the ignored folders are asked again. */
function rulesChanged(paths, root, on) {
  if (paths.some((p) => p.endsWith("/.gitignore") || p.endsWith("/.git/info/exclude"))) {
    const key = JSON.stringify([on ?? null, root]);
    ignoredCache.delete(key);
    checkedDirsCache.delete(key);
  }
}

/**
 * Checks directory prefixes in a watch batch that weren't in the initial
 * `ignoredDirs` list (e.g. `target/` or `node_modules/` created by an agent
 * after the watch started). One `git check-ignore` per unseen prefix; answers
 * are cached per repo until `.gitignore` / `.git/info/exclude` changes.
 */
async function checkNewIgnoredDirs(paths, root, on, ignored) {
  const key = JSON.stringify([on ?? null, root]);
  let checked = checkedDirsCache.get(key);
  if (!checked) {
    checked = new Map();
    checkedDirsCache.set(key, checked);
  }
  const candidates = [];
  const seen = new Set();
  for (const p of paths) {
    if (!p.startsWith(`${root}/`)) continue;
    const rel = p.slice(root.length + 1);
    if (!rel || rel.startsWith(".git/") || rel === ".git") continue;
    if (ignored.some((d) => rel.startsWith(d))) continue;
    const parts = rel.split("/");
    // Check directory prefixes (up to depth 4, excluding the file leaf unless there's only 1 segment).
    const limit = Math.min(parts.length - 1, 4);
    let prefix = "";
    for (let i = 0; i < limit; i++) {
      prefix += `${parts[i]}/`;
      if (checked.has(prefix)) {
        if (checked.get(prefix)) break;
        continue;
      }
      if (!seen.has(prefix) && candidates.length < 64) {
        seen.add(prefix);
        candidates.push(prefix);
      }
    }
  }
  if (!candidates.length) return ignored;
  // Cap per-repo cache size so unbounded temp dirs never bloat RSS.
  if (checked.size > 1000) checked.clear();
  const r = await exec("git", ["-c", "core.quotePath=false", "--no-optional-locks", "check-ignore", "--", ...candidates], { cwd: root, on, timeout: 5000 }).catch(() => null);
  if (!r || (r.code !== 0 && r.code !== 1)) return ignored;
  const hit = new Set((r.code === 0 ? r.stdout : "").split("\n").map((s) => s.replace(/\r$/, "")).filter(Boolean));
  let added = false;
  for (const d of candidates) {
    const isIgn = hit.has(d) || hit.has(d.slice(0, -1));
    checked.set(d, isIgn);
    if (isIgn && !ignored.includes(d)) {
      ignored.push(d);
      added = true;
    }
  }
  if (added && ignored.length > 500) ignored.length = 500;
  return ignored;
}

/** Git's own churn: its object store and lock files. */
export const gitNoise = (p, root) => {
  const rel = p.startsWith(`${root}/`) ? p.slice(root.length + 1) : null;
  return rel !== null && (rel.startsWith(".git/objects/") || (rel.startsWith(".git/") && rel.endsWith(".lock")));
};

/** Whether a path is inside one of the repo's ignored folders. */
export const inIgnored = (p, root, ignored) => {
  const rel = p.startsWith(`${root}/`) ? p.slice(root.length + 1) : null;
  return rel !== null && ignored.some((d) => rel.startsWith(d) || `${rel}/` === d);
};

/**
 * Whether a watch batch is only noise for a repo's status: git's object
 * store and lock files, and ignored folders (a build writing target/, an
 * install writing node_modules/). A batch naming the watched folder itself
 * means "anything may have changed" and is never noise.
 */
export function onlyNoise(paths, folder, root, ignored) {
  return paths.every((p) => p !== folder && p !== root && (gitNoise(p, root) || inIgnored(p, root, ignored)));
}

// The panels share data in one VM, but their host tasks belong to separate copies.
const scans = globalThis[Symbol.for("herdr.repoStatus.v2")] ??= new Map();

export async function repoStatus(root, on, { after, visiting, urgent, allowInactive }, cx, current) {
  const repo = JSON.stringify([on, root]), now = Date.now();
  for (const [key, scan] of scans) {
    if (scan.pollAt <= now || (!scan.pollAt && scan.task.is_done())) scans.delete(key);
  }
  while (current()) {
    let scan = scans.get(repo);
    const pending = scan && !scan.pollAt && !scan.task.is_done();
    const reusable = scan?.status?.code === 0 && Date.now() < scan.pollAt
      && (scan.started >= after || (!urgent && Date.now() < scan.watchAt));
    if (!reusable && (!pending || (visiting && scan.started !== undefined && scan.started < after))) {
      if (!allowInactive && window()?.active === false) return null;
      const next = {};
      next.task = cx.spawn(async cx => {
        await cx.sleep(25); // Let both listeners for a watch batch join before starting Git.
        if (!allowInactive && window()?.active === false) return;
        next.started = Date.now();
        try {
          next.status = await exec("git", ["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all"], { cwd: root, on });
        } catch (error) {
          next.error = error;
        } finally {
          const finished = Date.now(), duration = finished - next.started;
          // While changes keep coming, git runs at most once a second, slower for a slow repo.
          const delay = Math.min(60000, Math.max(1000, 5 * duration));
          next.watchAt = finished + delay;
          next.pollAt = finished + Math.max(10000, delay);
          if (next.status?.code !== 0 && scans.get(repo) === next) scans.delete(repo);
        }
      });
      scans.set(repo, next);
      scan = next;
    }
    // Resume through our own host task, so another copy's close cannot cancel our follow-up work.
    while (current() && !scan.pollAt && !scan.task.is_done()) await cx.sleep(50);
    if (!current()) return null;
    if (!scan.pollAt) continue; // The scanning copy closed or reloaded.
    return scan;
  }
  return null;
}

/**
 * The changes / files panels' refresh rule, with no timer of its own. A
 * panel reloads when its folder changed on disk (the watch) or it comes back
 * on screen with changes it missed; it never polls a folder it watches. Only
 * an unwatchable folder (a remote machine, a tree too big to watch) is
 * polled, one wake-up at a time and only while the window is in front and the
 * panel on screen, backing off with git's speed.
 * `view` has context, loading, busy, refresh(cx).
 */
export function refreshIfDue(view, page, cx) {
  const shown = windowActive() && panelShown(page), context = view.context;
  const returned = shown && view.wasShown === false;
  view.wasShown = shown;
  if (!context) return;
  if (returned && (context.dirtyAt || !context.watch)) context.catchUp = true;
  // A load in progress ends with a redraw, which comes back here.
  if (!shown || view.loading || view.busy) return;
  const now = Date.now();
  if (context.catchUp || (context.dirtyAt && now >= context.watchAt) || (!context.watch && now >= context.pollAt)) { view.refresh(cx); return; }
  // Not yet (a slow repo backs off): come back once, when it is due.
  const at = context.dirtyAt ? context.watchAt : !context.watch ? context.pollAt : 0;
  if (at && Number.isFinite(at) && !(context.wakeAt > now && context.wakeAt <= at)) {
    context.wakeAt = at;
    cx.timer.after(Math.max(1, at - now + 1), (cx) => { if (view.context === context) refreshIfDue(view, page, cx); });
  }
}

/**
 * Watches a panel's folder inside repo `repo`; a change marks the context
 * dirty for refreshIfDue. By default batches that are only noise (onlyNoise)
 * are dropped; a view with watchBatch(paths, repo, ignored, cx) decides
 * itself and returns whether the whole panel should reload.
 */
export function watchRepo(view, page, root, context, cx, repo = root) {
  if (context.on || context.watch?.root === root) return;
  context.watch?.pending?.cancel();
  const watch = { root };
  context.watch = watch;
  cx.spawn(async cx => {
    try {
      // The watch starts at once; the ignored folders apply as soon as git has listed them.
      ignoredDirs(repo, null);
      while (view.context === context && context.watch === watch) {
        watch.pending = watchFolder(root);
        const paths = await watch.pending;
        if (!paths.length) continue;
        rulesChanged(paths, repo, null);
        const ignored = await checkNewIgnoredDirs(paths, repo, null, await ignoredDirs(repo, null));
        const reload = view.watchBatch ? view.watchBatch(paths, repo, ignored, cx) : !onlyNoise(paths, root, repo, ignored);
        if (!reload) continue;
        if (context.watch === watch && view.current(context)) {
          context.dirtyAt = Date.now() + 1;
          view.dirty?.(paths);
          refreshIfDue(view, page, cx);
        }
      }
    } catch {
      if (context.watch === watch) context.watch = null;
    }
  });
}
