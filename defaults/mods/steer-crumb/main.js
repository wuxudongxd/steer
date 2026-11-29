// Steer's top bar (DESIGN 4): only the breadcrumb. branch · task · t4; in a
// child agent's view the parent's id comes first and goes back to it:
// t4 › branch · task · t8. No project name (the sidebar group says it), no buttons.
//
// Nothing here polls. A pane's branch comes with panes(); a child agent has
// no pane, so its branch is read from its git HEAD file (no git process) when
// it is first shown and again whenever that HEAD changes on disk.

import { View, div } from "gpui-kit";
import { h_flex } from "gpui-base";
import { focused, panes, terminals, spaces, agents, layout, run } from "herdr";
import { S, R, T, Z, icon, iconButton, findNode, mono, tid, tidChip, agentOf, gitDirs, headBranch, watchLoop, steerTheme } from "./kit.js";

export default class Crumb extends View {
  init(_props, cx) {
    this.branches = {}; // child address -> branch | null
    this.watched = null; // { address, handle }
  }

  // Shows a child's branch, and follows it while that child is the one shown.
  follow(child, cx) {
    const key = child ? `${child.address}|${child.cwd}` : null;
    if ((this.watched?.key ?? null) === key) return;
    this.watched?.handle?.stop();
    this.watched = child ? { key, handle: null } : null;
    if (!child?.cwd) return;
    const mine = this.watched;
    cx.spawn(async (cx) => {
      const dirs = await gitDirs(child.cwd);
      if (this.watched !== mine) return;
      const read = async (cx) => {
        const b = await headBranch(dirs?.gitDir, child.cwd);
        if (this.branches[child.address] !== b) { this.branches[child.address] = b; cx.notify(); }
      };
      await read(cx);
      if (dirs && this.watched === mine) {
        mine.handle = watchLoop(cx, dirs.gitDir, (paths, cx) => {
          if (paths.some((p) => p.endsWith("/HEAD") || p === dirs.gitDir)) read(cx);
        });
      }
    });
  }

  child() {
    const f = focused();
    const pane = panes().find((p) => p.pane === f?.pane);
    if (!f?.shown || !pane || f.shown === pane.terminal) return null;
    return terminals().find((t) => t.address === f.shown) ?? null;
  }

  render(cx) {
    const t = steerTheme();
    const f = focused();
    const pane = panes().find((p) => p.pane === f?.pane);
    const tab = spaces().flatMap((s) => s.tabs).find((c) => c.id === f?.tab);
    const child = this.child();
    this.follow(child, cx);

    const branch = child ? this.branches[child.address] : pane?.branch;
    const task = child ? (child.name || child.template || child.program?.name || "") : (tab?.named && tab.name !== "steer" ? tab.name : (agentOf(pane?.program, agents().find((a) => a.address === pane?.terminal)?.app ?? pane?.app)?.name || pane?.name || tab?.name || ""));
    const address = child ? child.address : pane?.terminal;
    const sep = (s) => div().flex_none().text_color(t.dim).child(s);

    const sidebarHidden = findNode(layout(), "sidebar")?.hidden === true;
    let row = h_flex().size_full().px(S.lg).gap(S.sm).items_center().text_size(T.md.size).min_w(0);
    if (sidebarHidden) {
      row = row.child(iconButton(t, "show-sidebar", "panel-right", { size: Z.button, tooltip: "显示侧栏 (⌘B)", onClick: () => run("layout.show", { id: "sidebar" }) }));
    }
    if (child && pane?.terminal) {
      row = row.child(div().id("crumb-parent").flex_none().font_family(mono()).text_size(T.sm.size).text_color(t.link).cursor_pointer()
        .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
        .on_click(() => run("terminal.show", { terminal: pane.terminal, pane: pane.pane }))
        .child(tid(pane.terminal))).child(sep("›"));
    }
    if (branch) {
      row = row.child(h_flex().flex_none().gap(S.xs + S.xxs).px(S.sm).h(Z.button - S.xs - S.xxs).rounded(R.sm).bg(t.hover).items_center()
        .child(icon("git-branch", 12, t.muted))
        .child(div().font_family(mono()).text_size(T.sm.size).text_color(t.muted).child(branch)))
        .child(sep("·"));
    }
    row = row.child(div().min_w(0).truncate().text_color(t.foreground).child(task));
    if (address) row = row.child(tidChip(t, address));
    return row;
  }
}
