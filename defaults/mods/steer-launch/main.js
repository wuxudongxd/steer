// Steer's "+" (DESIGN 7.2 启动卡片, 7.5 step 1): pick an agent, a project and
// a task, optionally in a new worktree, then start it as a Steer session:
// `<home>/bin/steer run <agent> --task …`, which gives only this session
// Steer's status line and collaboration rules.

import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { spaces, panes, knownAgents, pickFolder, exec, run, theme, props, closeOverlay, appHome, readTextFile, checking, nextCommand } from "herdr";
import { S, R, Z, T, icon, button, agentOf, excludeWorktrees } from "./kit.js";

const AGENTS = [
  { key: "claude", program: "claude", name: "Claude Code", letter: "C" },
  { key: "codex", program: "codex", name: "Codex", letter: "X" },
  { key: "agy", program: "antigravity", name: "Antigravity", letter: "A" },
  { key: "droid", program: "droid", name: "droid", letter: "D" },
  { key: "devin", program: "devin", name: "Devin", letter: "V" },
];

const base = (p) => p.replace(/\/+$/, "").split("/").pop();

export default class Launch extends View {
  init(_props, cx) {
    this.agent = "claude";
    this.installed = {};
    this.worktree = false;
    this.error = null;
    this.busy = false;
    const ps = panes();
    const shown = spaces().find((s) => s.active);
    const place = (s) => ps.find((p) => s.tabs.some((c) => c.id === p.tab) && p.cwd)?.cwd || s.folder;
    this.folders = [...new Set(spaces().filter((s) => !s.machine).map(place).filter(Boolean))];
    this.folder = (shown && place(shown)) || this.folders[0] || null;
    this.task = InputState.new({ placeholder: "要做什么（可留空）" });
    this.task.on("submit", (_e, cx) => this.start(cx));
    if (checking()) return;
    this.task.focus();
    // steer-launch.agent:<key> / .task:<text> / .folder:<path> / .worktree / .go: the same as the controls.
    cx.spawn(async (cx) => {
      for (;;) {
        const c = await nextCommand();
        if (c === "go") this.start(cx);
        else if (c === "worktree") { this.worktree = !this.worktree; cx.notify(); }
        else if (c.startsWith("agent:") && AGENTS.some((a) => a.key === c.slice(6))) { this.agent = c.slice(6); cx.notify(); }
        else if (c.startsWith("task:")) { this.task.set_value(c.slice(5)); cx.notify(); }
        else if (c.startsWith("folder:")) { const f = c.slice(7); if (!this.folders.includes(f)) this.folders.push(f); this.folder = f; cx.notify(); }
      }
    });
    cx.spawn(async (cx) => {
      const cfg = JSON.parse((await readTextFile(`${appHome()}/steer.json`).catch(() => null)) || "{}");
      if (cfg?.agents?.default) this.agent = cfg.agents.default;
      const known = await knownAgents().catch(() => []);
      for (const a of AGENTS) this.installed[a.key] = known.some((k) => k.key === a.program && k.installed);
      cx.notify();
    });
  }

  async start(cx) {
    if (this.busy || !this.folder) return;
    this.busy = true; this.error = null; cx.notify();
    const task = this.task.value().trim();
    const argv = [`${appHome()}/bin/steer`, "run", this.agent, ...(task ? ["--task", task] : [])];
    const name = task ? [...task].slice(0, 24).join("") : undefined;
    try {
      let folder = this.folder;
      if (this.worktree) {
        const top = await exec("git", ["rev-parse", "--show-toplevel"], { cwd: folder });
        if (top.code !== 0) throw new Error("这个文件夹不是 git 仓库，不能新建 worktree");
        const repo = top.stdout.trim();
        const d = new Date(), two = (n) => String(n).padStart(2, "0");
        const branch = `steer/${two(d.getMonth() + 1)}${two(d.getDate())}-${two(d.getHours())}${two(d.getMinutes())}`;
        const dir = `${repo}/.worktrees/${branch.replace("/", "-")}`;
        await excludeWorktrees(exec, repo);
        const r = await exec("git", ["worktree", "add", dir, "-b", branch], { cwd: repo });
        if (r.code !== 0) throw new Error(r.stderr.trim() || "git worktree add 失败");
        folder = dir;
        run("space.new", { folder, argv, ...(name ? { tab: name } : {}) });
      } else {
        const ps = panes();
        const space = spaces().find((s) => !s.machine && (ps.find((p) => s.tabs.some((c) => c.id === p.tab) && p.cwd)?.cwd || s.folder) === folder);
        if (space) run("tab.new", { space: space.id, folder, argv, ...(name ? { name } : {}) });
        else run("space.new", { folder, argv, ...(name ? { tab: name } : {}) });
      }
      closeOverlay(props().overlay);
    } catch (e) {
      this.error = String(e?.message ?? e);
      this.busy = false;
      cx.notify();
    }
  }

  chip(t, id, on, children, onClick, disabled = false) {
    return h_flex().id(id).h(28).px(S.md - 2).gap(S.xs + 2).rounded(R.md).items_center().text_size(T.sm.size)
      .border_1().border_color(on ? t.foreground : t.input).when(on, (el) => el.bg(t.selected))
      .when(disabled, (el) => el.opacity(0.45))
      .text_color(t.foreground).cursor_pointer().hover((s) => s.bg(t.hover))
      .on_click((e, cx) => { if (!disabled) onClick(e, cx); })
      .children(children);
  }

  render(cx) {
    const t = theme();
    const label = (s) => div().text_size(T.sm.size).text_color(t.muted).mb(S.xs + 2).child(s);
    const letter = (l) => div().w(18).h(18).rounded(5).border_1().border_color(t.input).flex().items_center().justify_center()
      .text_size(10).font_semibold().text_color(t.muted).child(l);
    return v_flex().w_full().bg(t.popover).rounded(R.lg)
      .child(h_flex().px(S.lg).pt(S.lg).pb(S.sm).items_center().justify_between()
        .child(div().text_size(T.lg.size).font_semibold().text_color(t.foreground).child("新建会话"))
        .child(div().id("close").cursor_pointer().on_click(() => closeOverlay(props().overlay)).child(icon("x", 14, t.muted))))
      .child(v_flex().px(S.lg).pb(S.md).gap(S.md)
        .child(v_flex().child(label("Agent")).child(h_flex().gap(S.xs + 2).flex_wrap().children(AGENTS.map((a) =>
          this.chip(t, `agent-${a.key}`, this.agent === a.key, [letter(a.letter), div().child(a.name)],
            (_e, cx) => { this.agent = a.key; cx.notify(); }, this.installed[a.key] === false)))))
        .child(v_flex().child(label("项目")).child(h_flex().gap(S.xs + 2).flex_wrap()
          .children(this.folders.map((f, i) => this.chip(t, `folder-${i}`, this.folder === f, [icon("folder", 12, t.muted), div().child(base(f))],
            (_e, cx) => { this.folder = f; cx.notify(); })))
          .child(this.chip(t, "folder-pick", false, [icon("folder-open", 12, t.muted), div().child("选择文件夹…")], (_e, cx) => {
            cx.spawn(async (cx) => {
              const f = await pickFolder({ prompt: "选择项目文件夹" });
              if (f) { if (!this.folders.includes(f)) this.folders.push(f); this.folder = f; cx.notify(); }
            });
          }))))
        .child(v_flex().child(label("任务")).child(h_flex().id("task").h(Z.control + 6).px(S.md - 2).rounded(R.md).bg(t.hover).items_center()
          .child(Input.new(this.task).flex_1().h_full().text_size(T.md.size).text_color(t.foreground))))
        .child(h_flex().id("worktree").gap(S.sm).items_center().cursor_pointer().text_size(T.sm.size).text_color(t.foreground)
          .on_click((_e, cx) => { this.worktree = !this.worktree; cx.notify(); })
          .child(div().w(14).h(14).rounded(4).border_1().border_color(this.worktree ? t.foreground : t.input)
            .when(this.worktree, (el) => el.bg(t.foreground)).flex().items_center().justify_center()
            .when(this.worktree, (el) => el.child(icon("check", 10, t.background))))
          .child("新建独立 worktree 隔离运行"))
        .when(Boolean(this.error), (el) => el.child(h_flex().gap(S.xs + 2).items_center().text_size(T.sm.size).text_color(t.blocked)
          .child(icon("triangle-alert", 12, t.blocked)).child(this.error))))
      .child(h_flex().px(S.lg).py(S.md - 2).gap(S.sm).justify_end().border_t_1().border_color(t.border)
        .child(button(t, "cancel", "取消", { onClick: () => closeOverlay(props().overlay) }))
        .child(button(t, "start", this.busy ? "正在启动…" : "开始", { primary: true, onClick: (_e, cx) => this.start(cx) })));
  }
}
