// Steer's session info panel (DESIGN 7.2, 7.5). Two views:
// - a main session: its agent and model, sub-agents at a glance with the
//   current rules, the collaboration log, its branch; footer "…" and 交接….
// - a sub-agent (shown in its parent's pane): its parent, task, how it
//   reports, its permission, agent, branch; footer 关闭 and 中断当前轮.
// Model, effort, context and quota come from the CLI's own status line JSON,
// which `steer statusline` leaves in run/status/<terminal>.json. Nothing else.
//
// Nothing here runs on a timer. What the panel shows is re-read when it
// changes: the status line file and the session's segments when their folder
// changes, the branch and how far ahead it is when the git HEAD or refs
// change, steer.json when Settings saves it, everything when another session
// is shown. While the panel is hidden or the window is behind, changes are
// only noted, and read once it is on screen again.

import { View, div } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { focused, panes, agents, terminals, spaces, shared, setShared, exec, hc, run, appHome, readTextFile, openOverlay, notify, checking, nextCommand } from "herdr";
import { S, R, Z, T, icon, button, iconButton, tag, statusMark, WORD, tid, mono, agentOf, agentByKey, readJson, steerJson, CONFIG_REV,
  gitDirs, headBranch, touchesRefs, watchLoop, windowActive, panelShown, scrollY, tilde, FOOTER, noAgentIn, isSteerWorktree, cleanupWorktree, steerTheme } from "./kit.js";

const PARTS = ["status", "segs", "git", "rules", "context"];
// Sessions told the collaboration rules on demand: terminal@segment start -> when.
const RULES_SENT = "steer.rules.sent";
// These agents start without Steer's rules (no flag to add them for one session): send them on demand.
const ASK_RULES = new Set(["devin", "agy"]);
const hm = (ms) => (ms ? new Date(ms).toTimeString().slice(0, 5) : "");
const day = (ms) => { const d = new Date(ms); return `${d.getMonth() + 1}-${d.getDate()} ${hm(ms)}`; };
const fileOf = (address) => address.replace("/", "_");

// The branch a worktree branch came from, from git's own files (no git process):
// its upstream (the repo config), else the main checkout's branch, else main / master.
async function baseOf(dirs, branch) {
  const config = await readTextFile(`${dirs.commonDir}/config`).catch(() => null);
  const section = config?.split(/^\s*\[/m).find((s) => s.startsWith(`branch "${branch}"]`));
  const remote = section?.match(/^\s*remote\s*=\s*(.+)$/m)?.[1]?.trim();
  const merge = section?.match(/^\s*merge\s*=\s*refs\/heads\/(.+)$/m)?.[1]?.trim();
  if (remote && merge) return remote === "." ? merge : `${remote}/${merge}`;
  const main = dirs.commonDir !== dirs.gitDir ? await headBranch(dirs.commonDir) : null;
  if (main && main !== branch) return main;
  const packed = await readTextFile(`${dirs.commonDir}/packed-refs`).catch(() => null);
  for (const line of ["main", "master"]) {
    if (line === branch) continue;
    if (await readTextFile(`${dirs.commonDir}/refs/heads/${line}`).catch(() => null)) return line;
    if (packed?.includes(` refs/heads/${line}\n`)) return line;
  }
  return null;
}

export default class Info extends View {
  init(_props, cx) {
    this.status = {}; // terminal -> its last status-line facts
    this.git = {};    // cwd -> { branch, base, ahead }
    this.bases = new Map(); // cwd \0 branch -> base | null
    this.rules = null; this.rulesText = undefined; this.rulesBroken = false;
    this.segs = {};   // terminal -> its agent segments (sessions/<t>/segments.json)
    this.ctxBoard = {}; // cwd -> ContextEntry[]
    this.menu = false; this.menuClosedAt = 0;
    this.confirmKill = null;
    this.key = null; this.rev = undefined;
    this.stale = new Set();
    this.inflight = new Set(); this.again = new Set();
    this.watches = [];
    this.handle = cx.focus_handle();
    this.sendingRules = false; this.rulesNote = null;
    // steer-info.rules: send the rules to the shown session (keys and `steer do`).
    if (!checking()) cx.spawn(async (cx) => {
      for (;;) {
        const c = await nextCommand();
        if (c === "rules") this.sendRules(cx);
        cx.notify();
      }
    });
  }

  // File-only parts (status/segs/rules: 0 child processes) stay fresh whenever
  // the info panel itself is shown, even if the window isn't OS-focused (e.g.
  // side-by-side or driven by `steer do`); git (`rev-list`) waits for focus.
  partReady(part) {
    if (!panelShown("info")) return false;
    return part === "git" ? windowActive() : true;
  }

  refresh(cx, parts) {
    const ctx = this.context();
    if (!ctx.address || checking()) return;
    for (const part of parts) {
      if (this.partReady(part)) this.load(cx, ctx, part);
      else this.stale.add(part);
    }
  }

  // One read of a part at a time; a change while it runs asks for one more.
  load(cx, ctx, part) {
    const key = `${part}\0${ctx.address}\0${ctx.cwd}`;
    if (this.inflight.has(key)) { this.again.add(key); return; }
    this.inflight.add(key);
    cx.spawn(async (cx) => {
      try {
        do {
          this.again.delete(key);
          if (await this.read(part, ctx)) cx.notify();
        } while (this.again.has(key));
      } finally { this.inflight.delete(key); }
    });
  }

  async read(part, ctx) {
    const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
    if (part === "status") {
      const { value } = await readJson(`${appHome()}/run/status/${fileOf(ctx.address)}.json`, null);
      if (same(value, this.status[ctx.address])) return false;
      this.status[ctx.address] = value; return true;
    }
    if (part === "segs") {
      const { value } = await readJson(`${appHome()}/sessions/${fileOf(ctx.address)}/segments.json`, []);
      const segs = Array.isArray(value) ? value : [];
      if (same(segs, this.segs[ctx.address])) return false;
      this.segs[ctx.address] = segs; return true;
    }
    if (part === "git") {
      if (!ctx.cwd) return false;
      const g = await this.gitOf(ctx.cwd);
      if (same(g, this.git[ctx.cwd])) return false;
      this.git[ctx.cwd] = g; return true;
    }
    if (part === "context") {
      if (!ctx.cwd) return false;
      const r = await exec("steer", ["context", "ls", "--json", "--cwd", ctx.cwd]).catch(() => null);
      let entries = [];
      if (r?.code === 0 && r.stdout) {
        try { entries = JSON.parse(r.stdout)?.entries ?? []; } catch { entries = []; }
      }
      if (same(entries, this.ctxBoard[ctx.cwd])) return false;
      this.ctxBoard[ctx.cwd] = entries; return true;
    }
    // rules: steer.json, re-read when it may have changed (compare the text).
    const { value: cfg, broken, text } = await readJson(steerJson(), {});
    if (text === this.rulesText && this.rules !== null) return false;
    this.rulesText = text; this.rulesBroken = broken;
    const c = cfg?.collab ?? {};
    const allowed = (Array.isArray(c.allowed) && c.allowed.length ? c.allowed : ["codex", "claude"]).map((k) => agentByKey(k)?.name ?? k).join(" / ");
    this.rules = `规则：${allowed} · 最多 ${c.max ?? 3} 个 · ${c.new_worktree === false ? "可写不限目录" : "可写须新建 worktree"}`;
    return true;
  }

  // Branch from HEAD; base from git's files (cached per branch); ahead is the one git process.
  async gitOf(cwd) {
    const dirs = await gitDirs(cwd);
    const branch = dirs ? await headBranch(dirs.gitDir, cwd) : null;
    if (!branch) return { branch: null };
    const key = `${cwd}\0${branch}`;
    if (!this.bases.has(key)) this.bases.set(key, await baseOf(dirs, branch));
    const base = this.bases.get(key);
    const r = base ? await exec("git", ["--no-optional-locks", "rev-list", "--count", `${base}..HEAD`], { cwd }).catch(() => null) : null;
    const ahead = r?.code === 0 ? Number(r.stdout.trim()) : null;
    return { branch, base, ahead };
  }

  // The status lines and session archives of every session: two watches on folders that
  // always exist (made once), each batch filtered by the session shown now. Armed again
  // when another session is shown, if a watch ended.
  watchFiles(cx) {
    if (checking() || (this.fileWatches && !this.fileWatches.some((w) => w.failed))) return;
    for (const w of this.fileWatches ?? []) w.stop();
    this.fileWatches = [];
    const status = `${appHome()}/run/status`, sessions = `${appHome()}/sessions`, ctxDir = `${appHome()}/context`;
    const watches = this.fileWatches;
    cx.spawn(async (cx) => {
      await exec("mkdir", ["-p", status, sessions, ctxDir]).catch(() => null);
      if (this.fileWatches !== watches) return;
      watches.push(watchLoop(cx, status, (paths, cx) => {
        const a = this.context().address;
        if (a && paths.some((p) => p === status || p.endsWith("/run/status") || p.endsWith(`/${fileOf(a)}.json`))) this.refresh(cx, ["status"]);
      }));
      watches.push(watchLoop(cx, sessions, (paths, cx) => {
        const a = this.context().address;
        if (a && paths.some((p) => p === sessions || p.endsWith("/sessions") || p.endsWith(`/${fileOf(a)}/segments.json`))) this.refresh(cx, ["segs"]);
      }));
      watches.push(watchLoop(cx, ctxDir, (_paths, cx) => {
        this.refresh(cx, ["context"]);
      }));
    });
  }

  // Follows the shown session's git folder until another one is shown. The repo's common
  // folder holds a worktree's own git folder, the refs and packed-refs: one watch for all.
  watchContext(ctx, cx) {
    for (const w of this.watches) w.stop();
    this.watches = [];
    const token = {};
    this.watchToken = token; // a slower lookup for an earlier session must not attach its watch
    this.watchFiles(cx);
    if (!ctx.address || !ctx.cwd || checking()) return;
    cx.spawn(async (cx) => {
      const dirs = await gitDirs(ctx.cwd);
      if (!dirs || this.watchToken !== token) return;
      const root = dirs.commonDir;
      this.watches.push(watchLoop(cx, root, (paths, cx) => {
        if (this.watchToken !== token) return;
        const refs = paths.filter((p) => !p.includes("/objects/") && !p.endsWith(".lock"));
        if (!touchesRefs(refs, root)) return;
        for (const k of [...this.bases.keys()]) if (k.startsWith(`${ctx.cwd}\0`)) this.bases.delete(k);
        this.refresh(cx, ["git"]);
      }));
    });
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
    return v_flex().mx(S.md).mb(S.sm + S.xxs).px(S.md + S.xxs).py(S.xs + S.xxs).rounded(R.lg).border_1().border_color(t.input).children(children);
  }

  kv(t, k, v, { mono: isMono = false, last = false, link = null } = {}) {
    return h_flex().h(Z.row - S.xxs).items_center().justify_between().gap(S.md).text_size(T.md.size)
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
    const agent = agentByKey(e.program)?.name;
    const wt = e.cwd?.includes("/.worktrees/") ? `可写 · ${e.cwd.split("/").pop()}` : null;
    return [agent, wt].filter(Boolean).join(" · ");
  }

  agentName(program, app) {
    return agentOf(program, app)?.name ?? program?.name ?? "—";
  }

  basic(t, ctx, agent) {
    const st = this.status[ctx.address];
    const status = agent?.status ?? ctx.term?.status;
    const segs = this.segs[ctx.address] ?? [];
    const seg = segs[segs.length - 1];
    const ctxLine = st?.context_used != null
      ? `${st.context_used}%${st.context_size ? ` · ${Math.round(st.context_size * st.context_used / 100000)}K / ${Math.round(st.context_size / 1000).toLocaleString()}K` : ""}`
      : null;
    return this.card(t, [
      this.kv(t, "Agent", h_flex().gap(S.xs + S.xxs).items_center().child(tag(t, agent?.program ?? ctx.term?.program, agent?.app)).child(div().text_color(t.foreground).child(this.agentName(agent?.program ?? ctx.term?.program, agent?.app)))),
      this.kv(t, "模型", st?.model ?? null),
      this.kv(t, "状态", status && status !== "unknown" ? (() => {
        // Looking turns herdr's done into idle; the turn still finished, as the status line says.
        const shown = status === "idle" && st?.state === "done" ? "done" : status;
        return h_flex().gap(S.xs + S.xxs).items_center().child(statusMark(t, shown)).child(div().text_color(t.foreground).child(WORD[shown] ?? shown));
      })() : null),
      this.kv(t, "上下文", ctxLine, { mono: true }),
      ...(st?.quota?.length ? [this.kv(t, "额度", st.quota.join(" · "), { mono: true })] : []),
      this.kv(t, "开始时间", seg?.started ? day(seg.started) : null, { mono: true }),
      this.kv(t, "会话 ID", seg?.native ?? null, { mono: true }),
      this.kv(t, "终端", tid(ctx.address), { mono: true, last: true }),
    ]);
  }

  // Whether the shown session's agent needs the rules sent, and whether this segment has them.
  asksRules(ctx, agent) { return ASK_RULES.has(agentOf(agent?.program ?? ctx.term?.program, agent?.app)?.key); }
  // One send per agent run: its segment's start, or (no segment yet, an agent typed in by
  // hand) the terminal's process.
  rulesKey(ctx) {
    const segs = this.segs[ctx.address] ?? [];
    const started = segs[segs.length - 1]?.started;
    return `${ctx.address}@${started ?? `pid${ctx.term?.pid ?? 0}`}`;
  }
  rulesSent(ctx) { return Boolean((shared(RULES_SENT) ?? {})[this.rulesKey(ctx)]); }

  // `steer rules --send <t>` types the rules into the agent, so only while an agent runs there.
  // `force`: the menu's 告知协作规则 sends again even when this run already has them.
  sendRules(cx, { force = false } = {}) {
    const ctx = this.context();
    const agent = agents().find((a) => a.address === ctx.address) ?? null;
    if (!ctx.address || ctx.child || this.sendingRules || !this.asksRules(ctx, agent)) return;
    this.sendingRules = true; this.rulesNote = null;
    const address = ctx.address;
    cx.spawn(async (cx) => {
      try {
        // The segments may not be read yet (just shown, or a `steer do` while hidden): read
        // them first, so the send is recorded under this run and not sent again.
        await this.read("segs", ctx).catch(() => false);
        const key = this.rulesKey(ctx);
        if (!force && (shared(RULES_SENT) ?? {})[key]) return;
        const refused = await noAgentIn(address);
        if (refused) { this.rulesNote = { address, text: refused }; return; }
        const r = await exec(`${appHome()}/bin/steer`, ["rules", "--send", address], { timeout: 30000 }).catch((e) => ({ code: 1, stdout: "", stderr: String(e) }));
        if (r.code !== 0) {
          const why = (r.stderr || r.stdout || "").trim().split("\n")[0];
          this.rulesNote = { address, text: why ? `没能发送协作规则：${why}` : "没能发送协作规则" };
          return;
        }
        setShared(RULES_SENT, { ...(shared(RULES_SENT) ?? {}), [key]: Date.now() });
      } finally { this.sendingRules = false; cx.notify(); }
    });
    cx.notify();
  }

  summary(t, address, kids, ctx, agent) {
    const n = (s) => kids.filter((k) => k.status === s).length;
    const item = (s, label) => h_flex().gap(S.xs + S.xxs).items_center().text_size(T.md.size).text_color(t.foreground).child(statusMark(t, s)).child(label);
    // Every child this session delegated (the log keeps the ended ones), and
    // 已汇报: a child that finished (its done in the log, or ended), not one still starting.
    const log = (shared("steer.log") ?? {})[address] ?? [];
    const reported = new Set(log.filter((e) => e.kind === "done").map((e) => e.child));
    const ever = new Set([...log.filter((e) => e.kind === "delegate" && e.parent === address).map((e) => e.child), ...kids.map((k) => k.address)]);
    const live = new Map(kids.map((k) => [k.address, k]));
    const done = [...ever].filter((a) => {
      const k = live.get(a);
      if (!k) return true; // ended: done with its work either way
      return k.status === "done" || k.state === "finished" || (k.status !== "working" && k.status !== "blocked" && reported.has(a));
    }).length;
    return this.card(t, [
      h_flex().h(Z.row - S.xxs).items_center().justify_between().text_size(T.md.size)
        .child(div().text_color(t.muted).child("子 Agent")).child(div().font_family(mono()).text_color(t.muted).child(String(ever.size))),
      h_flex().gap(S.md + S.xxs).pb(S.xs + S.xxs)
        .child(item("working", `运行中 ${n("working")}`)).child(item("blocked", `待确认 ${n("blocked")}`)).child(item("done", `已汇报 ${done}`)),
      h_flex().pb(S.sm).gap(S.sm).items_start().text_size(T.sm.size)
        .child(div().flex_1().min_w(0).text_color(this.rulesBroken ? t.blocked : t.dim)
          .child(this.rulesBroken ? `${tilde(steerJson())} 不是有效的 JSON，这里按默认设置` : (this.rules ?? "")))
        .when(this.asksRules(ctx, agent), (el) => el.child(this.rulesSent(ctx)
          ? div().flex_none().text_color(t.dim).child("已告知")
          : div().id("send-rules").flex_none().text_color(t.link).cursor_pointer().on_click((_e, cx) => this.sendRules(cx))
            .child(this.sendingRules ? "正在告知…" : "告知规则"))),
      // Why the rules didn't go, for the session they were sent to.
      ...(this.rulesNote?.address === address ? [div().pb(S.sm).text_size(T.sm.size).text_color(t.blocked).child(this.rulesNote.text)] : []),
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
    const name = (k) => agentByKey(k)?.name ?? k;
    const id = (a) => div().font_family(mono()).text_color(t.dim).child(` ${tid(a)}`);
    const rows = entries.slice(-12).map((e, i) => {
      const text = e.kind === "delegate" ? [div().font_family(mono()).child(tid(e.parent)), div().child(" 委派 "), div().font_semibold().child(e.name), id(e.child)]
        : e.kind === "handoff" ? [div().font_family(mono()).child(tid(e.child)), div().child(` 交接：${name(e.from) ?? "Agent"} → `), div().font_semibold().child(name(e.to))]
        : e.kind === "blocked" ? [div().font_family(mono()).child(tid(e.child)), div().child(` 待确认：${e.name}`)]
        : [div().font_family(mono()).child(tid(e.child)), div().child(` 已完成：${e.name}`)];
      const mark = e.kind === "delegate" || e.kind === "handoff" ? "working" : e.kind;
      return h_flex().id(`log-${i}`).py(S.xs + S.xxs).gap(S.sm + S.xxs).items_start().text_size(T.md.size)
        .when(i < Math.min(entries.length, 12) - 1, (el) => el.border_b_1().border_color(t.border))
        .child(div().flex_none().w(S.xxl + S.sm).font_family(mono()).text_size(T.sm.size).text_color(t.dim).child(hm(e.at)))
        .child(div().pt(S.xxs + 1).child(statusMark(t, mark)))
        .child(v_flex().min_w(0).flex_1()
          .child(h_flex().flex_wrap().text_color(t.foreground).children(text))
          .when(e.kind === "delegate" && Boolean(this.detail(e)), (el) => el.child(div().text_size(T.sm.size).text_color(t.muted).truncate().child(this.detail(e)))));
    });
    return this.card(t, [
      h_flex().h(Z.row - S.xxs).items_center().justify_between().text_size(T.md.size)
        .child(div().text_color(t.muted).child("协作记录"))
        .child(h_flex().text_size(T.sm.size).text_color(t.dim).child(div().child("由 ")).child(div().font_family(mono()).child(tid(address))).child(div().child(" 调度"))),
      ...(rows.length ? rows : [div().pb(S.sm).text_size(T.sm.size).text_color(t.dim).child("还没有子 Agent")]),
    ]);
  }

  // Which agents carried this session, oldest first (DESIGN 7.6). Only when there was a handoff.
  history(t, address) {
    const segs = this.segs[address] ?? [];
    if (segs.length < 2) return null;
    return this.card(t, [
      h_flex().h(Z.row - S.xxs).items_center().justify_between().text_size(T.md.size)
        .child(div().text_color(t.muted).child("历史")).child(div().text_size(T.sm.size).text_color(t.dim).child(`${segs.length} 段`)),
      ...segs.map((s, i) => h_flex().h(Z.control).gap(S.sm + S.xxs).items_center().text_size(T.md.size)
        .when(i < segs.length - 1, (el) => el.border_b_1().border_color(t.border))
        .child(tag(t, { key: s.agent }, null))
        .child(div().flex_1().text_color(t.foreground).child(agentByKey(s.agent)?.name ?? s.agent))
        .child(div().font_family(mono()).text_size(T.sm.size).text_color(t.dim).child(`${day(s.started)} – ${s.ended ? hm(s.ended) : "现在"}`))),
    ]);
  }

  sharedContext(t, ctx) {
    if (!ctx.cwd) return null;
    const entries = this.ctxBoard[ctx.cwd] ?? [];
    const pill = (text) => div().flex_none().px(S.xs + S.xxs).h(16).rounded(R.sm).bg(t.hover).border_1().border_color(t.border)
      .flex().items_center().font_family(mono()).text_size(T.xs.size).text_color(t.muted).child(text);
    const header = h_flex().h(Z.row - S.xxs).items_center().justify_between().gap(S.sm)
      .child(h_flex().items_center().gap(S.xs)
        .child(div().text_size(T.md.size).font_medium().text_color(t.foreground).child("共享上下文"))
        .when(entries.length > 0, (el) => el.child(pill(String(entries.length)))))
      .when(entries.length > 0, (el) => el.child(
        div().id("ctx-clear").text_size(T.sm.size).text_color(t.muted).cursor_pointer().hover((s) => s.text_color(t.foreground))
          .on_click((_e, cx) => cx.spawn(async (cx) => {
            await exec("steer", ["context", "clear", "--cwd", ctx.cwd]).catch(() => null);
            this.refresh(cx, ["context"]);
          })).child("清空")
      ));
    if (!entries.length) {
      return this.card(t, [
        header,
        div().pb(S.xs).text_size(T.sm.size).text_color(t.dim).child("暂无条目 · Agent 可用 steer context set <k> <v> 记录契约"),
      ]);
    }
    return this.card(t, [
      header,
      ...entries.map((e, idx) => v_flex().py(S.xs + S.xxs).gap(S.xxs)
        .when(idx < entries.length - 1, (el) => el.border_b_1().border_color(t.border))
        .child(h_flex().items_center().justify_between().gap(S.xs)
          .child(h_flex().min_w(0).items_center().gap(S.xs)
            .child(div().min_w(0).truncate().font_family(mono()).text_size(T.sm.size).font_medium().text_color(t.foreground).child(e.key))
            .child(pill(e.author || "user")))
          .child(div().id(`ctx-rm-${idx}`).flex_none().w(18).h(18).rounded(R.sm).flex().items_center().justify_center()
            .text_color(t.dim).cursor_pointer().hover((s) => s.bg(t.hover).text_color(t.foreground)).tooltip("删除条目")
            .on_click((_ev, cx) => cx.spawn(async (cx) => {
              await exec("steer", ["context", "rm", e.key, "--cwd", ctx.cwd]).catch(() => null);
              this.refresh(cx, ["context"]);
            })).child(icon("x", 11, t.dim))))
        .child(div().text_size(T.sm.size).text_color(t.muted).child(e.value))),
    ]);
  }

  branch(t, ctx) {
    const g = this.git[ctx.cwd] ?? {};
    const space = spaces().find((s) => s.tabs.some((c) => c.id === ctx.pane?.tab));
    return this.card(t, [
      this.kv(t, "分支", g.branch ?? ctx.pane?.branch ?? null, { mono: true }),
      this.kv(t, "基于", g.base ? `${g.base}${g.ahead ? ` · 领先 ${g.ahead}` : ""}` : null, { mono: true }),
      this.kv(t, "目录", tilde(ctx.cwd) ?? null, { mono: true }),
      this.kv(t, "机器", space?.machine ?? "本机", { last: true }),
    ]);
  }

  footer(t, children) {
    return h_flex().flex_none().h(FOOTER).px(S.md).gap(S.sm).items_center().border_t_1().border_color(t.border).children(children);
  }

  closeMenu(cx) { if (this.menu) { this.menu = false; this.menuClosedAt = Date.now(); cx.notify(); } }

  render(cx) {
    const t = steerTheme();
    const ctx = this.context();
    // Another session shown: follow it and read it now, not at some later tick.
    const key = `${ctx.address}|${ctx.cwd}`;
    if (key !== this.key) {
      this.key = key; this.menu = false; this.confirmKill = null;
      this.watchContext(ctx, cx);
      for (const p of PARTS) this.stale.add(p);
    }
    const rev = shared(CONFIG_REV);
    if (rev !== this.rev) { this.rev = rev; this.stale.add("rules"); }
    if (this.stale.size && ctx.address && !checking() && panelShown("info")) {
      const ready = [...this.stale].filter((p) => this.partReady(p));
      if (ready.length) {
        for (const p of ready) this.stale.delete(p);
        this.refresh(cx, ready);
      }
    }
    const head = h_flex().flex_none().h(Z.header).px(S.lg).gap(S.sm).items_center().border_b_1().border_color(t.border)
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
      const readOnly = (ctx.term?.argv ?? []).some((a) => String(a).includes("（只读"));
      body = [
        this.card(t, [
          this.kv(t, "父会话", `${tid(parent)} ${ptab?.named && ptab.name !== "steer" ? ptab.name : (parentTerm?.name ?? "")}`.trim(), { link: () => parentPane && run("terminal.show", { terminal: parent, pane: parentPane.pane }) }),
          this.kv(t, "任务", ctx.term?.name || ctx.term?.template || null),
          this.kv(t, "权限", readOnly ? "只读" : "可写"),
          this.kv(t, "汇报方式", `hc send ${tid(parent)}`, { mono: true, last: true }),
        ]),
        this.basic(t, ctx, agent),
        this.sharedContext(t, ctx),
        this.branch(t, ctx),
      ].filter(Boolean);
      const arming = this.confirmKill === ctx.address;
      foot = this.footer(t, [
        div().flex_1(),
        button(t, "child-close", arming ? "再点一次关闭" : "关闭", { iconName: "x", onClick: (_e, cx) => {
          if (!arming) {
            // 关闭 ends the agent: ask once more, and forget the ask after a moment.
            const address = ctx.address;
            this.confirmKill = address;
            cx.timer.after(3000, (cx) => { if (this.confirmKill === address) { this.confirmKill = null; cx.notify(); } });
          } else {
            this.confirmKill = null;
            const addr = ctx.address;
            cx.spawn(async () => { await hc(["kill", addr]).catch(() => null); });
          }
          cx.notify();
        } }),
        button(t, "child-interrupt", "中断当前轮", { primary: true, iconName: "square-stop", onClick: (_e, cx) => cx.spawn(async () => { await hc(["interrupt", ctx.address]).catch(() => null); }) }),
      ]);
    } else {
      const kids = terminals().filter((x) => x.parent === ctx.address).map((x) => ({ ...x, status: x.status === "unknown" ? null : x.status }));
      body = [this.basic(t, ctx, agent), this.summary(t, ctx.address, kids, ctx, agent), this.sharedContext(t, ctx), this.log(t, ctx.address), this.history(t, ctx.address), this.branch(t, ctx)].filter(Boolean);
      foot = this.footer(t, [
        iconButton(t, "more", "ellipsis", { size: Z.button, active: this.menu, tooltip: "更多", onClick: (_e, cx) => {
          // The press that closed the menu (outside it) is not a press to reopen it.
          if (!this.menu && Date.now() - this.menuClosedAt < 300) return;
          this.menu = !this.menu;
          if (this.menu) this.handle.focus();
          cx.notify();
        } }),
        div().flex_1(),
        button(t, "handoff", "交接…", { primary: true, iconName: "arrow-right-left",
          onClick: () => openOverlay({ mod: "steer-handoff", kind: "dialog", key: "steer-handoff", width: 640, props: { terminal: ctx.address, pane: ctx.pane?.pane } }) }),
      ]);
    }
    const menu = this.menu && !ctx.child ? v_flex().id("menu").absolute().left(S.md).bottom(FOOTER + S.xs).w(220).p(S.xs).rounded(R.md).bg(t.popover).border_1().border_color(t.input).shadow_md()
      .on_mouse_down_out((_e, cx) => this.closeMenu(cx))
      .children([
        ["delegate", "委派子任务…", () => openOverlay({ mod: "steer-delegate", kind: "dialog", key: "steer-delegate", width: 600, props: { terminal: ctx.address, cwd: ctx.cwd } })],
        ...(this.asksRules(ctx, agent) ? [["send-rules", "告知协作规则", (_e, cx) => this.sendRules(cx, { force: true })]] : []),
        ["rules", "协作规则…", () => run("steer-sidebar.settings:collab")],
        ["resume", "复制恢复命令", (_e, cx) => cx.spawn(async () => { await exec("sh", ["-c", 'printf %s "$1" | pbcopy', "sh", `hc attach ${tid(ctx.address)}`]).catch(() => null); })],
        ["finder", "在 Finder 中显示", (_e, cx) => cx.spawn(async () => { if (ctx.cwd) await exec("open", [ctx.cwd]).catch(() => null); })],
        ...(isSteerWorktree(ctx.cwd) ? [["clean-wt", "清理此 worktree", (_e, cx) => cx.spawn(async () => {
          const r = await cleanupWorktree(exec, ctx.cwd);
          notify(r.ok ? { title: "已清理 worktree", body: tilde(ctx.cwd), level: "info" } : { title: "无法清理 worktree", body: r.error || "可能有未提交的改动", level: "warning" });
        })]] : []),
      ].map(([id, label, act]) => h_flex().id(`menu-${id}`).h(Z.control).px(S.sm + S.xxs).rounded(R.md - S.xxs).items_center().text_size(T.md.size).text_color(t.foreground)
        .cursor_pointer().hover((s) => s.bg(t.hover)).on_click((e, cx) => { this.menu = false; act(e, cx); cx.notify(); }).child(label))) : null;
    return v_flex().id("info").size_full().relative().track_focus(this.handle)
      .on_key_down((e, cx) => {
        if (e.key !== "escape") return;
        if (this.menu) { this.closeMenu(cx); cx.stop_propagation(); }
        else if (this.confirmKill) { this.confirmKill = null; cx.notify(); cx.stop_propagation(); }
      })
      .child(head)
      .child(scrollY("info-body", v_flex().w_full().pt(S.md).children(body)))
      .child(foot)
      .when(Boolean(menu), (el) => el.child(menu));
  }
}
