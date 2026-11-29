// Steer's manual delegation (DESIGN 7.2 委派卡片, 7.5; the "…" menu 委派子任务…):
// start a sub-agent under a session yourself, the way its agent would:
// `hc run --bg --parent <t> -- <home>/bin/steer run <agent> --child --task …`.
// Role template · Agent · task · 只读 / 可写 · 当前 / 新建 worktree · machine ·
// report back; the command it runs shows at the bottom.
// Props: { terminal, cwd }.

import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { hc, exec, props, closeOverlay, appHome, home, readTextFile, knownAgents, terminals, checking, nextCommand } from "herdr";
import { S, R, Z, T, AGENTS, icon, button, chip, agentChip, checkbox, installedIn, tid, mono, tilde, excludeWorktrees, readSteerConfig, brokenHint, steerJson, steerTheme } from "./kit.js";

const TEMPLATES = () => `${home()}/.config/herdr-core/templates`;
// A role template is a Markdown file; its body (front matter dropped) leads the task.
const body = (text) => (text ?? "").replace(/^---\n[\s\S]*?\n---\n?/, "").trim();

export default class Delegate extends View {
  init(_props, cx) {
    this.terminal = props()?.terminal;
    this.cwd = props()?.cwd ?? null;
    this.allowed = ["codex", "claude"];
    this.max = 3;
    this.agent = "codex";
    this.writable = false;
    this.newWorktree = true;
    this.report = true;
    this.roles = [];
    this.role = null;
    this.machines = [];
    this.known = null;
    this.broken = false;
    this.busy = false; this.error = null;
    this.task = InputState.new({ placeholder: "子任务，例如：补齐对比度测试" });
    this.task.on("submit", (_e, cx) => this.go(cx));
    this.task.on("change", (_e, cx) => cx.notify());
    if (checking()) return;
    this.task.focus();
    let loaded;
    this.ready = new Promise((r) => { loaded = r; });
    cx.spawn(async (cx) => {
      try {
        const { value: cfg, broken } = await readSteerConfig();
        this.broken = broken;
        const c = cfg?.collab ?? {};
        if (Array.isArray(c.allowed) && c.allowed.length) this.allowed = c.allowed.filter((k) => AGENTS.some((a) => a.key === k));
        if (!this.allowed.length) this.allowed = ["codex", "claude"];
        if (Number(c.max) > 0) this.max = Number(c.max);
        this.writable = c.default_permission === "write";
        this.newWorktree = c.new_worktree !== false;
        this.report = c.report !== false;
        if (!this.allowed.includes(this.agent)) this.agent = this.allowed[0];
        cx.notify();
      } finally { loaded(); }
      this.known = await knownAgents().catch(() => []);
      cx.notify();
    });
    // Role templates and machines: listed once, when the card opens.
    cx.spawn(async (cx) => {
      const r = await exec("sh", ["-c", 'cd "$1" 2>/dev/null || exit 0; for f in *.md; do [ -e "$f" ] && printf "%s\\n" "${f%.md}"; done', "templates", TEMPLATES()]).catch(() => null);
      this.roles = (r?.stdout ?? "").split("\n").filter(Boolean);
      cx.notify();
    });
    cx.spawn(async (cx) => {
      const r = await hc(["machine", "ls", "--json"]).catch(() => null);
      try { this.machines = (JSON.parse(r?.stdout || "{}").machines ?? []).map((m) => m.name).filter(Boolean); } catch { this.machines = []; }
      cx.notify();
    });
    // steer-delegate.task:<text> / .agent:<key> / .role:<name> / .writable / .readonly / .worktree:new|current / .report:on|off / .go:
    // the same as the controls, for keys and `steer do`.
    cx.spawn(async (cx) => {
      await this.ready; // the rules from steer.json first, so a command is not overridden
      for (;;) {
        const c = await nextCommand();
        if (c === "go") this.go(cx);
        else if (c === "writable" || c === "readonly") this.writable = c === "writable";
        else if (c.startsWith("task:")) this.task.set_value(c.slice(5));
        else if (c.startsWith("agent:") && this.allowed.includes(c.slice(6))) this.agent = c.slice(6);
        else if (c.startsWith("role:")) this.role = c.slice(5) || null;
        else if (c === "worktree:new" || c === "worktree:current") this.newWorktree = c === "worktree:new";
        else if (c === "report:on" || c === "report:off") this.report = c === "report:on";
        cx.notify();
      }
    });
  }

  // Where the child works: a new worktree only when it may write and that was chosen.
  inWorktree() { return this.writable && this.newWorktree; }

  fullTask(task) {
    const lines = [task];
    if (!this.writable) lines.push(this.report ? "（只读：只分析和汇报，不改文件。）" : "（只读：只分析，不改文件。）");
    if (this.report) lines.push(`完成或受阻时用 hc send ${tid(this.terminal)} 汇报。`);
    return lines.join("\n");
  }

  go(cx) {
    const task = this.task.value().trim();
    if (this.busy || !this.terminal) return;
    if (!task) { this.error = "先写子任务"; cx.notify(); return; }
    const running = terminals().filter((x) => x.parent === this.terminal && x.state !== "finished").length;
    if (running >= this.max) { this.error = `已有 ${running} 个子 Agent，协作规则最多 ${this.max} 个`; cx.notify(); return; }
    this.busy = true; this.error = null;
    const agent = this.agent, role = this.role, worktree = this.inWorktree();
    cx.spawn(async (cx) => {
      try {
        const name = `${agent}-${Date.now().toString(36).slice(-4)}`;
        let cwd = this.cwd;
        if (worktree) {
          const top = await exec("git", ["rev-parse", "--show-toplevel"], { cwd });
          if (top.code !== 0) throw new Error("这个目录不是 git 仓库，不能新建 worktree");
          const repo = top.stdout.trim();
          cwd = `${repo}/.worktrees/${name}`;
          await excludeWorktrees(exec, repo);
          const r = await exec("git", ["worktree", "add", cwd, "-b", `steer/${name}`], { cwd: repo });
          if (r.code !== 0) throw new Error(r.stderr.trim() || "git worktree add 失败");
        }
        const lead = role ? body(await readTextFile(`${TEMPLATES()}/${role}.md`).catch(() => null)) : "";
        const full = [lead, this.fullTask(task)].filter(Boolean).join("\n\n");
        const r = await hc(["run", "--bg", "--parent", this.terminal, "--name", name, ...(cwd ? ["--cwd", cwd] : []),
          "--", `${appHome()}/bin/steer`, "run", agent, "--child", "--task", full]).catch((e) => ({ code: 1, stdout: "", stderr: String(e) }));
        if (r.code !== 0) {
          // Nothing started in the new worktree: take it away again, branch and all.
          if (worktree) {
            await exec("git", ["worktree", "remove", "--force", cwd], { cwd: this.cwd }).catch(() => null);
            await exec("git", ["branch", "-D", `steer/${name}`], { cwd: this.cwd }).catch(() => null);
          }
          throw new Error((r.stderr || r.stdout).trim() || "hc run 失败");
        }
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
    const row = (children) => h_flex().gap(S.xs + S.xxs).flex_wrap().children(children);
    const pick = (id, on, text, onClick, extra = {}) => chip(t, id, on, [div().child(text)], { onClick: (e, cx) => { onClick(e, cx); cx.notify(); }, ...extra });
    const conflict = this.writable && !this.newWorktree;
    const task = this.task.value().trim();
    const where = this.inWorktree() ? ".worktrees/…" : this.cwd ? tilde(this.cwd) : null;
    const preview = `hc run --bg --parent ${tid(this.terminal)}${where ? ` --cwd ${where}` : ""} -- steer run ${this.agent} --child --task ${task ? "…" : "<子任务>"}`;
    // No background of its own: the dialog frame paints `popover` with its rounded corners.
    return v_flex().w_full()
      .child(h_flex().px(S.lg).pt(S.lg).pb(S.sm).items_start().justify_between()
        .child(v_flex()
          .child(div().text_size(T.lg.size).font_semibold().text_color(t.foreground).child("委派子任务"))
          .child(h_flex().gap(S.xs).text_size(T.sm.size).text_color(t.dim)
            .child(div().child("由")).child(div().font_family(mono()).child(tid(this.terminal))).child(div().child("调度"))))
        .child(div().id("close").cursor_pointer().on_click(() => closeOverlay(props().overlay)).child(icon("x", 14, t.muted))))
      .child(v_flex().px(S.lg).pb(S.md).gap(S.md)
        .when(this.broken, (el) => el.child(brokenHint(t, steerJson())))
        .child(v_flex().child(label("角色")).child(this.roles.length
          ? row([pick("role-none", !this.role, "不用模板", () => { this.role = null; }),
            ...this.roles.map((n) => pick(`role-${n}`, this.role === n, n, () => { this.role = n; }))])
          : div().text_size(T.sm.size).text_color(t.dim).child("没有角色模板")))
        .child(v_flex().child(label("Agent")).child(row(AGENTS.filter((a) => this.allowed.includes(a.key)).map((a) =>
          agentChip(t, `agent-${a.key}`, a, { on: this.agent === a.key, disabled: installedIn(this.known, a) === false,
            onClick: (_e, cx) => { this.agent = a.key; cx.notify(); } })))))
        .child(v_flex().child(label("任务")).child(h_flex().id("task").h(Z.control + S.xs + S.xxs).px(S.sm + S.xxs).rounded(R.md).bg(t.hover).items_center()
          .child(Input.new(this.task).flex_1().h_full().text_size(T.md.size).text_color(t.foreground))))
        .child(h_flex().gap(S.xl).items_start()
          .child(v_flex().child(label("权限")).child(row([
            pick("perm-read", !this.writable, "只读", () => { this.writable = false; }),
            pick("perm-write", this.writable, "可写", () => { this.writable = true; }),
          ])))
          .child(v_flex().child(label("目录")).child(row([
            pick("dir-current", !this.inWorktree(), "当前", () => { this.newWorktree = false; }, { disabled: !this.writable }),
            pick("dir-new", this.inWorktree(), "新建 worktree", () => { this.newWorktree = true; }, { disabled: !this.writable }),
          ])))
          .child(v_flex().child(label("机器")).child(row([
            pick("machine-local", true, "本机", () => {}),
            ...this.machines.map((m) => pick(`machine-${m}`, false, m, () => {}, { disabled: true, tooltip: "Steer 只在本机启动子 Agent" })),
          ]))))
        .when(conflict, (el) => el.child(h_flex().gap(S.xs + S.xxs).items_center().text_size(T.sm.size).text_color(t.blocked)
          .child(icon("triangle-alert", 12, t.blocked))
          .child(div().child(`可写 + 当前目录：会和 ${tid(this.terminal)} 同时改同一个目录，建议新建 worktree`))))
        .child(checkbox(t, "report", this.report, `完成或受阻时向 ${tid(this.terminal)} 汇报`, (_e, cx) => { this.report = !this.report; cx.notify(); }))
        .child(div().p(S.sm + S.xxs).rounded(R.md).bg(t.hover).font_family(mono()).text_size(T.sm.size).text_color(t.muted)
          .child(preview))
        .when(Boolean(this.error), (el) => el.child(h_flex().gap(S.xs + S.xxs).items_center().text_size(T.sm.size).text_color(t.blocked)
          .child(icon("triangle-alert", 12, t.blocked)).child(this.error))))
      .child(h_flex().px(S.lg).py(S.sm + S.xxs).gap(S.sm).justify_end().border_t_1().border_color(t.border)
        .child(button(t, "cancel", "取消", { onClick: () => closeOverlay(props().overlay) }))
        .child(button(t, "go", this.busy ? "正在启动…" : "委派", { primary: true, disabled: this.busy, onClick: (_e, cx) => this.go(cx) })));
  }
}
