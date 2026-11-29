// Steer's handoff card (DESIGN 7.2 交接卡片, 7.6): the same session goes on
// with another agent, which first reads the whole history, restates it and
// waits for the person. Props: { terminal, pane }.

import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { agents, panes, shared, exec, theme, props, closeOverlay, appHome, readTextFile, knownAgents, notify, checking, nextCommand } from "herdr";
import { S, R, Z, T, icon, button, tid, mono, agentOf } from "./kit.js";

const AGENTS = [
  { key: "agy", program: "antigravity", name: "Antigravity", letter: "A", window: 1048576 },
  { key: "claude", program: "claude", name: "Claude Code", letter: "C", window: 1000000 },
  { key: "codex", program: "codex", name: "Codex", letter: "X", window: 272000 },
  { key: "droid", program: "droid", name: "droid", letter: "D", window: null },
  { key: "devin", program: "devin", name: "Devin", letter: "V", window: null },
];
const KEY_OF = { antigravity: "agy", claude: "claude", codex: "codex", droid: "droid", devin: "devin" };
const fmtK = (n) => (n >= 1000 ? `${Math.round(n / 1000)}K` : String(n));

export default class Handoff extends View {
  init(_props, cx) {
    this.terminal = props()?.terminal;
    const agent = agents().find((a) => a.address === this.terminal);
    this.from = KEY_OF[agentOf(agent?.program, agent?.app)?.keys?.[0]] ?? null;
    this.to = null; // 每次选择 unless settings name a default (handoff.default_to)
    this.installed = {};
    this.history = null; this.diff = null; this.busy = false; this.error = null;
    this.note = InputState.new({ placeholder: "例如：继续完成浅色主题对比度报告" });
    this.note.on("submit", (_e, cx) => this.go(cx));
    if (checking() || !this.terminal) return;
    this.note.focus();
    // steer-handoff.go / .to:<agent>: the same as the buttons, for keys and `steer do`.
    cx.spawn(async (cx) => {
      for (;;) {
        const c = await nextCommand();
        if (c === "go") this.go(cx);
        else if (c.startsWith("to:") && AGENTS.some((a) => a.key === c.slice(3))) { this.to = c.slice(3); cx.notify(); }
      }
    });
    cx.spawn(async (cx) => {
      const steer = `${appHome()}/bin/steer`;
      if (!this.from) {
        const segs = JSON.parse((await readTextFile(`${appHome()}/sessions/${this.terminal.replace("/", "_")}/segments.json`).catch(() => null)) || "[]");
        const last = segs[segs.length - 1]?.agent;
        if (last) this.from = last;
      }
      const cfg = JSON.parse((await readTextFile(`${appHome()}/steer.json`).catch(() => null)) || "{}");
      const to = cfg.handoff?.default_to;
      if (to && to !== this.from && AGENTS.some((a) => a.key === to)) this.to = to;
      const known = await knownAgents().catch(() => []);
      for (const a of AGENTS) this.installed[a.key] = known.some((k) => k.key === a.program && k.installed);
      const r = await exec(steer, ["history", this.terminal, "--out", `${appHome()}/sessions/${this.terminal.replace("/", "_")}/preview.md`], { timeout: 60000 }).catch(() => null);
      try { this.history = JSON.parse(r?.stdout ?? "null"); } catch { this.history = null; }
      const cwd = panes().find((p) => p.terminal === this.terminal)?.cwd;
      if (cwd) {
        // git status counts new files too, as the changes panel does.
        const d = await exec("git", ["status", "--porcelain"], { cwd }).catch(() => null);
        const n = (d?.stdout ?? "").split("\n").filter(Boolean).length;
        this.diff = n ? `${n} 个文件未提交` : null;
      }
      cx.notify();
    });
  }

  go(cx) {
    if (this.busy || !this.terminal) return;
    if (!this.to) { this.error = "先选一个接手的 Agent"; cx.notify(); return; }
    this.busy = true; this.error = null; cx.notify();
    const note = this.note.value().trim();
    cx.spawn(async (cx) => {
      const steer = `${appHome()}/bin/steer`;
      const r = await exec(steer, ["handoff", this.terminal, this.to, ...(note ? ["--note", note] : [])], { timeout: 60000 }).catch((e) => ({ code: 1, stderr: String(e) }));
      if (r.code === 0) {
        notify({ title: `已交接给 ${AGENTS.find((a) => a.key === this.to)?.name}`, body: `${tid(this.terminal)} 正在读完整历史，复述后等你确认`, level: "info" });
        closeOverlay(props().overlay);
      } else {
        this.error = (r.stderr || r.stdout || "交接失败").trim();
        this.busy = false;
        cx.notify();
      }
    });
  }

  render(cx) {
    const t = theme();
    const fromA = AGENTS.find((a) => a.key === this.from);
    const toA = AGENTS.find((a) => a.key === this.to);
    const log = (shared("steer.log") ?? {})[this.terminal] ?? [];
    const kids = [...new Set(log.filter((e) => e.kind !== "handoff").map((e) => tid(e.child)))];
    const h = this.history;
    const check = (label, sub) => h_flex().h(26).gap(S.sm).items_center().text_size(T.sm.size).text_color(t.foreground)
      .child(div().w(14).h(14).rounded(4).bg(t.foreground).flex().items_center().justify_center().child(icon("check", 10, t.background)))
      .child(div().child(label)).child(div().flex_1()).child(div().font_family(mono()).text_color(t.dim).child(sub ?? ""));
    const label = (s) => div().text_size(T.sm.size).text_color(t.muted).mb(S.xs + 2).child(s);
    const fits = h && toA?.window ? h.tokens <= toA.window * 0.8 : null;
    const steer = `${appHome()}/bin/steer`;
    return v_flex().w_full().bg(t.popover).rounded(R.lg)
      .child(h_flex().px(S.lg).pt(S.lg).pb(S.sm).items_start().justify_between()
        .child(v_flex()
          .child(div().text_size(T.lg.size).font_semibold().text_color(t.foreground).child("交接给另一个 Agent"))
          .child(div().text_size(T.sm.size).text_color(t.dim).child(`${tid(this.terminal)} · 当前 ${fromA?.name ?? "Agent"}`)))
        .child(div().id("close").cursor_pointer().on_click(() => closeOverlay(props().overlay)).child(icon("x", 14, t.muted))))
      .child(v_flex().px(S.lg).pb(S.md).gap(S.md)
        .child(v_flex().child(label("接手 Agent")).child(h_flex().gap(S.xs + 2).flex_wrap().children(AGENTS.filter((a) => a.key !== this.from).map((a) => {
          const on = this.to === a.key, off = this.installed[a.key] === false;
          return h_flex().id(`to-${a.key}`).h(28).px(S.md - 2).gap(S.xs + 2).rounded(R.md).items_center().text_size(T.sm.size)
            .border_1().border_color(on ? t.foreground : t.input).when(on, (el) => el.bg(t.selected)).when(off, (el) => el.opacity(0.45))
            .text_color(t.foreground).cursor_pointer().on_click((_e, cx) => { if (!off) { this.to = a.key; cx.notify(); } })
            .child(div().w(18).h(18).rounded(5).border_1().border_color(t.input).flex().items_center().justify_center().text_size(10).font_semibold().text_color(t.muted).child(a.letter))
            .child(a.name);
        }))))
        .child(v_flex().child(label("接手前先读"))
          .child(check("完整历史", h ? `${fromA?.name ?? ""} · ${h.turns} 轮 · 约 ${fmtK(h.tokens)} token` : "正在统计…"))
          .child(check("当前改动", this.diff ?? "没有未提交的改动"))
          .child(check("协作记录", kids.length ? kids.join(" · ") : "没有子 Agent"))
          .when(fits !== null, (el) => el.child(h_flex().gap(S.xs + 2).items_center().pt(S.xs).text_size(T.sm.size).text_color(fits ? t.muted : t.blocked)
            .child(icon(fits ? "circle-check" : "triangle-alert", 12, fits ? t.done : t.blocked))
            .child(fits ? `${toA.name} 上下文 ${fmtK(toA.window)}，可一次读完` : `历史约 ${fmtK(h.tokens)} token，超出 ${toA.name} 的上下文，它会分段读完并记笔记`))))
        .child(v_flex().child(label("读完之后")).child(check("先复述目标、已定决定、你的纠正和未完成事项，等你确认再继续", "")))
        .child(v_flex().child(label("补充说明")).child(h_flex().id("note").h(Z.control + 6).px(S.md - 2).rounded(R.md).bg(t.hover).items_center()
          .on_click(() => this.note.focus())
          .child(Input.new(this.note).flex_1().h_full().text_size(T.md.size).text_color(t.foreground))))
        .child(h_flex().gap(S.xs + 2).items_start().text_size(T.sm.size).text_color(t.muted)
          .child(div().pt(2).child(icon("history", 12, t.dim)))
          .child(div().child(`仍是 ${tid(this.terminal)} 这个会话：分支、目录、子 Agent 不变；${fromA?.name ?? "原 Agent"} 的原会话保留，额度恢复后可交回`)))
        .child(div().p(S.sm + 2).rounded(R.md).bg(t.hover).font_family(mono()).text_size(11.5).text_color(t.muted)
          .child(`执行命令  ${steer} handoff ${tid(this.terminal)} ${this.to ?? "<Agent>"}${this.note.value?.() ? " --note …" : ""}`))
        .when(Boolean(this.error), (el) => el.child(h_flex().gap(S.xs + 2).items_center().text_size(T.sm.size).text_color(t.blocked)
          .child(icon("triangle-alert", 12, t.blocked)).child(this.error))))
      .child(h_flex().px(S.lg).py(S.md - 2).gap(S.sm).justify_end().border_t_1().border_color(t.border)
        .child(button(t, "cancel", "取消", { onClick: () => closeOverlay(props().overlay) }))
        .child(button(t, "go", this.busy ? "正在交接…" : "交接", { primary: Boolean(this.to), onClick: (_e, cx) => this.go(cx) })));
  }
}
