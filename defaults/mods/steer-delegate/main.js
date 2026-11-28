// Steer's manual delegation (DESIGN 7.5, the "…" menu 委派子任务…): start a
// sub-agent under a session yourself, the way its agent would:
// `hc run --bg --parent <t> -- <home>/bin/steer run <agent> --child --task …`,
// read-only in its parent's folder, or writable in a new worktree.
// Props: { terminal, cwd }.

import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { hc, exec, theme, props, closeOverlay, appHome, readTextFile, knownAgents, terminals, checking, nextCommand } from "herdr";
import { S, R, Z, T, icon, button, tid, excludeWorktrees } from "./kit.js";

const AGENTS = [
  { key: "codex", program: "codex", name: "Codex", letter: "X" },
  { key: "claude", program: "claude", name: "Claude Code", letter: "C" },
  { key: "agy", program: "antigravity", name: "Antigravity", letter: "A" },
  { key: "droid", program: "droid", name: "droid", letter: "D" },
  { key: "devin", program: "devin", name: "Devin", letter: "V" },
];

export default class Delegate extends View {
  init(_props, cx) {
    this.terminal = props()?.terminal;
    this.cwd = props()?.cwd;
    this.allowed = ["codex", "claude"];
    this.max = 3;
    this.agent = "codex";
    this.writable = false;
    this.installed = {};
    this.busy = false; this.error = null;
    this.task = InputState.new({ placeholder: "子任务，例如：补齐对比度测试" });
    this.task.on("submit", (_e, cx) => this.go(cx));
    if (checking()) return;
    this.task.focus();
    // steer-delegate.task:<text> / .agent:<key> / .writable / .readonly / .go: the same as the controls, for keys and `steer do`.
    cx.spawn(async (cx) => {
      for (;;) {
        const c = await nextCommand();
        if (c === "go") this.go(cx);
        else if (c === "writable" || c === "readonly") { this.writable = c === "writable"; cx.notify(); }
        else if (c.startsWith("task:")) { this.task.set_value(c.slice(5)); cx.notify(); }
        else if (c.startsWith("agent:") && this.allowed.includes(c.slice(6))) { this.agent = c.slice(6); cx.notify(); }
      }
    });
    cx.spawn(async (cx) => {
      const cfg = JSON.parse((await readTextFile(`${appHome()}/steer.json`).catch(() => null)) || "{}");
      const c = cfg.collab ?? {};
      if (c.allowed?.length) this.allowed = c.allowed;
      if (c.max) this.max = c.max;
      this.writable = c.default_permission === "write";
      if (!this.allowed.includes(this.agent)) this.agent = this.allowed[0];
      const known = await knownAgents().catch(() => []);
      for (const a of AGENTS) this.installed[a.key] = known.some((k) => k.key === a.program && k.installed);
      cx.notify();
    });
  }

  go(cx) {
    const task = this.task.value().trim();
    if (this.busy || !this.terminal || !task) return;
    const running = terminals().filter((x) => x.parent === this.terminal && x.state !== "finished").length;
    if (running >= this.max) { this.error = `已有 ${running} 个子 Agent，协作规则最多 ${this.max} 个`; cx.notify(); return; }
    this.busy = true; this.error = null; cx.notify();
    cx.spawn(async (cx) => {
      try {
        const name = `${this.agent}-${Date.now().toString(36).slice(-4)}`;
        let cwd = this.cwd;
        if (this.writable) {
          const top = await exec("git", ["rev-parse", "--show-toplevel"], { cwd });
          if (top.code !== 0) throw new Error("这个目录不是 git 仓库，不能新建 worktree");
          const repo = top.stdout.trim();
          cwd = `${repo}/.worktrees/${name}`;
          await excludeWorktrees(exec, repo);
          const r = await exec("git", ["worktree", "add", cwd, "-b", `steer/${name}`], { cwd: repo });
          if (r.code !== 0) throw new Error(r.stderr.trim() || "git worktree add 失败");
        }
        const full = this.writable ? task : `${task}\n（只读：只分析和汇报，不改文件。）`;
        const r = await hc(["run", "--bg", "--parent", this.terminal, "--name", name, ...(cwd ? ["--cwd", cwd] : []),
          "--", `${appHome()}/bin/steer`, "run", this.agent, "--child", "--task", `${full}\n完成或受阻时用 hc send ${tid(this.terminal)} 汇报。`]);
        if (r.code !== 0) throw new Error((r.stderr || r.stdout).trim() || "hc run 失败");
        closeOverlay(props().overlay);
      } catch (e) {
        this.error = String(e?.message ?? e);
        this.busy = false;
        cx.notify();
      }
    });
  }

  render(cx) {
    const t = theme();
    const label = (s) => div().text_size(T.sm.size).text_color(t.muted).mb(S.xs + 2).child(s);
    return v_flex().w_full().bg(t.popover).rounded(R.lg)
      .child(h_flex().px(S.lg).pt(S.lg).pb(S.sm).items_start().justify_between()
        .child(v_flex()
          .child(div().text_size(T.lg.size).font_semibold().text_color(t.foreground).child("委派子任务"))
          .child(div().text_size(T.sm.size).text_color(t.dim).child(`由 ${tid(this.terminal)} 调度，完成后向它汇报`)))
        .child(div().id("close").cursor_pointer().on_click(() => closeOverlay(props().overlay)).child(icon("x", 14, t.muted))))
      .child(v_flex().px(S.lg).pb(S.md).gap(S.md)
        .child(v_flex().child(label("Agent")).child(h_flex().gap(S.xs + 2).flex_wrap().children(AGENTS.filter((a) => this.allowed.includes(a.key)).map((a) => {
          const on = this.agent === a.key, off = this.installed[a.key] === false;
          return h_flex().id(`agent-${a.key}`).h(28).px(S.md - 2).gap(S.xs + 2).rounded(R.md).items_center().text_size(T.sm.size)
            .border_1().border_color(on ? t.foreground : t.input).when(on, (el) => el.bg(t.selected)).when(off, (el) => el.opacity(0.45))
            .text_color(t.foreground).cursor_pointer().on_click((_e, cx) => { if (!off) { this.agent = a.key; cx.notify(); } })
            .child(div().w(18).h(18).rounded(5).border_1().border_color(t.input).flex().items_center().justify_center().text_size(10).font_semibold().text_color(t.muted).child(a.letter))
            .child(a.name);
        }))))
        .child(v_flex().child(label("任务")).child(h_flex().id("task").h(Z.control + 6).px(S.md - 2).rounded(R.md).bg(t.hover).items_center()
          .child(Input.new(this.task).flex_1().h_full().text_size(T.md.size).text_color(t.foreground))))
        .child(h_flex().id("writable").gap(S.sm).items_center().cursor_pointer().text_size(T.sm.size).text_color(t.foreground)
          .on_click((_e, cx) => { this.writable = !this.writable; cx.notify(); })
          .child(div().w(14).h(14).rounded(4).border_1().border_color(this.writable ? t.foreground : t.input)
            .when(this.writable, (el) => el.bg(t.foreground)).flex().items_center().justify_center()
            .when(this.writable, (el) => el.child(icon("check", 10, t.background))))
          .child(this.writable ? "可写：在新 worktree 中修改" : "可写（默认只读，只分析和汇报）"))
        .when(Boolean(this.error), (el) => el.child(h_flex().gap(S.xs + 2).items_center().text_size(T.sm.size).text_color(t.blocked)
          .child(icon("triangle-alert", 12, t.blocked)).child(this.error))))
      .child(h_flex().px(S.lg).py(S.md - 2).gap(S.sm).justify_end().border_t_1().border_color(t.border)
        .child(button(t, "cancel", "取消", { onClick: () => closeOverlay(props().overlay) }))
        .child(button(t, "go", this.busy ? "正在启动…" : "委派", { primary: true, onClick: (_e, cx) => this.go(cx) })));
  }
}
