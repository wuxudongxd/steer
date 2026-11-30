// steer-kit/ui: pure design tokens, theme helpers and GPUI UI primitives.
// Zero subprocesses, zero filesystem reads, zero git calls.
// Copied into each defaults/mods/steer-*/ by scripts/steer-tokens.ts; edit here.

import { div, svg } from "gpui-kit";
import { h_flex, v_flex, Input, Scrollbar } from "gpui-base";
import { settings, home, theme } from "herdr";
import { tokens } from "./tokens.js";

export const S = tokens.spacing;
export const R = tokens.radius;
export const Z = tokens.size;
export const T = tokens.type;
/** A drawer footer's height: a button with 10 px above and below (artboard steer-workbench-ia .d-foot).
 *  DESIGN.md has no token for it, so it is made of the button and spacing tokens. */
export const FOOTER = Z.button + 2 * (S.sm + S.xxs);

/**
 * The theme's colors, with Steer's own (link, diff, search hit, badge) filled
 * in from the terminal palette when the chosen theme is not one of Steer's.
 */
export function steerTheme() {
  const t = theme();
  const tint = (c, a) => (typeof c === "string" && /^#[0-9a-f]{6}$/i.test(c) ? `${c}${a}` : c);
  return {
    ...t,
    link: t.link ?? t.accent ?? t.foreground,
    destructive: t.destructive ?? t.ansi1 ?? t.foreground,
    diff_add: t.diff_add ?? t.ansi2 ?? t.foreground,
    diff_del: t.diff_del ?? t.ansi1 ?? t.foreground,
    diff_add_bg: t.diff_add_bg ?? tint(t.ansi2, "1a") ?? t.hover,
    diff_del_bg: t.diff_del_bg ?? tint(t.ansi1, "1a") ?? t.hover,
    search_hit: t.search_hit ?? t.selected,
    badge_bg: t.badge_bg ?? t.accent,
    badge_fg: t.badge_fg ?? t.accent_foreground,
  };
}

/** The monospace face: the person's terminal font (font_family takes one name). */
export const mono = () => settings().font_family ?? "Menlo";

/** A Lucide icon shipped in icons/steer-<name>.svg, tinted. */
export function icon(name, size, color) {
  return svg(`icons/steer-${name}.svg`).size(size).flex_none().text_color(color);
}

/** The 18px one-letter agent mark (DESIGN 7.2), with a restrained per-CLI tone. */
export function letterTile(t, letter, tone = null) {
  const fg = (tone && t[tone]) || t.muted;
  return div().flex_none().w(18).h(18).rounded(R.sm).border_1().border_color(t.input)
    .bg(t.hover).flex().items_center().justify_center()
    .text_size(T.xs.size).font_semibold().text_color(fg).child(letter);
}

/** A selectable chip (Agent, project, folder pickers). */
export function chip(t, id, on, children, { disabled = false, onClick = null, tooltip = null } = {}) {
  let c = h_flex().id(id).flex_none().h(Z.button).px(S.sm + S.xxs).gap(S.xs + S.xxs).rounded(R.md).items_center().text_size(T.sm.size)
    .border_1().border_color(on ? t.foreground : t.input).when(on, (el) => el.bg(t.selected))
    .text_color(t.foreground)
    .when(disabled, (el) => el.opacity(0.45))
    .when(!disabled, (el) => el.cursor_pointer().hover((s) => s.bg(on ? t.selected : t.hover)))
    .on_click((e, cx) => { if (!disabled) onClick?.(e, cx); })
    .children(children);
  if (tooltip) c = c.tooltip(tooltip);
  return c;
}

/** An agent chip: its letter tile and name. */
export function agentChip(t, id, a, { on = false, disabled = false, onClick = null } = {}) {
  return chip(t, id, on, [letterTile(t, a.letter, a.tone), div().child(a.name)], { disabled, onClick, tooltip: disabled ? `没有找到 ${a.name}` : null });
}

/** The 14px check box mark. */
export function checkMark(t, on) {
  return div().flex_none().w(14).h(14).rounded(R.sm).border_1().border_color(on ? t.foreground : t.input)
    .when(on, (el) => el.bg(t.foreground)).flex().items_center().justify_center()
    .when(on, (el) => el.child(icon("check", 10, t.background)));
}

/** A check box with its label. */
export function checkbox(t, id, on, label, onClick) {
  return h_flex().id(id).gap(S.sm).items_center().cursor_pointer().text_size(T.sm.size).text_color(t.foreground)
    .on_click((e, cx) => onClick(e, cx))
    .child(checkMark(t, on))
    .child(label);
}

/** One line saying a settings file is broken and defaults are in use. */
export function brokenHint(t, path) {
  const short = path && home() && path.startsWith(home()) ? `~${path.slice(home().length)}` : path;
  return h_flex().gap(S.xs + S.xxs).items_center().text_size(T.sm.size).text_color(t.blocked)
    .child(icon("triangle-alert", 12, t.blocked))
    .child(div().min_w(0).child(`${short} 不是有效的 JSON，这里按默认设置`));
}

/** Status: color and shape both (DESIGN 2.2). */
export function statusMark(t, status) {
  const shape = { working: "●", blocked: "◆", done: "✓", idle: "○" }[status] ?? "○";
  const color = t[status] ?? t.idle;
  return div().flex_none().w(10).flex().justify_center().text_size(status === "done" ? T.xs.size : 9).text_color(color).child(shape);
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
  return div().flex_none().px(S.xs).h(18).rounded(R.sm).border_1().border_color(t.border)
    .flex().items_center().font_family(mono()).text_size(T.xs.size).text_color(t.dim).child(tid(address));
}

/** A horizontal row that keeps its children on one line. */
export function line() {
  return h_flex().items_center().min_w(0);
}

/** Primary (solid) and secondary buttons, DESIGN 7.1. A disabled button is dimmed and does nothing. */
export function button(t, id, label, { primary = false, iconName = null, disabled = false, onClick } = {}) {
  let b = h_flex().id(id).flex_none().h(Z.button).px(S.md).gap(S.xs + S.xxs).rounded(R.md).items_center()
    .text_size(T.sm.size)
    .on_mouse_down("left", (_e, cx) => cx.stop_propagation());
  b = primary
    ? b.bg(t.solid).text_color(t.solid_foreground)
    : b.border_1().border_color(t.input).text_color(t.foreground);
  b = disabled
    ? b.opacity(0.4)
    : b.cursor_pointer().hover((s) => (primary ? s.opacity(0.9) : s.bg(t.hover)));
  if (iconName) b = b.child(icon(iconName, 12, primary ? t.solid_foreground : t.foreground));
  b = b.child(label);
  return onClick && !disabled ? b.on_click((e, cx) => onClick(e, cx)) : b;
}

/** A square icon button (rail, headers). */
export function iconButton(t, id, name, { active = false, size = Z.rail_button, tooltip = null, onClick } = {}) {
  let b = div().id(id).flex_none().w(size).h(size).rounded(R.md).flex().items_center().justify_center()
    .cursor_pointer().when(active, (el) => el.bg(t.selected)).hover((s) => s.bg(active ? t.selected : t.hover))
    .on_mouse_down("left", (_e, cx) => cx.stop_propagation())
    .child(icon(name, Z.icon, active ? t.foreground : t.muted))
    .on_click((e, cx) => onClick?.(e, cx));
  if (tooltip) b = b.tooltip(tooltip);
  return b;
}

/** A search field: icon and input on the muted fill, with a focus ring while it has the keyboard. */
export function searchBox(t, id, state, focused, { height = Z.control } = {}) {
  return h_flex().id(id).h(height).px(S.sm + S.xxs).gap(S.sm).rounded(R.md).bg(t.raised).items_center()
    .border_1().border_color(focused ? t.ring : t.border)
    .cursor_text()
    .on_mouse_down("left", (_e, cx) => { state.focus(); cx.stop_propagation(); })
    .child(icon("search", 14, t.dim))
    .child(Input.new(state).flex_1().min_w(0).h_full().text_size(T.md.size).text_color(t.foreground));
}

/** A standard text field with a visible `t.ring` keyboard focus border (DESIGN 2.1, 7.1). */
export function inputBox(t, id, state, focused, { height = Z.control + S.xs + S.xxs, textSize = T.md.size } = {}) {
  return h_flex().id(id).h(height).px(S.sm + S.xxs).rounded(R.md).bg(t.hover).items_center()
    .border_1().border_color(focused ? t.ring : t.border)
    .cursor_text()
    .on_mouse_down("left", (_e, cx) => { state.focus(); cx.stop_propagation(); })
    .child(Input.new(state).flex_1().min_w(0).h_full().text_size(textSize).text_color(t.foreground));
}

/** Shared modal frame for Steer's dialogs (launch / handoff / delegate). */
export function dialogFrame(t, { title, sub = null, body = [], footer = [], onClose }) {
  return v_flex().w_full()
    .child(h_flex().px(S.lg).pt(S.lg).pb(S.sm).items_start().justify_between()
      .child(v_flex().gap(S.xxs)
        .child(div().text_size(T.lg.size).font_semibold().text_color(t.foreground).child(title))
        .when(Boolean(sub), (el) => el.child(sub)))
      .child(div().id("close").w(Z.button - S.xs).h(Z.button - S.xs).rounded(R.sm).flex().items_center().justify_center()
        .cursor_pointer().hover((s) => s.bg(t.hover)).on_click(onClose).child(icon("x", 14, t.muted))))
    .child(v_flex().px(S.lg).pb(S.md).gap(S.md).children(body.filter(Boolean)))
    .child(h_flex().px(S.lg).py(S.sm + S.xxs).gap(S.sm).justify_end().border_t_1().border_color(t.border).children(footer.filter(Boolean)));
}

/**
 * Text with the first match of `query` marked (DESIGN 7.2 会话搜索). A long
 * text is cut before the hit, so the hit stays visible in a narrow row.
 */
export function highlight(t, text, query, { lead = 10 } = {}) {
  const s = String(text ?? "");
  const at = query ? s.toLowerCase().indexOf(query.toLowerCase()) : -1;
  if (at < 0) return div().flex_1().min_w(0).truncate().child(s);
  const before = at > lead ? `…${s.slice(at - lead, at)}` : s.slice(0, at);
  return h_flex().flex_1().min_w(0).overflow_hidden()
    .when(Boolean(before), (el) => el.child(div().flex_none().child(before)))
    .child(div().flex_none().rounded(R.sm).bg(t.search_hit).child(s.slice(at, at + query.length)))
    .child(div().flex_1().min_w(0).truncate().child(s.slice(at + query.length)));
}

/**
 * A vertically scrolling area that fills the rest of a column, with its
 * scrollbar always visible while there is more to see. `content` is the
 * column inside it.
 */
export function scrollY(id, content) {
  return div().flex_1().min_h(0).relative()
    .child(v_flex().id(id).size_full().overflow_y_scroll().child(content.flex_none()))
    .child(Scrollbar.vertical(id).mode("always").absolute().inset_0());
}
