// Steer's handoff card (DESIGN 7.2 交接卡片, 7.6): the same session goes on
// with another agent, which first reads the whole history, restates it and
// waits for the person. Props: { terminal, pane }.

import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { agents, panes, shared, exec, props, closeOverlay, appHome, knownAgents, notify, checking, nextCommand } from "herdr";
import { S, R, Z, T, AGENTS, icon, button, agentChip, checkMark, installedIn, tid, mono, agentOf, agentByKey, readJson, readSteerConfig, brokenHint, steerJson, steerTheme } from "./kit.js";

const fmtK = (n) => (n >= 1000 ? `${Math.round(n / 1000)}K` : String(n));

export default class Handoff extends View {
  init(_props, cx) {
    this.terminal = props()?.terminal;
    const agent = agents().find((a) => a.address === this.terminal);
    this.from = agentOf(agent?.program, agent?.app)?.key ?? null;
    this.to = null; // 每次选择 unless settings name a default (handoff.default_to)
    this.known = null;
    // The whole history's size: loading → ok (this.history) or failed.
    this.historyState = "loading";
    this.history = null; this.diff = null; this.busy = false; this.error = null; this.broken = false;
    this.goWhenReady = false;
    this.note = InputState.new({ placeholder: "例如：继续完成浅色主题对比度报告" });
    this.note.on("submit", (_e, cx) => this.go(cx));
    this.note.on("change", (_e, cx) => cx.notify());
    if (checking() || !this.terminal) return;
    this.note.focus();
    // steer-handoff.go / .to:<agent>: the same as the buttons, for keys and `steer do`.
    cx.spawn(async (cx) => {
      for (;;) {
        const c = await nextCommand();
        if (c === "go") this.go(cx);
        else if (c.startsWith("to:") && AGENTS.some((a) => a.key === c.slice(3)) && c.slice(3) !== this.from) this.to = c.slice(3);
        cx.notify();
      }
    });
    cx.spawn(async (cx) => {
      const steer = `${appHome()}/bin/steer`;
      const dir = `${appHome()}/sessions/${this.terminal.replace("/", "_")}`;
      if (!this.from) {
        const { value: segs } = await readJson(`${dir}/segments.json`, []);
        const last = Array.isArray(segs) ? agentByKey(segs[segs.length - 1]?.agent) : null;
        if (last) this.from = last.key;
      }
      const { value: cfg, broken } = await readSteerConfig();
      this.broken = broken;
      const to = cfg?.handoff?.default_to;
      if (!this.to && to && to !== this.from && AGENTS.some((a) => a.key === to)) this.to = to;
      cx.notify();
      this.known = await knownAgents().catch(() => []);
      cx.notify();
      const r = await exec(steer, ["history", this.terminal, "--out", `${dir}/preview.md`], { timeout: 60000 }).catch(() => null);
      let h = null;
      try { h = r?.code === 0 ? JSON.parse(r.stdout) : null; } catch { h = null; }
      this.history = h && typeof h.tokens === "number" ? h : null;
      this.historyState = this.history ? "ok" : "failed";
      cx.notify();
      if (this.goWhenReady) { this.goWhenReady = false; this.go(cx); }
      const cwd = panes().find((p) => p.terminal === this.terminal)?.cwd;
      if (cwd) {
        // git status counts new files too, as the changes panel does.
        const d = await exec("git", ["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain"], { cwd }).catch(() => null);
        const n = d?.code === 0 ? d.stdout.split("\n").filter(Boolean).length : 0;
        this.diff = n ? `${n} 个文件未提交` : null;
        cx.notify();
      }
    });
  }

  go(cx) {
    if (this.busy || !this.terminal) return;
    if (!this.to) { this.error = "先选一个接手的 Agent"; cx.notify(); return; }
    // Asked before the history was counted: go once it is (or once counting failed).
    if (this.historyState === "loading") { this.goWhenReady = true; this.error = null; cx.notify(); return; }
    this.busy = true; this.error = null;
    const note = this.note.value().trim(), to = this.to;
    cx.spawn(async (cx) => {
      const steer = `${appHome()}/bin/steer`;
      const r = await exec(steer, ["handoff", this.terminal, to, ...(note ? ["--note", note] : [])], { timeout: 60000 }).catch((e) => ({ code: 1, stdout: "", stderr: String(e) }));
      if (r.code === 0) {
        notify({ title: `已交接给 ${agentByKey(to)?.name}`, body: `${tid(this.terminal)} 正在读完整历史，复述后等你确认`, level: "info" });
        closeOverlay(props().overlay);
      } else {
        this.error = (r.stderr || r.stdout || "交接失败").trim();
        this.busy = false;
        cx.notify();
      }
    });
    cx.notify();
  }

  render(cx) {
    const t = steerTheme();
    const fromA = agentByKey(this.from);
    const toA = agentByKey(this.to);
    const log = (shared("steer.log") ?? {})[this.terminal] ?? [];
    const kids = [...new Set(log.filter((e) => e.kind !== "handoff").map((e) => tid(e.child)))];
    const h = this.history;
    const check = (id, label, sub, { monoSub = false, tone = t.dim } = {}) => h_flex().id(id).h(Z.row - S.sm).gap(S.sm).items_center().text_size(T.sm.size).text_color(t.foreground)
      .child(checkMark(t, true))
      .child(div().child(label)).child(div().flex_1())
      .child(div().when(monoSub, (el) => el.font_family(mono())).text_color(tone).child(sub ?? ""));
    const label = (s) => div().text_size(T.sm.size).text_color(t.muted).mb(S.xs + S.xxs).child(s);
    const fits = h && toA?.window ? h.tokens <= toA.window * 0.8 : null;
    const historyLine = this.historyState === "ok" ? `${fromA?.name ?? ""} · ${h.turns} 轮 · 约 ${fmtK(h.tokens)} token`
      : this.historyState === "failed" ? "无法统计历史" : "正在统计…";
    const steer = `${appHome()}/bin/steer`;
    const waiting = this.goWhenReady && this.historyState === "loading";
    // No background of its own: the dialog frame paints `popover` with its rounded corners.
    return v_flex().w_full()
      .child(h_flex().px(S.lg).pt(S.lg).pb(S.sm).items_start().justify_between()
        .child(v_flex()
          .child(div().text_size(T.lg.size).font_semibold().text_color(t.foreground).child("交接给另一个 Agent"))
          .child(h_flex().gap(S.xs).text_size(T.sm.size).text_color(t.dim)
            .child(div().font_family(mono()).child(tid(this.terminal))).child(div().child(`· 当前 ${fromA?.name ?? "Agent"}`))))
        .child(div().id("close").cursor_pointer().on_click(() => closeOverlay(props().overlay)).child(icon("x", 14, t.muted))))
      .child(v_flex().px(S.lg).pb(S.md).gap(S.md)
        .when(this.broken, (el) => el.child(brokenHint(t, steerJson())))
        .child(v_flex().child(label("接手 Agent")).child(h_flex().gap(S.xs + S.xxs).flex_wrap().children(AGENTS.filter((a) => a.key !== this.from).map((a) =>
          agentChip(t, `to-${a.key}`, a, { on: this.to === a.key, disabled: installedIn(this.known, a) === false,
            onClick: (_e, cx) => { this.to = a.key; cx.notify(); } })))))
        .child(v_flex().child(label("接手前先读"))
          .child(check("read-history", "完整历史", historyLine, { tone: this.historyState === "failed" ? t.blocked : t.dim }))
          .child(check("read-diff", "当前改动", this.diff ?? "没有未提交的改动"))
          .child(check("read-log", "协作记录", kids.length ? kids.join(" · ") : "没有子 Agent", { monoSub: kids.length > 0 }))
          // The fit line keeps its room, so picking an agent doesn't move the card.
          .child(h_flex().h(T.sm.line_height + S.xs).gap(S.xs + S.xxs).items_center().pt(S.xs).text_size(T.sm.size).text_color(fits === false ? t.blocked : t.muted)
            .when(fits !== null, (el) => el
              .child(icon(fits ? "circle-check" : "triangle-alert", 12, fits ? t.done : t.blocked))
              .child(fits ? `${toA.name} 上下文 ${fmtK(toA.window)}，可一次读完` : `历史约 ${fmtK(h.tokens)} token，超出 ${toA.name} 的上下文，它会分段读完并记笔记`))))
        .child(v_flex().child(label("读完之后")).child(check("restate", "先复述目标、已定决定、你的纠正和未完成事项，等你确认再继续", "")))
        .child(v_flex().child(label("补充说明")).child(h_flex().id("note").h(Z.control + S.xs + S.xxs).px(S.sm + S.xxs).rounded(R.md).bg(t.hover).items_center()
          .on_click(() => this.note.focus())
          .child(Input.new(this.note).flex_1().h_full().text_size(T.md.size).text_color(t.foreground))))
        .child(h_flex().gap(S.xs + S.xxs).items_start().text_size(T.sm.size).text_color(t.muted)
          .child(div().pt(S.xxs).child(icon("history", 12, t.dim)))
          .child(div().child(`仍是 ${tid(this.terminal)} 这个会话：分支、目录、子 Agent 不变；${fromA?.name ?? "原 Agent"} 的原会话保留，额度恢复后可交回`)))
        .child(div().p(S.sm + S.xxs).rounded(R.md).bg(t.hover).font_family(mono()).text_size(T.sm.size).text_color(t.muted)
          .child(`${steer} handoff ${tid(this.terminal)} ${this.to ?? "<Agent>"}${this.note.value() ? " --note …" : ""}`))
        .when(Boolean(this.error), (el) => el.child(h_flex().gap(S.xs + S.xxs).items_center().text_size(T.sm.size).text_color(t.blocked)
          .child(icon("triangle-alert", 12, t.blocked)).child(this.error))))
      .child(h_flex().px(S.lg).py(S.sm + S.xxs).gap(S.sm).justify_end().border_t_1().border_color(t.border)
        .child(button(t, "cancel", "取消", { onClick: () => closeOverlay(props().overlay) }))
        .child(button(t, "go", this.busy ? "正在交接…" : waiting ? "统计完就交接…" : "交接", { primary: true, disabled: !this.to || this.busy || waiting, onClick: (_e, cx) => this.go(cx) })));
  }
}
