// Steer's session info panel (DESIGN 7.2, 7.5). Two views:
// - a main session: its agent and model, sub-agents at a glance with the
//   current rules, the collaboration log, its branch; footer "…" and 交接….
// - a sub-agent (shown in its parent's pane): its parent, task, how it
//   reports, agent, branch; footer 关闭 and 中断当前轮.
// Model, effort, context and quota come from the CLI's own status line JSON,
// which `steer statusline` leaves in run/status/<terminal>.json. Nothing else.

import { View, div } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { focused, panes, agents, terminals, spaces, shared, exec, hc, run, theme, appHome, readTextFile, openOverlay, closeOverlay, checking } from "herdr";
import { S, R, Z, T, icon, button, iconButton, tag, statusMark, WORD, tid, mono, agentOf, ago } from "./kit.js";

const NAMES = { claude: "Claude Code", codex: "Codex", agy: "Antigravity", droid: "droid", devin: "Devin" };
const hm = (ms) => (ms ? new Date(ms).toTimeString().slice(0, 5) : "");

export default class Info extends View {
  init(_props, cx) {
    this.status = {}; // terminal -> its last status-line facts
    this.git = {};    // cwd -> { branch, base, ahead }
    this.rules = null;
    this.segs = {};   // terminal -> its agent segments (sessions/<t>/segments.json)
    this.menu = false;
    if (checking()) return;
    this.refresh(cx);
    cx.timer.every(4000, (cx) => this.refresh(cx));
  }

  refresh(cx) {
    const ctx = this.context();
    if (!ctx.address) return;
    cx.spawn(async (cx) => {
      let changed = false;
      const text = await readTextFile(`${appHome()}/run/status/${ctx.address.replace("/", "_")}.json`).catch(() => null);
      const info = text ? JSON.parse(text) : null;
      if (JSON.stringify(info) !== JSON.stringify(this.status[ctx.address])) { this.status[ctx.address] = info; changed = true; }
      if (ctx.cwd) {
        const g = await this.gitOf(ctx.cwd);
        if (JSON.stringify(g) !== JSON.stringify(this.git[ctx.cwd])) { this.git[ctx.cwd] = g; changed = true; }
      }
      const segText = await readTextFile(`${appHome()}/sessions/${ctx.address.replace("/", "_")}/segments.json`).catch(() => null);
      const segs = segText ? JSON.parse(segText) : [];
      if (JSON.stringify(segs) !== JSON.stringify(this.segs[ctx.address])) { this.segs[ctx.address] = segs; changed = true; }
      if (!this.rules) {
        const cfg = JSON.parse((await readTextFile(`${appHome()}/steer.json`).catch(() => null)) || "{}");
        const c = cfg.collab ?? {};
        const allowed = (c.allowed?.length ? c.allowed : ["codex", "claude"]).map((k) => NAMES[k] ?? k).join(" / ");
        this.rules = `规则：${allowed} · 最多 ${c.max ?? 3} 个 · ${c.new_worktree === false ? "可写不限目录" : "可写须新建 worktree"}`;
        changed = true;
      }
      if (changed) cx.notify();
    });
  }

  async gitOf(cwd) {
    const g = async (args) => (await exec("git", args, { cwd }).catch(() => null))?.stdout?.trim() || null;
    const branch = await g(["branch", "--show-current"]);
    if (!branch) return { branch: null };
    const up = await g(["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"]);
    // Where a worktree branch came from: its upstream, else the main checkout's branch.
    const main = await g(["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    const mainBranch = main ? (await exec("git", ["branch", "--show-current"], { cwd: main.replace(/\/\.git$/, "") }).catch(() => null))?.stdout?.trim() : null;
    // Else the repo's main line: main or master, whichever it has.
    const line = (await g(["rev-parse", "--verify", "--quiet", "main"])) ? "main" : (await g(["rev-parse", "--verify", "--quiet", "master"])) ? "master" : null;
    const base = up || (mainBranch && mainBranch !== branch ? mainBranch : (line && line !== branch ? line : null));
    const ahead = base ? await g(["rev-list", "--count", `${base}..HEAD`]) : null;
    return { branch, base, ahead: ahead ? Number(ahead) : null };
  }

  // Which session the panel describes: the shown one, or the sub-agent shown in its pane.
  context() {
    const f = focused();
    const pane = panes().find((p) => p.pane === f?.pane);
    const ts = terminals();
    const childAddr = f?.shown && pane && f.shown !== pane.terminal ? f.shown : null;
    if (childAddr) {
      const term = ts.find((t) => t.address === childAddr);
      return { child: true, pane, term, address: childAddr, cwd: term?.cwd ?? null };
    }
    return { child: false, pane, term: ts.find((t) => t.address === pane?.terminal), address: pane?.terminal ?? null, cwd: pane?.cwd ?? null };
  }

  card(t, children) {
    return v_flex().mx(S.md).mb(S.sm + 2).px(S.md + 2).py(S.xs + 2).rounded(R.lg).border_1().border_color(t.input).children(children);
  }

  kv(t, k, v, { mono: isMono = false, last = false, link = null } = {}) {
    return h_flex().h(34).items_center().justify_between().gap(S.md).text_size(T.md.size)
      .when(!last, (el) => el.border_b_1().border_color(t.border))
      .child(div().flex_none().text_color(t.muted).child(k))
      .child(v === null || v === undefined || v === ""
        ? div().text_color(t.dim).child("—")
        : (typeof v === "string"
          ? div().min_w(0).truncate().text_color(link ? t.link : t.foreground).when(isMono, (el) => el.font_family(mono()).text_size(T.sm.size))
            .when(Boolean(link), (el) => el.id(`kv-${k}`).cursor_pointer().on_click(link)).child(v)
          : v));
  }

  // "Codex · 可写 · ui-kit-badge": only what is known (an agent Steer knows, a worktree).
  detail(e) {
    const agent = agentOf({ key: e.program }, null)?.name;
    const wt = e.cwd?.includes("/.worktrees/") ? `可写 · ${e.cwd.split("/").pop()}` : null;
    return [agent, wt].filter(Boolean).join(" · ");
  }

  agentName(program, app) {
    return agentOf(program, app)?.name ?? program?.name ?? "—";
  }

  basic(t, ctx, agent) {
    const st = this.status[ctx.address];
    const status = agent?.status ?? ctx.term?.status;
    const ctxLine = st?.context_used != null
      ? `${st.context_used}%${st.context_size ? ` · ${Math.round(st.context_size * st.context_used / 100000)}K / ${Math.round(st.context_size / 1000).toLocaleString()}K` : ""}`
      : null;
    return this.card(t, [
      this.kv(t, "Agent", h_flex().gap(S.xs + 2).items_center().child(tag(t, agent?.program ?? ctx.term?.program, agent?.app)).child(div().text_color(t.foreground).child(this.agentName(agent?.program ?? ctx.term?.program, agent?.app)))),
      this.kv(t, "模型", st?.model ?? null),
      this.kv(t, "状态", status && status !== "unknown" ? (() => {
        // Looking turns herdr's done into idle; the turn still finished, as the status line says.
        const shown = status === "idle" && st?.state === "done" ? "done" : status;
        return h_flex().gap(S.xs + 2).items_center().child(statusMark(t, shown)).child(div().text_color(t.foreground).child(WORD[shown] ?? shown));
      })() : null),
      this.kv(t, "上下文", ctxLine, { mono: true }),
      ...(st?.quota?.length ? [this.kv(t, "额度", st.quota.join(" · "), { mono: true })] : []),
      this.kv(t, "终端", tid(ctx.address), { mono: true, last: true }),
    ]);
  }

  summary(t, kids) {
    const n = (s) => kids.filter((k) => k.status === s).length;
    const item = (s, label) => h_flex().gap(S.xs + 2).items_center().text_size(T.md.size).text_color(t.foreground).child(statusMark(t, s)).child(label);
    // 已汇报: a child that finished (its done in the log, or ended), not one still starting.
    const reported = new Set(((shared("steer.log") ?? {})[this.context().address] ?? []).filter((e) => e.kind === "done").map((e) => e.child));
    const done = kids.filter((k) => k.status === "done" || k.state === "finished" || (k.status !== "working" && k.status !== "blocked" && reported.has(k.address))).length;
    return this.card(t, [
      h_flex().h(34).items_center().justify_between().text_size(T.md.size)
        .child(div().text_color(t.muted).child("子 Agent")).child(div().font_family(mono()).text_color(t.muted).child(String(kids.length))),
      h_flex().gap(S.md + 2).pb(S.xs + 2)
        .child(item("working", `运行中 ${n("working")}`)).child(item("blocked", `待确认 ${n("blocked")}`)).child(item("done", `已汇报 ${done}`)),
      div().pb(S.sm).text_size(T.sm.size).font_family(mono()).text_color(t.dim).child(this.rules ?? ""),
    ]);
  }

  log(t, address) {
    // Handoffs come from the session's own segments (from the card or `steer handoff` alike).
    const segs = this.segs[address] ?? [];
    const handoffs = segs.slice(1).map((s, i) => ({ at: s.started, kind: "handoff", child: address, from: segs[i].agent, to: s.agent }))
      .filter((e) => e.from !== e.to);
    // One delegation per child, and no repeat of the state a child already had
    // (logs written before the restart fix may hold such doubles).
    const seenKey = new Set();
    const raw = ((shared("steer.log") ?? {})[address] ?? []).filter((e) => e.kind !== "handoff").filter((e) => {
      const k = e.kind === "delegate" ? `d:${e.child}` : `${e.kind}:${e.child}:${Math.floor(e.at / 60000)}`;
      if (seenKey.has(k)) return false;
      seenKey.add(k);
      return true;
    });
    const entries = [...raw, ...handoffs].sort((a, b) => a.at - b.at);
    const rows = entries.slice(-12).map((e, i) => {
      const who = `${tid(e.parent)}`;
      const text = e.kind === "delegate" ? [div().child(`${who} 委派 `), div().font_semibold().child(e.name), div().font_family(mono()).text_color(t.dim).child(` ${tid(e.child)}`)]
        : e.kind === "handoff" ? [div().child(`${tid(e.child)} 交接：${NAMES[e.from] ?? "Agent"} → `), div().font_semibold().child(NAMES[e.to] ?? e.to)]
        : e.kind === "blocked" ? [div().child(`${tid(e.child)} 待确认：${e.name}`)]
        : [div().child(`${tid(e.child)} 已完成：${e.name}`)];
      const mark = e.kind === "delegate" || e.kind === "handoff" ? "working" : e.kind;
      return h_flex().id(`log-${i}`).py(S.xs + 2).gap(S.sm + 2).items_start().text_size(T.md.size)
        .when(i < Math.min(entries.length, 12) - 1, (el) => el.border_b_1().border_color(t.border))
        .child(div().flex_none().w(40).font_family(mono()).text_size(T.sm.size).text_color(t.dim).child(hm(e.at)))
        .child(div().pt(3).child(statusMark(t, mark)))
        .child(v_flex().min_w(0).flex_1()
          .child(h_flex().flex_wrap().text_color(t.foreground).children(text))
          .when(e.kind === "delegate" && Boolean(this.detail(e)), (el) => el.child(div().text_size(T.sm.size).text_color(t.muted).truncate().child(this.detail(e)))));
    });
    return this.card(t, [
      h_flex().h(34).items_center().justify_between().text_size(T.md.size)
        .child(div().text_color(t.muted).child("协作记录")).child(div().font_family(mono()).text_size(T.sm.size).text_color(t.dim).child(`由 ${tid(address)} 调度`)),
      ...(rows.length ? rows : [div().pb(S.sm).text_size(T.sm.size).text_color(t.dim).child("还没有子 Agent")]),
    ]);
  }

  // Which agents carried this session, oldest first (DESIGN 7.6). Only when there was a handoff.
  history(t, address) {
    const segs = this.segs[address] ?? [];
    if (segs.length < 2) return null;
    const day = (ms) => { const d = new Date(ms); return `${d.getMonth() + 1}-${d.getDate()} ${hm(ms)}`; };
    return this.card(t, [
      h_flex().h(34).items_center().justify_between().text_size(T.md.size)
        .child(div().text_color(t.muted).child("历史")).child(div().font_family(mono()).text_size(T.sm.size).text_color(t.dim).child(`${segs.length} 段`)),
      ...segs.map((s, i) => h_flex().h(30).gap(S.sm + 2).items_center().text_size(T.md.size)
        .when(i < segs.length - 1, (el) => el.border_b_1().border_color(t.border))
        .child(tag(t, { key: s.agent === "agy" ? "antigravity" : s.agent }, null))
        .child(div().flex_1().text_color(t.foreground).child(NAMES[s.agent] ?? s.agent))
        .child(div().font_family(mono()).text_size(T.sm.size).text_color(t.dim).child(`${day(s.started)} – ${s.ended ? hm(s.ended) : "现在"}`))),
    ]);
  }

  branch(t, ctx) {
    const g = this.git[ctx.cwd] ?? {};
    const home = ctx.cwd?.replace(/^\/Users\/[^/]+/, "~");
    return this.card(t, [
      this.kv(t, "分支", g.branch ?? ctx.pane?.branch ?? null, { mono: true }),
      this.kv(t, "基于", g.base ? `${g.base}${g.ahead ? ` · 领先 ${g.ahead}` : ""}` : null, { mono: true }),
      this.kv(t, "目录", home ?? null, { mono: true }),
      this.kv(t, "机器", "本机", { last: true }),
    ]);
  }

  footer(t, children) {
    return h_flex().h(52).px(S.md).gap(S.sm).items_center().border_t_1().border_color(t.border).children(children);
  }

  render(cx) {
    const t = theme();
    const ctx = this.context();
    const head = h_flex().h(Z.header).px(S.lg).gap(S.sm).items_center().border_b_1().border_color(t.border)
      .child(icon("info", 14, t.foreground)).child(div().text_size(T.lg.size).font_semibold().text_color(t.foreground).child("会话信息"));
    if (!ctx.address) {
      return v_flex().size_full().child(head).child(div().p(S.lg).text_size(T.sm.size).text_color(t.dim).child("还没有会话"));
    }
    const agent = agents().find((a) => a.address === ctx.address) ?? null;
    let body, foot;
    if (ctx.child) {
      const parent = ctx.term?.parent;
      const parentTerm = terminals().find((x) => x.address === parent);
      const parentPane = panes().find((p) => p.terminal === parent);
      const ptab = spaces().flatMap((s) => s.tabs).find((c) => c.id === parentPane?.tab);
      body = [
        this.card(t, [
          this.kv(t, "父会话", `${tid(parent)} ${ptab?.named && ptab.name !== "steer" ? ptab.name : (parentTerm?.name ?? "")}`.trim(), { link: () => parentPane && run("terminal.show", { terminal: parent, pane: parentPane.pane }) }),
          this.kv(t, "任务", ctx.term?.name || ctx.term?.template || null),
          this.kv(t, "汇报方式", `hc send ${tid(parent)}`, { mono: true, last: true }),
        ]),
        this.basic(t, ctx, agent),
        this.branch(t, ctx),
      ];
      foot = this.footer(t, [
        div().flex_1(),
        button(t, "child-close", "关闭", { iconName: "x", onClick: () => run("terminal.kill", { terminal: ctx.address }) }),
        button(t, "child-interrupt", "中断当前轮", { primary: true, iconName: "square-stop", onClick: (_e, cx) => cx.spawn(async () => { await hc(["interrupt", ctx.address]).catch(() => null); }) }),
      ]);
    } else {
      const kids = terminals().filter((x) => x.parent === ctx.address).map((x) => ({ ...x, status: x.status === "unknown" ? null : x.status }));
      body = [this.basic(t, ctx, agent), this.summary(t, kids), this.log(t, ctx.address), this.history(t, ctx.address), this.branch(t, ctx)].filter(Boolean);
      foot = this.footer(t, [
        iconButton(t, "more", "ellipsis", { size: Z.button, active: this.menu, onClick: (_e, cx) => { this.menu = !this.menu; cx.notify(); } }),
        div().flex_1(),
        button(t, "handoff", "交接…", { primary: true, iconName: "arrow-right-left",
          onClick: () => openOverlay({ mod: "steer-handoff", kind: "dialog", width: 640, props: { terminal: ctx.address, pane: ctx.pane?.pane } }) }),
      ]);
    }
    const menu = this.menu && !ctx.child ? v_flex().absolute().left(S.md).bottom(56).w(220).p(S.xs).rounded(R.md + 2).bg(t.popover).border_1().border_color(t.input).shadow_md()
      .children([
        ["delegate", "委派子任务…", () => openOverlay({ mod: "steer-delegate", kind: "dialog", width: 600, props: { terminal: ctx.address, cwd: ctx.cwd } })],
        ["rules", "协作规则…", () => run("steer-sidebar.settings:collab")],
        ["resume", "复制恢复命令", (_e, cx) => cx.spawn(async () => { await exec("sh", ["-c", `printf %s ${JSON.stringify(`hc attach ${tid(ctx.address)}`)} | pbcopy`]).catch(() => null); })],
        ["finder", "在 Finder 中显示", (_e, cx) => cx.spawn(async () => { if (ctx.cwd) await exec("open", [ctx.cwd]).catch(() => null); })],
      ].map(([id, label, act]) => h_flex().id(`menu-${id}`).h(30).px(S.sm + 2).rounded(R.md - 2).items_center().text_size(T.md.size).text_color(t.foreground)
        .cursor_pointer().hover((s) => s.bg(t.hover)).on_click((e, cx) => { this.menu = false; act(e, cx); cx.notify(); }).child(label))) : null;
    return v_flex().size_full().relative()
      .child(head)
      .child(v_flex().id("info-body").flex_1().min_h(0).pt(S.md).overflow_y_scrollbar().children(body))
      .child(foot)
      .when(Boolean(menu), (el) => el.child(menu));
  }
}
