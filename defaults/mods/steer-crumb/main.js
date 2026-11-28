// Steer's top bar (DESIGN 4): only the breadcrumb. branch · task · t4; in a
// child agent's view the parent's id comes first and goes back to it:
// t4 › branch · task · t8. No project name (the sidebar group says it), no buttons.

import { View, div } from "gpui-kit";
import { h_flex } from "gpui-base";
import { focused, panes, terminals, spaces, agents, exec, run, theme } from "herdr";
import { S, R, T, icon, mono, tid, tidChip, agentOf } from "./kit.js";

export default class Crumb extends View {
  init(_props, cx) {
    this.branches = {};
    cx.timer.every(5000, (cx) => this.refreshChild(cx));
  }

  // A child agent has no pane, so nothing reports its branch: ask git where it is.
  refreshChild(cx) {
    const child = this.child();
    if (!child?.cwd) return;
    cx.spawn(async (cx) => {
      const r = await exec("git", ["branch", "--show-current"], { cwd: child.cwd }).catch(() => null);
      const b = r?.stdout?.trim() || null;
      if (this.branches[child.address] !== b) { this.branches[child.address] = b; cx.notify(); }
    });
  }

  child() {
    const f = focused();
    const pane = panes().find((p) => p.pane === f?.pane);
    if (!f?.shown || !pane || f.shown === pane.terminal) return null;
    return terminals().find((t) => t.address === f.shown) ?? null;
  }

  render(cx) {
    const t = theme();
    const f = focused();
    const pane = panes().find((p) => p.pane === f?.pane);
    const tab = spaces().flatMap((s) => s.tabs).find((c) => c.id === f?.tab);
    const child = this.child();
    if (child && !(child.address in this.branches)) { this.branches[child.address] = null; this.refreshChild(cx); }

    const branch = child ? this.branches[child.address] : pane?.branch;
    const task = child ? (child.name || child.template || child.program?.name || "") : (tab?.named && tab.name !== "steer" ? tab.name : (agentOf(pane?.program, agents().find((a) => a.address === pane?.terminal)?.app ?? pane?.app)?.name || pane?.name || tab?.name || ""));
    const address = child ? child.address : pane?.terminal;
    const sep = (s) => div().flex_none().text_color(t.dim).child(s);

    let row = h_flex().size_full().px(S.lg).gap(S.sm).items_center().text_size(T.md.size).min_w(0);
    if (child && pane?.terminal) {
      row = row.child(div().id("crumb-parent").flex_none().font_family(mono()).text_size(T.sm.size).text_color(t.link).cursor_pointer()
        .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
        .on_click(() => run("terminal.show", { terminal: pane.terminal, pane: pane.pane }))
        .child(tid(pane.terminal))).child(sep("›"));
    }
    if (branch) {
      row = row.child(h_flex().flex_none().gap(S.xs + 2).px(S.sm).h(22).rounded(R.sm + 2).bg(t.hover).items_center()
        .child(icon("git-branch", 12, t.muted))
        .child(div().font_family(mono()).text_size(T.sm.size).text_color(t.muted).child(branch)))
        .child(sep("·"));
    }
    row = row.child(div().min_w(0).truncate().text_color(t.foreground).child(task));
    if (address) row = row.child(tidChip(t, address));
    return row;
  }
}
