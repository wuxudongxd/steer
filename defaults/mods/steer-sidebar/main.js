// Steer's sidebar (DESIGN 4, 7.2). Top part (props.part = "top"): room for the
// window buttons and "+". Body: session search, Inbox / Workspace, then the
// session tree: projects (a repo, its worktrees folded in), one row per tab
// (a session), sub-agents under the session that started them. Footer: settings.
//
// A session is a tab; its agent is the tab's first agent terminal. Sub-agents
// are core terminals whose `parent` is that agent (hc run), shown in the
// parent's pane on click (terminal.show), so they keep ending with it.

import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { spaces, agents, panes, terminals, terminalRows, focused, hc, exec, run, shared, setShared, openOverlay, setBadge, updates, checking, props, nextCommand } from "herdr";
import { S, R, Z, T, icon, iconButton, button, tag, statusMark, WORD, ago, tid, mono, agentOf, highlight, searchBox, steerTheme } from "./kit.js";

const WEEK = 7 * 86400000;
// Settings fill the whole window (size "fill"); a host without "fill" ignores it and uses width / height.
const SETTINGS = (page) => ({ mod: "steer-settings", kind: "window", key: "steer-settings", size: "fill", width: 960, height: 640, props: { page } });
const base = (p) => p.replace(/\/+$/, "").split("/").pop();
// The repo a git folder belongs to (worktrees share the main checkout's).
function repoName(common) {
  if (common.endsWith("/.git")) return base(common.slice(0, -5));
  const own = base(common);
  return own === ".bare" ? base(common.slice(0, -own.length - 1)) : own.replace(/\.git$/, "");
}

export default class Sidebar extends View {
  init(_props, cx) {
    this.top = props()?.part === "top";
    if (this.top) return;
    this.repos = {}; // place -> repo name | null
    this.query = "";
    this.search = InputState.new({ placeholder: "搜索会话" });
    this.search.on("change", (_e, cx) => { this.query = this.search.value().trim(); cx.notify(); });
    this.search.on("focus", (_e, cx) => { this.searchFocused = true; cx.notify(); });
    this.search.on("blur", (_e, cx) => { this.searchFocused = false; cx.notify(); });
    // Nothing here runs on a timer. Repo names are looked up once per folder;
    // crash auto-resume runs in-process in the app's background event loop.
    if (checking()) return;
    // steer-sidebar.<command>: Steer's dialogs for the palette, keys and `steer do`.
    cx.spawn(async (cx) => { for (;;) { const c = await nextCommand(); this.command(c); cx.notify(); } });
  }

  /** Last meaningful prompt/question line from a blocked terminal (0 processes, in-memory). */
  blockedHint(address) {
    if (!address || checking()) return null;
    try {
      const probe = terminalRows(address, 0, 1);
      if (!probe || !probe.total) return null;
      const from = Math.max(0, probe.total - 14);
      const snap = terminalRows(address, from, probe.total - from);
      const lines = (snap?.rows ?? []).map((r) => (r.cells ?? []).map((c) => c.text || " ").join("").trim()).filter(Boolean);
      for (let i = lines.length - 1; i >= 0; i--) {
        const s = lines[i];
        if (/^[─━═╭╮╰╯│┃┌┐└┘├┤┬┴┼\s]+$/.test(s)) continue;
        if (/(○ 空闲|● 运行中|✓ 已完成|◆ 待确认|Context \d+%|GHOSTTY|Press ESC|查看帮助)/i.test(s)) continue;
        if (s.length < 3) continue;
        return s.length > 56 ? `${s.slice(0, 56)}…` : s;
      }
    } catch { return null; }
    return null;
  }

  command(c) {
    const f = focused();
    const pane = panes().find((p) => p.pane === f?.pane);
    const terminal = pane?.terminal;
    if (c === "launch") openOverlay({ mod: "steer-launch", kind: "dialog", key: "steer-launch", width: 520 });
    else if (c === "handoff" && terminal) openOverlay({ mod: "steer-handoff", kind: "dialog", key: "steer-handoff", width: 640, props: { terminal, pane: pane.pane } });
    else if (c === "delegate" && terminal) openOverlay({ mod: "steer-delegate", kind: "dialog", key: "steer-delegate", width: 600, props: { terminal, cwd: pane.cwd } });
    else if (c === "settings" || c.startsWith("settings:")) {
      const page = c.split(":")[1] ?? "general";
      openOverlay(SETTINGS(page));
      if (c.includes(":")) run(`steer-settings.page:${page}`); // already open: turn to that page
    }
  }

  // Where a space is now: its first terminal's live folder, else where it was made.
  place(s, ps) {
    const tabs = new Set(s.tabs.map((c) => c.id));
    return ps.find((p) => tabs.has(p.tab) && p.cwd)?.cwd || s.folder || "";
  }

  // The repo each folder belongs to, asked once per folder (a folder doesn't change repo).
  lookupRepos(cx) {
    const ps = panes();
    const places = [...new Set(spaces().filter((s) => !s.machine).map((s) => this.place(s, ps)).filter(Boolean))]
      .filter((p) => !(p in this.repos));
    if (!places.length) return;
    for (const place of places) this.repos[place] = null;
    cx.spawn(async (cx) => {
      let changed = false;
      for (const place of places) {
        const r = await exec("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd: place }).catch(() => null);
        const name = r?.code === 0 ? repoName(r.stdout.trim()) : null;
        if (this.repos[place] !== name) { this.repos[place] = name; changed = true; }
      }
      if (changed) cx.notify();
    });
  }

  view() { return shared("steer.sidebar.view") ?? "workspace"; }

  // Every session, grouped by project, with its sub-agents.
  sessions() {
    const ps = panes(), as = agents(), ts = terminals();
    const f = focused();
    const groups = new Map();
    for (const s of spaces()) {
      const place = this.place(s, ps);
      const project = (place && this.repos[place]) || s.name;
      const key = JSON.stringify([s.machine ?? null, project]);
      if (!groups.has(key)) groups.set(key, { key, name: project, folder: !s.machine ? place : null, machine: s.machine, rows: [] });
      else if (!groups.get(key).folder && !s.machine && place) groups.get(key).folder = place;
      for (const tab of s.tabs) {
        const agent = as.find((a) => a.tab === tab.id) ?? null;
        const pane = ps.find((p) => p.tab === tab.id && p.terminal === (agent?.address ?? p.terminal)) ?? null;
        const address = agent?.address ?? pane?.terminal ?? null;
        const program = agent?.program ?? pane?.program;
        const children = address ? this.children(ts, address) : [];
        const labels = ts.find((x) => x.address === address)?.labels ?? {};
        groups.get(key).rows.push({ labels,
          space: s, tab, agent, pane, address, program, app: agent?.app ?? pane?.app,
          title: tab.named && tab.name !== "steer" ? tab.name : ([agent?.pane_name, pane?.name].find((n) => n && n !== "steer") || agentOf(program, agent?.app ?? pane?.app)?.name || program?.name || tab.name),
          status: tab.status, changed: tab.changed_at,
          selected: s.active && tab.active && !(f?.shown && f.shown !== pane?.terminal),
          children,
        });
      }
    }
    return [...groups.values()];
  }

  children(ts, parent, depth = 0) {
    if (depth > 3) return [];
    const f = focused();
    return ts.filter((t) => t.parent === parent).map((t) => ({
      address: t.address, program: t.program, app: t.report?.app ?? null, labels: t.labels ?? {},
      title: t.name || t.template || t.program?.name || tid(t.address),
      status: t.status === "unknown" ? null : t.status, parent,
      selected: f?.shown === t.address,
      children: this.children(ts, t.address, depth + 1),
    }));
  }

  matches(row) {
    if (!this.query) return true;
    const q = this.query.toLowerCase();
    // Its title, the agent it runs, its terminal id, folder and labels (hc label).
    const agent = agentOf(row.program, row.app)?.name ?? row.program?.name;
    const labels = Object.entries(row.labels ?? {}).flatMap(([k, v]) => [k, `${k}=${v}`]);
    return [row.title, row.tab?.name, tid(row.address), agent, row.pane?.cwd?.split("/").pop(), ...labels].some((s) => s && String(s).toLowerCase().includes(q))
      || row.children.some((c) => this.matches(c));
  }

  open(row) {
    run("space.select", { id: row.space.id });
    run("tab.select", { id: row.tab.id });
    if (row.pane?.terminal) run("terminal.show", { terminal: row.pane.terminal, pane: row.pane.pane });
  }

  openChild(child, rows) {
    const owner = rows.find((r) => r.address && this.within(r, child.address));
    if (!owner?.pane) return run("terminal.peek", { terminal: child.address });
    // Swap the child in before its tab shows, so the parent is never on screen
    // (and marked seen) on the way: looking at a child is looking at the child.
    run("terminal.show", { terminal: child.address, pane: owner.pane.pane });
    run("space.select", { id: owner.space.id });
    run("tab.select", { id: owner.tab.id });
  }

  within(row, address) {
    return row.children.some((c) => c.address === address || this.within(c, address));
  }

  // DESIGN 7.2: 待确认 > 已完成 > terminal id (a live terminal) > time (ended).
  meta(t, row) {
    if (row.status === "blocked") return div().flex_none().text_size(T.sm.size).text_color(t.blocked).child(WORD.blocked);
    // A sub-agent that finished has reported to its parent (DESIGN 8).
    if (row.status === "done") return div().flex_none().text_size(T.sm.size).text_color(t.muted).child(row.parent ? WORD.reported : WORD.done);
    if (row.address) {
      return div().flex_none().font_family(mono()).text_size(T.xs.size).text_color(t.dim).child(tid(row.address));
    }
    return div().flex_none().text_size(T.sm.size).text_color(t.dim).child(ago(row.changed));
  }

  row(t, id, row, depth, onClick, { inbox = false } = {}) {
    const hint = inbox && row.status === "blocked" ? this.blockedHint(row.address) : null;
    const canClose = row.selected || (depth > 0 && row.status === "done");
    const closeAct = (cx) => {
      if (depth === 0 && row.tab?.id) {
        run("tab.close", { id: row.tab.id });
      } else if (row.address) {
        cx.spawn(async () => { await hc(["kill", row.address]).catch(() => null); });
      }
    };
    const main = h_flex().w_full().gap(S.sm).items_center()
      .when(depth > 0, (el) => el.child(div().flex_none().w(1).h(Z.row).bg(t.border).ml(-(S.sm + S.xxs)).mr(1)))
      .child(statusMark(t, row.status ?? "idle"))
      .child(tag(t, row.program, row.app))
      .child(h_flex().flex_1().min_w(0).text_size(T.md.size).text_color(t.foreground).child(highlight(t, row.title, this.query)))
      .child(this.meta(t, row))
      .when(canClose, (el) => el.child(div().id(`close-${id}`).flex_none().w(18).h(18).rounded(R.sm).flex().items_center().justify_center()
        .text_color(t.dim).hover((s) => s.bg(t.hover).text_color(t.foreground)).tooltip(depth > 0 ? "关闭子会话" : "关闭会话")
        .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
        .on_click((_e, cx) => { cx.stop_propagation(); closeAct(cx); })
        .child(icon("x", 11, t.dim))));
    if (!hint) {
      return h_flex().id(id).h(Z.row).pl(S.sm + depth * S.lg).pr(S.sm).rounded(R.md).items_center()
        .cursor_pointer().when(row.selected, (el) => el.bg(t.selected)).hover((s) => s.bg(row.selected ? t.selected : t.hover))
        .on_click((_e, cx) => onClick(cx)).child(main);
    }
    return v_flex().id(id).pl(S.sm + depth * S.lg).pr(S.sm).py(S.xs + S.xxs).gap(S.xxs).rounded(R.md)
      .cursor_pointer().when(row.selected, (el) => el.bg(t.selected)).hover((s) => s.bg(row.selected ? t.selected : t.hover))
      .on_click((_e, cx) => onClick(cx))
      .child(main)
      .child(div().pl(28).truncate().text_size(T.sm.size).text_color(t.blocked).child(hint));
  }

  tree(t, groups) {
    const all = groups.flatMap((g) => g.rows);
    const out = [];
    const childRows = (children, depth, prefix) => {
      for (const c of children) {
        if (this.query && !this.matches(c)) continue;
        out.push(this.row(t, `${prefix}-${c.address}`, c, depth, () => this.openChild(c, all)));
        childRows(c.children, depth + 1, `${prefix}-${c.address}`);
      }
    };
    for (let gi = 0; gi < groups.length; gi++) {
      const g = groups[gi];
      const rows = g.rows.filter((r) => this.matches(r));
      if (!rows.length) continue;
      out.push(h_flex().h(Z.button).px(S.sm).mt(S.sm).items_center().gap(S.xs + S.xxs).text_size(T.sm.size).text_color(t.dim)
        .child(div().truncate().child(g.name))
        .when(Boolean(g.machine), (el) => el.child(icon("server", 12, t.dim)).child(div().child(g.machine)))
        .child(div().flex_1())
        .child(div().font_family(mono()).child(String(rows.length))));
      for (const r of rows) {
        out.push(this.row(t, `row-${r.tab.id}`, r, 0, () => this.open(r)));
        childRows(r.children, 1, `row-${r.tab.id}`);
      }
    }
    return out;
  }

  inbox(t, groups) {
    const all = groups.flatMap((g) => g.rows);
    const need = [];
    const walk = (r, owner) => {
      if (r.status === "blocked" || r.status === "done") need.push({ r, owner });
      for (const c of r.children) walk(c, owner);
    };
    for (const r of all) walk(r, r);
    return need.filter(({ r }) => this.matches(r)).map(({ r, owner }, i) =>
      this.row(t, `inbox-${i}-${r.address ?? r.tab?.id}`, r, 0, () => (r === owner ? this.open(r) : this.openChild(r, all)), { inbox: true }));
  }

  segment(t, count) {
    const view = this.view();
    const seg = (id, label, extra) => h_flex().id(`seg-${id}`).flex_1().h(Z.control - 2 * S.xxs).rounded(R.md - S.xxs).gap(S.xs + S.xxs).justify_center().items_center()
      .cursor_pointer().text_size(T.sm.size)
      .when(view === id, (el) => el.bg(t.surface).border_1().border_color(t.input).text_color(t.foreground))
      .when(view !== id, (el) => el.text_color(t.muted))
      .on_click(() => setShared("steer.sidebar.view", id))
      .child(icon(id === "inbox" ? "inbox" : "folder", 13, view === id ? t.foreground : t.muted))
      .child(label).when(Boolean(extra), (el) => el.child(extra));
    const badge = count ? div().px(S.xs).h(Z.icon).rounded(R.sm).bg(t.badge_bg ?? t.accent).text_color(t.badge_fg ?? t.accent_foreground)
      .text_size(T.xs.size).font_family(mono()).flex().items_center().child(String(count)) : null;
    return h_flex().mx(S.sm).p(S.xxs).gap(S.xxs).rounded(R.md).bg(t.hover)
      .child(seg("inbox", "收件箱", badge)).child(seg("workspace", "工作区", null));
  }

  // The collaboration log (DESIGN 7.2 协作记录), per main session: a child
  // appearing is a delegation, then its waits and finishes. Kept in shared
  // state so the info panel shows it and it survives restarts. The sidebar
  // records because it is always on screen; the panel only reads.
  record(ts) {
    if (checking()) return;
    const seen = this.seen ?? (this.seen = new Map());
    const first = !this.recorded;
    this.recorded = true;
    const rootOf = (addr) => {
      let a = addr, guard = 0;
      for (;;) {
        const p = ts.find((x) => x.address === a)?.parent;
        if (!p || guard++ > 8) return a;
        a = p;
      }
    };
    const live = new Set(ts.map((x) => x.address));
    // Keep what was seen only for terminals that still exist.
    for (const a of [...seen.keys()]) if (!live.has(a)) seen.delete(a);
    const events = [];
    for (const term of ts) {
      if (!term.parent) continue;
      const status = term.status === "unknown" ? null : term.status;
      const before = seen.get(term.address);
      seen.set(term.address, status);
      if (first) continue;
      const base = { at: Date.now(), parent: term.parent, root: rootOf(term.parent), child: term.address,
        name: term.name || term.template || term.program?.name || tid(term.address), program: term.program?.key ?? null, cwd: term.cwd ?? null };
      if (before === undefined) events.push({ ...base, kind: "delegate" });
      else if (status !== before && (status === "blocked" || status === "done")) events.push({ ...base, kind: status });
    }
    const log = { ...(shared("steer.log") ?? {}) };
    // A session that is gone, with nothing new for a week, leaves the log (once per start, then with each write).
    let pruned = false;
    if (first || events.length) {
      const now = Date.now();
      for (const [root, entries] of Object.entries(log)) {
        const newest = Math.max(0, ...(entries ?? []).map((e) => e.at ?? 0));
        if (!live.has(root) && now - newest > WEEK) { delete log[root]; pruned = true; }
      }
    }
    if (!events.length) { if (pruned) setShared("steer.log", log); return; }
    // Seen before a restart: a child already in the log is not a new delegation,
    // and a state it last had is not news.
    const last = (e) => (log[e.root] ?? []).filter((x) => x.child === e.child).pop();
    const fresh = events.filter((e) => (e.kind === "delegate" ? !last(e) : last(e)?.kind !== e.kind));
    if (!fresh.length) { if (pruned) setShared("steer.log", log); return; }
    for (const e of fresh) log[e.root] = [...(log[e.root] ?? []), e].slice(-60);
    setShared("steer.log", log);
  }

  render(cx) {
    const t = steerTheme();
    if (this.top) {
      return h_flex().size_full().pr(S.sm).items_center()
        .child(div().flex_1())
        .child(iconButton(t, "new-session", "plus", { size: Z.button, tooltip: "新建会话", onClick: () => openOverlay({ mod: "steer-launch", kind: "dialog", key: "steer-launch", width: 520 }) }));
    }
    const ts = terminals();
    this.record(ts);
    if (!checking()) this.lookupRepos(cx);
    const groups = this.sessions();
    const all = groups.flatMap((g) => g.rows);
    // The inbox and the Dock badge count the same rows: sessions and sub-agents alike.
    let inboxCount = 0, blocked = 0;
    const count = (r) => {
      if (r.status === "blocked" || r.status === "done") inboxCount++;
      if (r.status === "blocked") blocked++;
      r.children.forEach(count);
    };
    all.forEach(count);
    if (this.lastBadge !== blocked) { this.lastBadge = blocked; setBadge(blocked ? String(blocked) : null); }

    const searching = Boolean(this.query);
    const list = searching || this.view() === "workspace" ? this.tree(t, groups) : this.inbox(t, groups);

    const updateInfo = !checking() ? updates?.() : null;
    const readyVer = updateInfo?.app?.ready ?? null;
    const coreEnv = updateInfo?.core_env;
    const dirtyCore = coreEnv?.dirty === true;
    const dirtyIssues = Array.isArray(coreEnv?.issues) ? coreEnv.issues.join("、") : "";
    return v_flex().size_full()
      .child(searchBox(t, "search", this.search, this.searchFocused).mx(S.sm).mb(S.sm))
      .child(searching
        ? h_flex().mx(S.sm).h(Z.control).px(S.sm).items_center().text_size(T.sm.size).text_color(t.dim)
          .child(`搜索结果 · ${all.filter((r) => this.matches(r)).length} 个会话`)
        : this.segment(t, inboxCount))
      .child(v_flex().id("tree").flex_1().min_h(0).px(S.sm).pt(S.xs).overflow_y_scrollbar()
        .children(list.length ? list : [v_flex().px(S.md).py(S.lg).gap(S.sm + S.xxs).items_start().text_size(T.sm.size).text_color(t.dim)
          .child(searching ? "没有匹配的会话" : this.view() === "inbox" ? "收件箱是空的" : "还没有会话")
          .when(!searching && this.view() !== "inbox", (el) => el.child(button(t, "empty-new", "新建会话", { iconName: "plus",
            onClick: () => openOverlay({ mod: "steer-launch", kind: "dialog", key: "steer-launch", width: 520 }) })))]))
      .child(h_flex().h(Z.header).px(S.sm).gap(S.sm).items_center()
        .child(iconButton(t, "settings", "settings", { size: Z.button, tooltip: "设置", onClick: () => openOverlay(SETTINGS("general")) }))
        .when(dirtyCore, (el) => el.child(h_flex().id("sidebar-clean-core").h(Z.button - S.xs).px(S.sm).gap(S.xs).rounded(R.md).items_center()
          .bg(t.selected).border_1().border_color(t.input).cursor_pointer().hover((s) => s.bg(t.hover))
          .text_size(T.xs.size).text_color(t.foreground)
          .tooltip(`herdr-core 继承了宿主污染（${dirtyIssues}），点击无感重启以清理环境（终端保活）`)
          .on_click(() => run("app.restart_core_clean"))
          .child(div().w(6).h(6).rounded(R.full).bg(t.blocked))
          .child("清理环境")))
        .when(Boolean(readyVer), (el) => el.child(h_flex().id("sidebar-update").h(Z.button - S.xs).px(S.sm).gap(S.xs).rounded(R.md).items_center()
          .bg(t.selected).border_1().border_color(t.input).cursor_pointer().hover((s) => s.bg(t.hover))
          .text_size(T.xs.size).text_color(t.foreground).tooltip(`点击重启并更新到 v${readyVer}`)
          .on_click(() => run("app.restart"))
          .child(div().w(6).h(6).rounded(R.full).bg(t.done))
          .child(`更新 v${readyVer}`))));
  }
}
