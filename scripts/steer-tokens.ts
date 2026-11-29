// Steer: turns the design tokens in DESIGN.md (YAML front matter) into the
// app's shipped themes, defaults/themes/steer-{light,dark}.json, and the
// non-color tokens for mods, defaults/steer-kit/tokens.js.
// DESIGN.md is the only source of values; never edit the generated files.
//
//   bun scripts/steer-tokens.ts           write the themes
//   bun scripts/steer-tokens.ts --check   fail if they are out of date

import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import { join } from "node:path";

type Mode = "light" | "dark";
const root = join(import.meta.dir, "..");
const design = readFileSync(join(root, "DESIGN.md"), "utf8");
const front = design.match(/^---\n([\s\S]*?)\n---\n/);
if (!front) throw new Error("DESIGN.md: no YAML front matter");
const tokens = Bun.YAML.parse(front[1]) as Record<string, any>;

function lookup(path: string): any {
  let node: any = tokens;
  for (const key of path.split(".")) {
    node = node?.[key];
    if (node === undefined) throw new Error(`DESIGN.md: no token {${path}}`);
  }
  return node;
}

/** A color token's value for one mode, aliases followed, as #rrggbb or #rrggbbaa. */
function color(path: string, mode: Mode): string {
  let v = lookup(path).$value;
  if (v && typeof v === "object") v = v[mode];
  if (typeof v !== "string") throw new Error(`DESIGN.md: {${path}} has no ${mode} value`);
  const alias = v.match(/^\{(.+)\}$/);
  return alias ? color(alias[1], mode) : hex(v, path);
}

function hex(v: string, path: string): string {
  const h = (n: number) => Math.round(n).toString(16).padStart(2, "0");
  if (/^#[0-9a-f]{6}([0-9a-f]{2})?$/i.test(v)) return v.toLowerCase();
  const m = v.match(/^rgba\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*,\s*([\d.]+)\s*\)$/);
  if (!m) throw new Error(`DESIGN.md: {${path}} = ${v} is not #rrggbb or rgba()`);
  return `#${h(+m[1])}${h(+m[2])}${h(+m[3])}${h(+m[4] * 255)}`;
}

// The terminal's 16 ANSI colors are not design tokens: they keep herdr's
// tuned presets (paper for light, graphite for dark), readable on our surfaces.
const ANSI: Record<Mode, string[]> = {
  light: ["#25272c", "#c62a2a", "#1a7f37", "#8f5d00", "#1f62d0", "#7a45c8", "#0f6f74", "#5f6068",
          "#7b7e87", "#d1242f", "#1f883d", "#9a6700", "#0969da", "#8250df", "#1b7c83", "#111214"],
  dark: ["#45484f", "#dc8c95", "#a6bd91", "#d8be87", "#96b2d7", "#b5a2ce", "#8cbdc3", "#d2d4d9",
         "#818793", "#f0a5ad", "#bad5a2", "#ead2a1", "#b0cbef", "#cbb7e6", "#a4d5db", "#f0f0f2"],
};

// herdr theme color → Steer token. herdr's `background` is the terminal's,
// which in Steer sits on a floating card (`surface`); `canvas` and `chrome`
// are the window behind the cards and the sidebars, both `background`.
const MAP: [string, string][] = [
  ["foreground", "color.foreground"],
  ["surface", "color.surface"],
  ["canvas", "color.background"],
  ["chrome", "color.background"],
  // Floating cards sit one level up (DESIGN 2.1: background → surface → secondary),
  // so a dialog or window reads apart from the terminal card under it.
  ["popover", "color.secondary"],
  ["raised", "color.raised"],
  ["hover", "color.hover"],
  ["selected", "color.active"],
  ["border", "color.border"],
  ["input", "color.input"],
  ["muted", "color.secondary_text"],
  ["dim", "color.muted_foreground"],
  ["accent", "color.accent"],
  ["accent_foreground", "color.accent_foreground"],
  ["solid", "color.primary"],
  ["solid_foreground", "color.primary_foreground"],
  ["ring", "color.ring"],
  ["working", "color.status.working"],
  ["blocked", "color.status.blocked"],
  ["done", "color.status.done"],
  ["idle", "color.status.idle"],
  ["unknown", "color.status.idle"],
  // Steer extensions, read by name through theme() / settings::color().
  ["link", "color.link"],
  ["destructive", "color.destructive"],
  ["diff_add", "color.diff.add"],
  ["diff_add_bg", "color.diff.add_bg"],
  ["diff_del", "color.diff.del"],
  ["diff_del_bg", "color.diff.del_bg"],
  ["search_hit", "color.search_hit"],
  ["badge_bg", "color.badge.bg"],
  ["badge_fg", "color.badge.fg"],
];

function theme(mode: Mode): string {
  const opaque = (c: string) => c.slice(0, 7);
  const bg = opaque(color("color.surface", mode));
  const fg = opaque(color("color.foreground", mode));
  const colors = Object.fromEntries(MAP.map(([name, path]) => [name, color(path, mode)]));
  const file = {
    background: bg,
    foreground: fg,
    // herdr's palette selection must be opaque: blend the token over the surface.
    selection: blend(color("color.selection", mode), bg),
    cursor: fg,
    ansi: ANSI[mode],
    colors,
  };
  return JSON.stringify(file, null, 2) + "\n";
}

function blend(top: string, under: string): string {
  const ch = (c: string, i: number) => parseInt(c.slice(1 + i * 2, 3 + i * 2), 16);
  const a = top.length === 9 ? ch(top, 3) / 255 : 1;
  const out = [0, 1, 2].map(i => Math.round(ch(top, i) * a + ch(under, i) * (1 - a)).toString(16).padStart(2, "0"));
  return `#${out.join("")}`;
}

// Everything but color, for mods: colors come from theme() by the names in MAP.
function kit(): string {
  const px = (v: string) => (typeof v === "string" && v.endsWith("px") ? parseFloat(v) : v);
  const ms = (v: string) => (typeof v === "string" && v.endsWith("ms") ? parseFloat(v) : v);
  const flat = (group: Record<string, any>, f: (v: any) => any) =>
    Object.fromEntries(Object.entries(group).map(([k, t]) => [k, f(t.$value)]));
  const type = Object.fromEntries(Object.entries(tokens.typography).map(([k, t]: [string, any]) => {
    const v = t.$value;
    if (Array.isArray(v)) return [k, v.join(", ")];
    return [k, { size: px(v.fontSize), line_height: px(v.lineHeight), weight: v.fontWeight }];
  }));
  const out = {
    version: tokens.meta.version,
    spacing: flat(tokens.spacing, px),
    radius: flat(tokens.radius, px),
    size: flat(tokens.size, px),
    type,
    motion: flat(tokens.motion, ms),
  };
  return "// Generated from DESIGN.md by scripts/steer-tokens.ts. Do not edit.\n"
    + "// Colors are not here: read them with theme() (foreground, surface, link, diff_add, ...).\n"
    + `export const tokens = ${JSON.stringify(out, null, 2)};\n`;
}

const outputs: [string, string][] = [
  ...(["light", "dark"] as Mode[]).map(m => [join(root, "defaults/themes", `steer-${m}.json`), theme(m)] as [string, string]),
  [join(root, "defaults/steer-kit/tokens.js"), kit()],
];
// Mods can't import each other: every steer-* mod carries its own copy of the kit layers.
const kitFiles = ["ui.js", "host.js", "kit.js"].map(
  (file) => [file, readFileSync(join(root, "defaults/steer-kit", file), "utf8")] as const,
);
for (const name of readdirSync(join(root, "defaults/mods")).filter((n) => n.startsWith("steer-")).sort()) {
  outputs.push([join(root, "defaults/mods", name, "tokens.js"), kit()]);
  for (const [file, source] of kitFiles) {
    outputs.push([join(root, "defaults/mods", name, file), source]);
  }
}
const check = process.argv.includes("--check");
let stale = false;
for (const [path, text] of outputs) {
  let have = "";
  try { have = readFileSync(path, "utf8"); } catch {}
  if (have === text) continue;
  if (check) { console.error(`${path} is out of date: run bun scripts/steer-tokens.ts`); stale = true; }
  else { mkdirSync(dirname(path), { recursive: true }); writeFileSync(path, text); console.log(`wrote ${path}`); }
}
if (stale) process.exit(1);
