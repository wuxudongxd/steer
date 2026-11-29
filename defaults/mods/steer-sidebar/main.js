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
import { spaces, agents, panes, terminals, focused, exec, run, theme, shared, setShared, openOverlay, setBadge, checking, props, nextCommand, appHome } from "herdr";
import { S, R, Z, T, icon, iconButton, button, tag, statusMark, WORD, ago, tid, mono, agentOf } from "./kit.js";

const REFRESH = 30000;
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
    this.refresh(cx);
    cx.timer.every(REFRESH, (cx) => this.refresh(cx));
    if (checking()) return;
    // Agents lost with their shell (reboot, core crash) come back on their own
    // conversation: at start, and when the terminals change (a core restarting).
    this.resume(cx);
    // steer-sidebar.<command>: Steer's dialogs for the palette, keys and `steer do`.
    cx.spawn(async () => { for (;;) this.command(await nextCommand()); });
  }

  resume(cx) {
    cx.spawn(async () => { await exec(`${appHome()}/bin/steer`, ["resume", "--auto"], { timeout: 60000 }).catch(() => null); });
  }

  command(c) {
    const f = focused();
    const pane = panes().find((p) => p.pane === f?.pane);
    const terminal = pane?.terminal;
    if (c === "launch") openOverlay({ mod: "steer-launch", kind: "dialog", width: 520 });
    else if (c === "handoff" && terminal) openOverlay({ mod: "steer-handoff", kind: "dialog", width: 640, props: { terminal, pane: pane.pane } });
    else if (c === "delegate" && terminal) openOverlay({ mod: "steer-delegate", kind: "dialog", width: 600, props: { terminal, cwd: pane.cwd } });
    else if (c === "settings" || c.startsWith("settings:")) {
      const page = c.split(":")[1] ?? "general";
      openOverlay({ mod: "steer-settings", kind: "window", key: "steer-settings", width: 960, height: 640, props: { page } });
      if (c.includes(":")) run(`steer-settings.page:${page}`); // already open: turn to that page
    }
  }

  // Where a space is now: its first terminal's live folder, else where it was made.
  place(s, ps) {
    const tabs = new Set(s.tabs.map((c) => c.id));
    return ps.find((p) => tabs.has(p.tab) && p.cwd)?.cwd || s.folder || "";
  }

  refresh(cx) {
    if (checking()) return;
    this.resume(cx);
    const ps = panes();
    const places = [...new Set(spaces().filter((s) => !s.machine).map((s) => this.place(s, ps)).filter(Boolean))];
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
      if (!groups.has(key)) groups.set(key, { key, name: project, machine: s.machine, rows: [] });
      for (const tab of s.tabs) {
        const agent = as.find((a) => a.tab === tab.id) ?? null;
        const pane = ps.find((p) => p.tab === tab.id && p.terminal === (agent?.address ?? p.terminal)) ?? null;
        const address = agent?.address ?? pane?.terminal ?? null;
        const program = agent?.program ?? pane?.program;
        const children = address ? this.children(ts, address) : [];
        groups.get(key).rows.push({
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
      address: t.address, program: t.program, app: t.report?.app ?? null,
      title: t.name || t.template || t.program?.name || tid(t.address),
      status: t.status === "unknown" ? null : t.status, parent,
      selected: f?.shown === t.address,
      children: this.children(ts, t.address, depth + 1),
    }));
  }

  matches(row) {
    if (!this.query) return true;
    const q = this.query.toLowerCase();
    // Its title, the agent it runs, its terminal id and folder.
    const agent = agentOf(row.program, row.app)?.name ?? row.program?.name;
    return [row.title, row.tab?.name, tid(row.address), agent, row.pane?.cwd?.split("/").pop()].some((s) => s && s.toLowerCase().includes(q))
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
    if (row.status === "done") return div().flex_none().text_size(T.sm.size).text_color(t.muted).child(WORD.done);
    if (row.address) {
      return div().flex_none().font_family(mono()).text_size(T.xs.size).text_color(t.dim).child(tid(row.address));
    }
    return div().flex_none().text_size(T.sm.size).text_color(t.dim).child(ago(row.changed));
  }

  row(t, id, row, depth, onClick) {
    return h_flex().id(id).h(Z.row).pl(S.sm + depth * 16).pr(S.sm).gap(S.sm).rounded(R.md).items_center()
      .cursor_pointer().when(row.selected, (el) => el.bg(t.selected)).hover((s) => s.bg(row.selected ? t.selected : t.hover))
      .on_click((_e, cx) => onClick(cx))
      .when(depth > 0, (el) => el.child(div().flex_none().w(1).h(Z.row).bg(t.border).ml(-10).mr(1)))
      .child(statusMark(t, row.status ?? "idle"))
      .child(tag(t, row.program, row.app))
      .child(div().flex_1().min_w(0).truncate().text_size(T.md.size).text_color(t.foreground).child(row.title))
      .child(this.meta(t, row));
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
    for (const g of groups) {
      const rows = g.rows.filter((r) => this.matches(r));
      if (!rows.length) continue;
      out.push(h_flex().h(28).px(S.sm).mt(S.sm).items_center().gap(S.xs + 2).text_size(T.sm.size).text_color(t.dim)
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
      this.row(t, `inbox-${i}-${r.address ?? r.tab?.id}`, r, 0, () => (r === owner ? this.open(r) : this.openChild(r, all))));
  }

  segment(t, count) {
    const view = this.view();
    const seg = (id, label, extra) => h_flex().id(`seg-${id}`).flex_1().h(26).rounded(R.md - 2).gap(S.xs + 2).justify_center().items_center()
      .cursor_pointer().text_size(T.sm.size)
      .when(view === id, (el) => el.bg(t.surface).border_1().border_color(t.input).text_color(t.foreground))
      .when(view !== id, (el) => el.text_color(t.muted))
      .on_click(() => setShared("steer.sidebar.view", id))
      .child(icon(id === "inbox" ? "inbox" : "folder", 13, view === id ? t.foreground : t.muted))
      .child(label).when(Boolean(extra), (el) => el.child(extra));
    const badge = count ? div().px(5).h(16).rounded(R.sm).bg(t.badge_bg ?? t.accent).text_color(t.badge_fg ?? t.accent_foreground)
      .text_size(T.xs.size).font_family(mono()).flex().items_center().child(String(count)) : null;
    return h_flex().mx(S.sm).p(2).gap(2).rounded(R.md).bg(t.hover)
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
    if (!events.length) return;
    const log = { ...(shared("steer.log") ?? {}) };
    // Seen before a restart: a child already in the log is not a new delegation,
    // and a state it last had is not news.
    const last = (e) => (log[e.root] ?? []).filter((x) => x.child === e.child).pop();
    const fresh = events.filter((e) => (e.kind === "delegate" ? !last(e) : last(e)?.kind !== e.kind));
    if (!fresh.length) return;
    for (const e of fresh) log[e.root] = [...(log[e.root] ?? []), e].slice(-60);
    setShared("steer.log", log);
  }

  render() {
    const t = theme();
    if (this.top) {
      return h_flex().size_full().pr(S.sm).items_center()
        .child(div().flex_1())
        .child(iconButton(t, "new-session", "plus", { size: 26, onClick: () => openOverlay({ mod: "steer-launch", kind: "dialog", width: 520 }) }));
    }
    this.record(terminals());
    const groups = this.sessions();
    const all = groups.flatMap((g) => g.rows);
    let inboxCount = 0;
    const count = (r) => { if (r.status === "blocked" || r.status === "done") inboxCount++; r.children.forEach(count); };
    all.forEach(count);
    const blocked = all.filter((r) => r.status === "blocked").length;
    if (this.lastBadge !== blocked) { this.lastBadge = blocked; setBadge(blocked ? String(blocked) : null); }

    const searching = Boolean(this.query);
    const list = searching || this.view() === "workspace" ? this.tree(t, groups) : this.inbox(t, groups);

    return v_flex().size_full()
      .child(h_flex().id("search").mx(S.sm).mb(S.sm).h(Z.control).px(S.sm + 2).gap(S.sm).rounded(R.md).bg(t.hover).items_center()
        .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
        .child(icon("search", 14, t.dim))
        .child(Input.new(this.search).flex_1().h_full().text_size(T.md.size).text_color(t.foreground)))
      .child(searching
        ? h_flex().mx(S.sm).h(30).px(S.sm).items_center().text_size(T.sm.size).text_color(t.dim)
          .child(`搜索结果 · ${all.filter((r) => this.matches(r)).length} 个会话`)
        : this.segment(t, inboxCount))
      .child(v_flex().id("tree").flex_1().min_h(0).px(S.xs).pt(S.xs).overflow_y_scrollbar()
        .children(list.length ? list : [v_flex().px(S.md).py(S.lg).gap(S.sm + 2).items_start().text_size(T.sm.size).text_color(t.dim)
          .child(searching ? "没有匹配的会话" : this.view() === "inbox" ? "没有待确认的会话" : "还没有会话")
          .when(!searching && this.view() !== "inbox", (el) => el.child(button(t, "empty-new", "新建会话", { iconName: "plus",
            onClick: () => openOverlay({ mod: "steer-launch", kind: "dialog", width: 520 }) })))]))
      .child(h_flex().h(44).px(S.sm).items_center()
        .child(iconButton(t, "settings", "settings", { size: 28, onClick: () => openOverlay({ mod: "steer-settings", kind: "window", key: "steer-settings", width: 960, height: 640 }) })));
  }
}
