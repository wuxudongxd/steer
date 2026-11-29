// Steer's right icon rail (DESIGN 4, 7.2): three panels in one 360px drawer,
// Changes, Files, Session info; the bottom button folds the drawer away.
// Clicking the open panel's button closes the drawer.

import { View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { layout, run } from "herdr";
import { S, iconButton, findNode, steerTheme } from "./kit.js";

const PANELS = [
  { id: "changes", icon: "git-compare-arrows" },
  { id: "files", icon: "folder-tree" },
  { id: "info", icon: "info" },
];

export function openPanel(id) {
  run("layout.select", { stack: "panel-body", child: id });
  run("layout.show", { id: "panel" });
}

export default class Rail extends View {
  render() {
    const t = steerTheme();
    const root = layout();
    const open = findNode(root, "panel")?.hidden === false;
    const shown = findNode(root, "panel-body")?.active;
    return v_flex().size_full().items_center().py(S.xs).gap(S.xs)
      .children(PANELS.map((p) => iconButton(t, `rail-${p.id}`, p.icon, {
        active: open && shown === p.id,
        onClick: () => (open && shown === p.id ? run("layout.hide", { id: "panel" }) : openPanel(p.id)),
      })))
      .child(v_flex().flex_1())
      .child(iconButton(t, "rail-fold", "panel-right", {
        active: false,
        onClick: () => run("layout.toggle", { id: "panel" }),
      }));
  }
}
