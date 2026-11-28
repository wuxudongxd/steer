// steer-kit: the pieces every Steer mod shares. Copied into each
// defaults/mods/steer-*/ by scripts/steer-tokens.ts (mods can't import
// each other); edit it here, never in a mod folder.
// Values come from DESIGN.md through tokens.js; colors from theme().

import { div, svg } from "gpui-kit";
import { h_flex } from "gpui-base";
import { settings } from "herdr";
import { tokens } from "./tokens.js";

export const S = tokens.spacing;
export const R = tokens.radius;
export const Z = tokens.size;
export const T = tokens.type;
/** The monospace face: the person's terminal font (font_family takes one name). */
export const mono = () => settings().font_family ?? "Menlo";

/** A Lucide icon shipped in icons/steer-<name>.svg, tinted. */
export function icon(name, size, color) {
  return svg(`icons/steer-${name}.svg`).size(size).flex_none().text_color(color);
}

// The five agents Steer knows, by program key or the app they report.
const AGENTS = [
  { keys: ["antigravity", "agy"], letter: "A", name: "Antigravity" },
  { keys: ["claude", "claude-code"], letter: "C", name: "Claude Code" },
  { keys: ["codex"], letter: "X", name: "Codex" },
  { keys: ["droid", "factory-droid"], letter: "D", name: "droid" },
  { keys: ["devin"], letter: "V", name: "Devin" },
];

/** Which of Steer's agents a terminal runs, from its program key or reported app. */
export function agentOf(program, app) {
  const k = [program?.key, app].filter(Boolean).map((s) => String(s).toLowerCase());
  return AGENTS.find((a) => a.keys.some((key) => k.includes(key))) ?? null;
}

/** The 18px one-letter agent mark (DESIGN 7.2). */
export function tag(t, program, app) {
  const a = agentOf(program, app);
  const letter = a?.letter ?? (program?.shell ? "$" : (program?.name ?? "?").charAt(0).toUpperCase());
  return div().flex_none().w(18).h(18).rounded(5).border_1().border_color(t.input)
    .flex().items_center().justify_center()
    .text_size(10).font_semibold().text_color(t.muted).child(letter);
}

/** Status: color and shape both (DESIGN 2.2). */
export function statusMark(t, status) {
  const shape = { working: "●", blocked: "◆", done: "✓", idle: "○" }[status] ?? "○";
  const color = t[status] ?? t.idle;
  return div().flex_none().w(10).flex().justify_center().text_size(status === "done" ? 11 : 9).text_color(color).child(shape);
}

/** The words Steer uses for states (DESIGN 8). */
export const WORD = { blocked: "待确认", done: "已完成", working: "运行中", idle: "空闲", reported: "已汇报" };

/** "3 分钟前", "昨天", ... for a timestamp in ms. */
export function ago(ms, now = Date.now()) {
  if (!ms) return "";
  const s = Math.max(0, Math.round((now - ms) / 1000));
  if (s < 60) return "刚刚";
  if (s < 3600) return `${Math.floor(s / 60)} 分钟前`;
  if (s < 86400) return `${Math.floor(s / 3600)} 小时前`;
  if (s < 172800) return "昨天";
  return `${Math.floor(s / 86400)} 天前`;
}

/** The terminal id people read ("t4"), without a machine prefix. */
export function tid(address) {
  return address ? String(address).split("/").pop() : "";
}

/** Small monospace terminal-id chip (breadcrumb, rows). */
export function tidChip(t, address) {
  return div().flex_none().px(5).h(18).rounded(R.sm).border_1().border_color(t.border)
    .flex().items_center().font_family(mono()).text_size(11).text_color(t.dim).child(tid(address));
}

/** A horizontal row that keeps its children on one line. */
export function line() {
  return h_flex().items_center().min_w(0);
}

/** Primary (solid) and secondary buttons, DESIGN 7.1. */
export function button(t, id, label, { primary = false, iconName = null, onClick } = {}) {
  let b = h_flex().id(id).flex_none().h(Z.button).px(S.md).gap(S.xs + 2).rounded(R.md).items_center()
    .text_size(T.sm.size).cursor_pointer()
    .on_mouse_down("left", (_e, cx) => cx.stop_propagation());
  b = primary
    ? b.bg(t.solid).text_color(t.solid_foreground).hover((s) => s.opacity(0.9))
    : b.border_1().border_color(t.input).text_color(t.foreground).hover((s) => s.bg(t.hover));
  if (iconName) b = b.child(icon(iconName, 12, primary ? t.solid_foreground : t.foreground));
  b = b.child(label);
  return onClick ? b.on_click((e, cx) => onClick(e, cx)) : b;
}

/** A square icon button (rail, headers). */
export function iconButton(t, id, name, { active = false, size = Z.rail_button, onClick } = {}) {
  return div().id(id).flex_none().w(size).h(size).rounded(R.md).flex().items_center().justify_center()
    .cursor_pointer().when(active, (el) => el.bg(t.selected)).hover((s) => s.bg(active ? t.selected : t.hover))
    .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
    .child(icon(name, Z.icon, active ? t.foreground : t.muted))
    .on_click((e, cx) => onClick?.(e, cx));
}

/** Finds a layout node by id. */
export function findNode(node, id) {
  if (node?.id === id) return node;
  for (const child of node?.children ?? []) {
    const found = findNode(child, id);
    if (found) return found;
  }
  return null;
}

/** Keeps `.worktrees/` out of the repo's changes, locally only (.git/info/exclude, not .gitignore). */
export async function excludeWorktrees(exec, repo) {
  const script = 'cd "$1" && f=$(git rev-parse --git-path info/exclude) && mkdir -p "$(dirname "$f")" && touch "$f" && (grep -qx "/.worktrees/" "$f" || echo "/.worktrees/" >> "$f")';
  await exec("sh", ["-c", script, "sh", repo]).catch(() => null);
}
