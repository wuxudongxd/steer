// Steer's session info panel (DESIGN 7.2, 7.5). Filled in M2/M5; for now the
// basics of the shown session.

import { View, div } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { focused, panes, agents, theme } from "herdr";
import { S, R, T, mono, tid, agentOf } from "./kit.js";

export default class Info extends View {
  render() {
    const t = theme();
    const f = focused();
    const pane = panes().find((p) => p.pane === f?.pane);
    const agent = agents().find((a) => a.address === (f?.shown ?? pane?.terminal));
    const kv = (k, v) => h_flex().h(32).items_center().justify_between().text_size(T.md.size)
      .child(div().text_color(t.muted).child(k)).child(div().text_color(t.foreground).truncate().child(v ?? "—"));
    return v_flex().size_full()
      .child(h_flex().h(44).px(S.lg).items_center().text_size(T.lg.size).font_semibold().text_color(t.foreground).child("会话信息"))
      .child(v_flex().m(S.md).p(S.md).rounded(R.lg).border_1().border_color(t.input)
        .child(kv("Agent", agentOf(agent?.program, agent?.app)?.name ?? agent?.program?.name))
        .child(kv("状态", agent?.status))
        .child(kv("分支", pane?.branch))
        .child(kv("目录", pane?.cwd))
        .child(kv("终端", tid(f?.shown ?? pane?.terminal))));
  }
}
