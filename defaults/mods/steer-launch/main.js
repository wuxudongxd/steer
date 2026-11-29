// Steer's "+" (DESIGN 7.2 启动卡片, 7.5 step 1): pick an agent, a project and
// a task, optionally in a new worktree, then start it as a Steer session:
// `<home>/bin/steer run <agent> --task …`, which gives only this session
// Steer's status line and collaboration rules.

import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState } from "gpui-base";
import { spaces, panes, terminals, knownAgents, pickFolder, exec, run, props, closeOverlay, appHome, checking, nextCommand, shared, setShared } from "herdr";
import { S, R, Z, T, AGENTS, icon, button, chip, agentChip, checkbox, inputBox, dialogFrame, installedIn, activeAgentCount, excludeWorktrees, readSteerConfig, brokenHint, steerJson, steerTheme } from "./kit.js";

const base = (p) => p.replace(/\/+$/, "").split("/").pop();
const two = (n) => String(n).padStart(2, "0");
const RECENT_KEY = "steer.recent_folders";
/** steer/1129-153012: a new worktree's branch, unique to the second. */
export function worktreeBranch(d = new Date()) {
  return `steer/${two(d.getMonth() + 1)}${two(d.getDate())}-${two(d.getHours())}${two(d.getMinutes())}${two(d.getSeconds())}`;
}

export default class Launch extends View {
  init(_props, cx) {
    this.agent = "claude";
    this.known = null;
    this.worktree = false;
    this.error = null;
    this.broken = false;
    this.busy = false;
    this.taskFocused = false;
    const ps = panes();
    const shown = spaces().find((s) => s.active);
    const place = (s) => ps.find((p) => s.tabs.some((c) => c.id === p.tab) && p.cwd)?.cwd || s.folder;
    const liveFolders = spaces().filter((s) => !s.machine).map(place).filter(Boolean);
    const recent = Array.isArray(shared(RECENT_KEY)) ? shared(RECENT_KEY).filter((f) => typeof f === "string" && f) : [];
    const preset = props()?.folder || null;
    this.folders = [...new Set([preset, ...liveFolders, ...recent].filter(Boolean))].slice(0, 8);
    this.folder = preset || (shown && place(shown)) || this.folders[0] || null;
    this.task = InputState.new({ placeholder: "要做什么（可留空）" });
    this.task.on("submit", (_e, cx) => this.start(cx));
    this.task.on("focus", (_e, cx) => { this.taskFocused = true; cx.notify(); });
    this.task.on("blur", (_e, cx) => { this.taskFocused = false; cx.notify(); });
    if (checking()) return;
    this.task.focus();
    let loaded;
    this.ready = new Promise((r) => { loaded = r; });
    cx.spawn(async (cx) => {
      try {
        const { value: cfg, broken } = await readSteerConfig();
        this.broken = broken;
        if (AGENTS.some((a) => a.key === cfg?.agents?.default)) this.agent = cfg.agents.default;
        cx.notify();
      } finally { loaded(); }
      this.known = await knownAgents().catch(() => []);
      cx.notify();
    });
    // steer-launch.agent:<key> / .task:<text> / .folder:<path> / .worktree / .go: the same as the controls.
    cx.spawn(async (cx) => {
      await this.ready; // the default agent from steer.json must not override a command
      for (;;) {
        const c = await nextCommand();
        if (c === "go") this.start(cx);
        else if (c === "worktree") this.worktree = !this.worktree;
        else if (c.startsWith("agent:") && AGENTS.some((a) => a.key === c.slice(6))) this.agent = c.slice(6);
        else if (c.startsWith("task:")) this.task.set_value(c.slice(5));
        else if (c.startsWith("folder:")) { const f = c.slice(7); if (!this.folders.includes(f)) this.folders.push(f); this.folder = f; }
        cx.notify();
      }
    });
  }

  rememberFolder(folder) {
    if (!folder || checking()) return;
    const prev = Array.isArray(shared(RECENT_KEY)) ? shared(RECENT_KEY).filter((f) => typeof f === "string" && f !== folder) : [];
    setShared(RECENT_KEY, [folder, ...prev].slice(0, 6));
  }

  // Synchronous on purpose: a click's cx is gone once the handler returns,
  // so the work and its error report run in a task of their own.
  start(cx) {
    if (this.busy || !this.folder) return;
    this.busy = true; this.error = null;
    const task = this.task.value().trim();
    const argv = [`${appHome()}/bin/steer`, "run", this.agent, ...(task ? ["--task", task] : [])];
    const name = task ? [...task].slice(0, 24).join("") : undefined;
    const folder = this.folder, worktree = this.worktree;
    cx.spawn(async (cx) => {
      try {
        if (worktree) {
          const top = await exec("git", ["rev-parse", "--show-toplevel"], { cwd: folder });
          if (top.code !== 0) throw new Error("这个文件夹不是 git 仓库，不能新建 worktree");
          const repo = top.stdout.trim();
          const branch = worktreeBranch();
          const dir = `${repo}/.worktrees/${branch.replace("/", "-")}`;
          await excludeWorktrees(exec, repo);
          const r = await exec("git", ["worktree", "add", dir, "-b", branch], { cwd: repo });
          if (r.code !== 0) throw new Error(r.stderr.trim() || "git worktree add 失败");
          run("space.new", { folder: dir, argv, ...(name ? { tab: name } : {}) });
        } else {
          const ps = panes();
          const space = spaces().find((s) => !s.machine && (ps.find((p) => s.tabs.some((c) => c.id === p.tab) && p.cwd)?.cwd || s.folder) === folder);
          if (space) run("tab.new", { space: space.id, folder, argv, ...(name ? { name } : {}) });
          else run("space.new", { folder, argv, ...(name ? { tab: name } : {}) });
        }
        this.rememberFolder(folder);
        closeOverlay(props().overlay);
      } catch (e) {
        this.error = String(e?.message ?? e);
        this.busy = false;
        cx.notify();
      }
    });
    cx.notify();
  }

  render(cx) {
    const t = steerTheme();
    const label = (s) => div().text_size(T.sm.size).text_color(t.muted).mb(S.xs + S.xxs).child(s);
    const liveAgy = this.agent === "agy" ? activeAgentCount(terminals(), "agy") : 0;
    return dialogFrame(t, {
      title: "新建会话",
      onClose: () => closeOverlay(props().overlay),
      body: [
        this.broken && brokenHint(t, steerJson()),
        v_flex().child(label("Agent")).child(h_flex().gap(S.xs + S.xxs).flex_wrap().children(AGENTS.map((a) =>
          agentChip(t, `agent-${a.key}`, a, { on: this.agent === a.key, disabled: installedIn(this.known, a) === false,
            onClick: (_e, cx) => { this.agent = a.key; cx.notify(); } }))))
          .when(liveAgy > 0, (el) => el.child(h_flex().mt(S.xs + S.xxs).gap(S.xs + S.xxs).items_center().text_size(T.sm.size).text_color(t.blocked)
            .child(icon("triangle-alert", 12, t.blocked))
            .child(div().child(`当前已有 ${liveAgy} 个 Antigravity 会话在运行，高并发可能触发后台安全复审额外耗额`)))),
        v_flex().child(label("项目")).child(h_flex().gap(S.xs + S.xxs).flex_wrap()
          .children(this.folders.map((f, i) => chip(t, `folder-${i}`, this.folder === f, [icon("folder", 12, t.muted), div().child(base(f))],
            { tooltip: f, onClick: (_e, cx) => { this.folder = f; cx.notify(); } })))
          .child(chip(t, "folder-pick", false, [icon("folder-open", 12, t.muted), div().child("选择文件夹…")], { onClick: (_e, cx) => {
            cx.spawn(async (cx) => {
              const f = await pickFolder({ prompt: "选择项目文件夹" });
              if (f) { if (!this.folders.includes(f)) this.folders.push(f); this.folder = f; cx.notify(); }
            });
          } }))),
        v_flex().child(label("任务")).child(inputBox(t, "task", this.task, this.taskFocused)),
        checkbox(t, "worktree", this.worktree, "新建独立 worktree 隔离运行", (_e, cx) => { this.worktree = !this.worktree; cx.notify(); }),
        this.error && h_flex().gap(S.xs + S.xxs).items_center().text_size(T.sm.size).text_color(t.blocked)
          .child(icon("triangle-alert", 12, t.blocked)).child(this.error),
      ],
      footer: [
        button(t, "cancel", "取消", { onClick: () => closeOverlay(props().overlay) }),
        button(t, "start", this.busy ? "正在启动…" : "开始", { primary: true, disabled: this.busy || !this.folder, onClick: (_e, cx) => this.start(cx) }),
      ],
    });
  }
}
