// Steer settings (DESIGN 7.7): 通用 · Agent · 协作规则 · 交接 · 项目与 worktree ·
// 终端 · 会话存档. Only what takes effect: herdr's own preferences go to
// settings.json (the app reloads it), Steer's to steer.json (read by
// `steer run`, `steer rules`, `steer handoff` and the panels). Unknown keys in
// either file are kept. No shortcut page: keys stay at their defaults.
// Props: { page }.

import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { props, closeOverlay, appHome, home, readTextFile, writeTextFile, exec, knownAgents, spaces, panes, settings, checking, nextCommand, setShared } from "herdr";
import { S, R, Z, T, AGENTS as KNOWN, icon, button, mono, letterTile, agentChip, agentByKey, searchBox, tilde, CONFIG_REV, watchLoop, steerTheme } from "./kit.js";

const PAGES = [
  { id: "general", name: "通用", icon: "settings", sub: "外观与提示音" },
  { id: "agent", name: "Agent", icon: "bot", sub: "已发现的 CLI 与各自的默认值" },
  { id: "collab", name: "协作规则", icon: "users", sub: "主 Agent 调用子 Agent 时遵守的规则，按会话注入" },
  { id: "handoff", name: "交接", icon: "arrow-right-left", sub: "同一会话换一个 Agent 接着做" },
  { id: "projects", name: "项目与 worktree", icon: "folder-git-2", sub: "项目、worktree 与外部编辑器" },
  { id: "terminal", name: "终端", icon: "square-terminal", sub: "字体与终端行为" },
  { id: "archive", name: "会话存档", icon: "archive", sub: "Steer 自己保存的会话副本" },
];

// How each agent's status line is wired in (DESIGN 7.7).
const LINE = { claude: "状态栏：命令", codex: "状态栏：内置条目", agy: "经 PinGate 代理 · 状态栏：命令", droid: "状态栏：命令", devin: "状态栏：原生" };
const AGENTS = KNOWN.map((a) => ({ ...a, line: LINE[a.key] }));
// Where each CLI is and its version, found once per app session (module state
// outlives the window): `--version` may do more than print, so it isn't asked
// again each time settings opens, and only for the Agent page.
const FOUND = new Map(); // agent key -> { path, version }

const EDITORS = ["Visual Studio Code", "Cursor", "Zed", "Xcode", "Sublime Text"];

const SOURCES = [
  { key: "claude", path: ".claude/projects", shown: "~/.claude/projects/*.jsonl" },
  { key: "codex", path: ".codex/sessions", shown: "~/.codex/sessions/**/rollout-*.jsonl" },
  { key: "droid", path: ".factory/sessions", shown: "~/.factory/sessions/**/*.jsonl" },
  { key: "devin", path: ".local/share/devin/cli/sessions.db", shown: "~/.local/share/devin/cli/sessions.db" },
  { key: "agy", path: ".gemini/antigravity-cli/conversations", shown: "~/.gemini/antigravity-cli/conversations/*.db", note: "格式未公开，读不了时改用终端输出" },
].map((s) => ({ ...s, name: agentByKey(s.key).name, letter: agentByKey(s.key).letter }));
const get = (o, path) => path.split(".").reduce((v, k) => (v == null ? v : v[k]), o);
function set(o, path, value) {
  const keys = path.split(".");
  const chain = [o];
  for (const k of keys.slice(0, -1)) { const v = chain[chain.length - 1]; chain.push(v[k] && typeof v[k] === "object" ? v[k] : (v[k] = {})); }
  const last = chain[chain.length - 1];
  if (value === undefined || value === null || value === "") delete last[keys[keys.length - 1]];
  else last[keys[keys.length - 1]] = value;
  // An object left empty goes too, so the file keeps only what was chosen.
  for (let i = chain.length - 1; i > 0; i--) if (!Object.keys(chain[i]).length) delete chain[i - 1][keys[i - 1]];
}

export default class Settings extends View {
  init(_props, cx) {
    this.page = PAGES.some((p) => p.id === props()?.page) ? props().page : "general";
    this.files = { steer: { path: `${appHome()}/steer.json`, obj: {}, text: null }, prefs: { path: `${appHome()}/settings.json`, obj: {}, text: null } };
    this.loaded = false;
    this.error = null;
    this.saving = Promise.resolve();
    this.agentKey = "claude";
    this.found = {};    // agent key -> { installed, path, version }
    this.editors = [];
    this.sources = {};  // source key -> exists
    this.rules = "";
    this.version = "";
    this.query = "";
    this.search = InputState.new({ placeholder: "搜索设置" });
    this.search.on("change", (_e, cx) => { this.query = this.search.value().trim(); cx.notify(); });
    this.search.on("focus", (_e, cx) => { this.searchFocused = true; cx.notify(); });
    this.search.on("blur", (_e, cx) => { this.searchFocused = false; cx.notify(); });
    this.known = null; this.probing = false;
    this.inputs = {};
    // A window overlay doesn't take the keyboard by itself: take it, so Esc
    // closes settings instead of reaching the terminal behind (an agent's rewind).
    this.handle = cx.focus_handle();
    if (checking()) return;
    this.handle.focus();
    let loaded;
    this.ready = new Promise((r) => { loaded = r; });
    this.fileWatch = null;
    cx.spawn(async (cx) => {
      try {
        await this.load();
        this.loaded = true;
        this.makeInputs(cx);
      } finally { loaded(); }
      cx.notify();
      // Watch appHome() for external edits to steer.json / settings.json (e.g.
      // fixing broken JSON while settings is open): zero polling, event-driven.
      const homeDir = appHome();
      this.fileWatch = watchLoop(cx, homeDir, (paths, cx) => {
        if (!paths.some((p) => p === homeDir || p.endsWith("/steer.json") || p.endsWith("/settings.json"))) return;
        cx.spawn(async (cx) => {
          await this.saving;
          if (await this.reloadExternal()) cx.notify();
        });
      });
      await this.scan(cx);
    });
    // steer-settings.page:<id>: open a page (the "…" menu's 协作规则…, keys, `steer do`).
    cx.spawn(async (cx) => {
      for (;;) {
        const c = await nextCommand();
        if (c.startsWith("page:") && PAGES.some((p) => p.id === c.slice(5))) { this.page = c.slice(5); cx.notify(); }
        // set:<steer|prefs>:<key.path>=<json>: what the controls do, for keys and `steer do`.
        const m = c.match(/^set:(steer|prefs):([\w.]+)=(.*)$/s);
        if (m) {
          await this.ready; // a set sent as settings opens waits for the files, not dropped
          let value;
          try { value = JSON.parse(m[3]); } catch { this.error = `不是 JSON：${m[3]}`; cx.notify(); continue; }
          if (this.loaded) this.change(m[1], m[2], value, cx);
        }
      }
    });
  }

  async load() {
    this.error = null;
    for (const f of Object.values(this.files)) {
      f.broken = false;
      f.text = await readTextFile(f.path).catch(() => null);
      try { f.obj = f.text ? JSON.parse(f.text) : {}; } catch { f.obj = {}; this.error = `${tilde(f.path)} 不是有效的 JSON，改动不会保存`; f.broken = true; }
    }
  }

  async reloadExternal() {
    let changed = false;
    let steerChanged = false;
    let brokenMsg = null;
    for (const [kind, f] of Object.entries(this.files)) {
      const next = await readTextFile(f.path).catch(() => null);
      if (next !== f.text) {
        changed = true;
        f.text = next;
        f.broken = false;
        try { f.obj = next ? JSON.parse(next) : {}; } catch { f.obj = {}; f.broken = true; }
        if (kind === "steer") steerChanged = true;
      }
      if (f.broken && !brokenMsg) brokenMsg = `${tilde(f.path)} 不是有效的 JSON，改动不会保存`;
    }
    if (!changed) return false;
    this.error = brokenMsg;
    for (const a of AGENTS) {
      const m = this.inputs[`model.${a.key}`];
      if (m) m.set_value(String(get(this.files.steer.obj, `agents.${a.key}.model`) ?? ""));
      const ar = this.inputs[`args.${a.key}`];
      if (ar) ar.set_value(String(get(this.files.steer.obj, `agents.${a.key}.args`) ?? ""));
    }
    if (this.inputs.font) this.inputs.font.set_value(String(get(this.files.prefs.obj, "font") ?? ""));
    if (steerChanged) {
      setShared(CONFIG_REV, Date.now());
      await this.refreshRules();
    }
    return true;
  }

  close() {
    this.fileWatch?.stop();
    this.fileWatch = null;
    closeOverlay(props().overlay);
  }

  // A text field bound to a key: saved on Enter or when it loses focus.
  field(file, path, placeholder) {
    const s = InputState.new({ placeholder, value: String(get(this.files[file].obj, path) ?? "") });
    const commit = (_e, cx) => {
      const v = s.value().trim();
      if (v !== String(get(this.files[file].obj, path) ?? "")) this.change(file, path, v, cx);
    };
    s.on("submit", commit);
    s.on("blur", commit);
    return s;
  }

  makeInputs() {
    for (const a of AGENTS) {
      this.inputs[`model.${a.key}`] = this.field("steer", `agents.${a.key}.model`, "CLI 自己的默认");
      this.inputs[`args.${a.key}`] = this.field("steer", `agents.${a.key}.args`, "例如 --yolo");
    }
    this.inputs.font = this.field("prefs", "font", settings().font_family ?? "SF Mono");
  }

  // What is installed comes from knownAgents() (herdr caches it); paths and
  // versions only for the Agent page, once per app session (probe()).
  async scan(cx) {
    this.known = await knownAgents().catch(() => []);
    for (const a of AGENTS) {
      const k = this.known.find((x) => x.key === a.program);
      const run0 = k?.run?.[0];
      const path = a.key === "agy" ? `${home()}/.local/bin/agy` : FOUND.get(a.key)?.path ?? (run0?.startsWith("/") ? run0 : null);
      this.found[a.key] = { installed: Boolean(k?.installed), path, version: FOUND.get(a.key)?.version ?? null };
    }
    cx.notify();
    // Which editors and session sources exist: one process for all of them.
    const paths = [...EDITORS.map((e) => `/Applications/${e}.app`), ...SOURCES.map((s) => `${home()}/${s.path}`)];
    const r = await exec("sh", ["-c", 'for p; do [ -e "$p" ] && printf "%s\\n" "$p"; done; exit 0', "exists", ...paths]).catch(() => null);
    const have = new Set((r?.stdout ?? "").split("\n").filter(Boolean));
    for (const e of EDITORS) if (have.has(`/Applications/${e}.app`)) this.editors.push(e);
    for (const s of SOURCES) this.sources[s.key] = have.has(`${home()}/${s.path}`);
    this.version = (await exec(`${appHome()}/bin/steer`, ["--version"]).catch(() => null))?.stdout?.trim() ?? "";
    await this.refreshRules();
    cx.notify();
  }

  probe(cx) {
    if (this.probing || !this.known) return;
    this.probing = true;
    cx.spawn(async (cx) => {
      for (const a of AGENTS) {
        const f = this.found[a.key];
        if (!f?.installed || FOUND.has(a.key)) continue;
        // agy only ever through PinGate's launcher, never a bare agy on PATH.
        const path = f.path ?? (await exec("sh", ["-lc", 'command -v "$1"', "sh", a.key]).catch(() => null))?.stdout?.trim() ?? null;
        const v = path ? await exec(path, ["--version"], { timeout: 8000 }).catch(() => null) : null;
        const found = { path: path || null, version: v?.stdout?.match(/\d+\.\d+[\w.\-]*/)?.[0] ?? null };
        FOUND.set(a.key, found);
        this.found[a.key] = { ...f, ...found };
        cx.notify();
      }
    });
  }

  async refreshRules() {
    this.rules = (await exec(`${appHome()}/bin/steer`, ["rules"]).catch(() => null))?.stdout?.trim() ?? "";
  }

  // Changes one key and writes the file (in order; a file changed elsewhere is re-read first).
  change(file, path, value, cx) {
    const f = this.files[file];
    if (f.broken) return;
    set(f.obj, path, value);
    cx.notify();
    // A click's cx is gone once the handler returns: notify through a spawned one,
    // or the next write never runs. The chain survives a failed save too.
    const prev = this.saving;
    let done;
    this.saving = new Promise((r) => { done = r; });
    cx.spawn(async (cx) => { try { await prev; await this.save(f, file, path, value, cx); } finally { done(); } });
  }

  async save(f, file, path, value, cx) {
    const text = JSON.stringify(f.obj, null, 2) + "\n";
    try {
      await writeTextFile(f.path, text, f.text);
      f.text = text;
      this.error = null;
      if (file === "steer") setShared(CONFIG_REV, Date.now()); // open panels re-read steer.json
    } catch {
      const now = await readTextFile(f.path).catch(() => null);
      try {
        const obj = now ? JSON.parse(now) : {};
        set(obj, path, value);
        const again = JSON.stringify(obj, null, 2) + "\n";
        await writeTextFile(f.path, again, now);
        f.obj = obj; f.text = again; this.error = null;
        if (file === "steer") setShared(CONFIG_REV, Date.now());
      } catch (e) { this.error = `没有保存：${String(e?.message ?? e)}`; }
    }
    if (file === "steer") await this.refreshRules();
    cx.notify();
  }

  // —— controls ——
  seg(t, id, options, value, onPick) {
    return h_flex().flex_none().p(S.xxs).gap(S.xxs).rounded(R.md).bg(t.hover).children(options.map(([v, label]) =>
      div().id(`${id}-${v}`).h(Z.button - S.xs).px(S.sm + S.xxs).rounded(R.md - S.xxs).flex().items_center().text_size(T.sm.size).cursor_pointer()
        .when(v === value, (el) => el.bg(t.popover).text_color(t.foreground).shadow_sm())
        .when(v !== value, (el) => el.text_color(t.muted).hover((s) => s.text_color(t.foreground)))
        .on_click((_e, cx) => onPick(v, cx)).child(label)));
  }

  toggle(t, id, on, onFlip, disabled = false) {
    return div().id(id).flex_none().w(S.xxl).h(18).rounded(R.full).p(S.xxs).flex().items_center()
      .bg(on ? t.foreground : t.input).when(on, (el) => el.justify_end()).when(disabled, (el) => el.opacity(0.5))
      .when(!disabled, (el) => el.cursor_pointer().on_click((_e, cx) => onFlip(!on, cx)))
      .child(div().w(14).h(14).rounded(R.full).bg(on ? t.background : t.popover));
  }

  stepper(t, id, value, { min, max, step = 1, digits = 0 }, onChange) {
    const b = (sym, d) => div().id(`${id}-${sym}`).w(S.xl).h(S.xl).rounded(R.md - S.xxs).flex().items_center().justify_center()
      .text_color(t.muted).cursor_pointer().hover((s) => s.bg(t.hover).text_color(t.foreground))
      .on_click((_e, cx) => { const v = Math.round((value + d) * 100) / 100; if (v >= min && v <= max) onChange(v, cx); })
      .child(icon(sym, 12, t.muted));
    return h_flex().flex_none().gap(S.xs).items_center().p(S.xxs).rounded(R.md).border_1().border_color(t.input)
      .child(b("minus", -step))
      .child(div().w(S.xxl + S.sm).text_center().font_family(mono()).text_size(T.sm.size).text_color(t.foreground).child(value.toFixed(digits)))
      .child(b("plus", step));
  }

  input(t, key, width = 220) {
    return h_flex().flex_none().w(width).h(Z.control).px(S.sm + S.xxs).rounded(R.md).bg(t.hover).items_center()
      .child(Input.new(this.inputs[key]).flex_1().h_full().text_size(T.sm.size).text_color(t.foreground));
  }

  letter(t, l) { return letterTile(t, l); }

  value(t, text) {
    return div().flex_none().font_family(mono()).text_size(T.sm.size).text_color(t.muted).child(text);
  }

  // —— pages: groups of rows { title, desc, control, full } ——
  groups(t, page) {
    const st = this.files.steer.obj, pr = this.files.prefs.obj;
    const ch = (file, path) => (v, cx) => this.change(file, path, v, cx);
    if (page === "general") return [
      { title: "外观", rows: [
        { title: "主题", desc: "跟随系统时随 macOS 的浅色 / 深色自动切换", control: this.seg(t, "appearance", [["system", "跟随系统"], ["light", "浅色"], ["dark", "深色"]], pr.appearance ?? "system", (v, cx) => this.change("prefs", "appearance", v === "system" ? null : v, cx)) },
      ] },
      { title: "提示", rows: [
        { title: "提示音", desc: "Agent 待确认、或在你没看着时完成，播放提示音；侧栏和收件箱的角标始终显示", control: this.toggle(t, "sounds", pr.sounds?.enabled !== false, (v, cx) => this.change("prefs", "sounds.enabled", v, cx)) },
      ] },
    ];
    if (page === "agent") {
      const a = AGENTS.find((x) => x.key === this.agentKey);
      const cfg = st.agents?.[a.key] ?? {};
      const count = AGENTS.filter((x) => this.found[x.key]?.installed).length;
      return [
        { title: "默认", rows: [
          { title: "新建会话的默认 Agent", control: this.seg(t, "default", AGENTS.filter((x) => this.found[x.key]?.installed !== false).map((x) => [x.key, x.name]), st.agents?.default ?? "claude", ch("steer", "agents.default")) },
        ] },
        { title: `已发现 ${count} 个`, rows: AGENTS.map((x) => {
          const f = this.found[x.key];
          return { title: x.name, lead: this.letter(t, x.letter), desc: f ? (f.installed ? `${tilde(f.path) ?? ""}${f.version ? ` · ${f.version}` : ""}` : "未安装") : "正在查找…", monoDesc: Boolean(f?.installed),
            control: f?.installed ? div().flex_none().text_size(T.sm.size).text_color(t.muted).child(x.line) : div() };
        }) },
        { title: a.name, head: this.seg(t, "which", AGENTS.map((x) => [x.key, x.name]), a.key, (v, cx) => { this.agentKey = v; cx.notify(); }), rows: [
          ...(a.key === "agy" ? [{ title: "启动路径", desc: "固定使用 PinGate 的启动脚本，代理 127.0.0.1:17899；系统里的 agy 会直连，不可选", control: this.value(t, "~/.local/bin/agy") }] : []),
          { title: "默认模型", desc: "留空用 CLI 自己的默认", control: this.input(t, `model.${a.key}`) },
          ...(a.key === "devin" ? [] : [{ title: "默认努力程度", control: this.seg(t, `effort-${a.key}`, [["", "默认"], ["low", "low"], ["medium", "medium"], ["high", "high"]], cfg.effort ?? "", (v, cx) => this.change("steer", `agents.${a.key}.effort`, v, cx)) }]),
          { title: "额外启动参数", desc: "每次启动都附加", control: this.input(t, `args.${a.key}`) },
          { title: "状态栏", desc: "每个会话单独注入，只用 CLI 自带的数据；不改 CLI 的全局配置", control: this.value(t, a.line.replace("经 PinGate 代理 · ", "")) },
        ] },
      ];
    }
    if (page === "collab") {
      const c = st.collab ?? {};
      const allowed = c.allowed?.length ? c.allowed : ["claude", "codex"];
      return [
        { title: "子 Agent", rows: [
          { title: "允许调用的子 Agent", control: h_flex().flex_none().flex_wrap().justify_end().gap(S.xs + S.xxs).children(AGENTS.map((x) => {
            const on = allowed.includes(x.key);
            return agentChip(t, `allow-${x.key}`, x, { on, onClick: (_e, cx) => { const next = on ? allowed.filter((k) => k !== x.key) : [...allowed, x.key]; if (next.length) this.change("steer", "collab.allowed", next, cx); } });
          })) },
          { title: "同时运行上限", desc: "每个主会话最多同时运行的子 Agent 数", control: this.stepper(t, "max", c.max ?? 3, { min: 1, max: 8 }, ch("steer", "collab.max")) },
          { title: "子 Agent 默认权限", control: this.seg(t, "perm", [["read", "只读"], ["write", "可写"]], c.default_permission ?? "read", ch("steer", "collab.default_permission")) },
          { title: "可写的子 Agent 须新建 worktree", desc: "避免多个 Agent 同时改同一个目录", control: this.toggle(t, "worktree", c.new_worktree !== false, ch("steer", "collab.new_worktree")) },
          { title: "完成或受阻时向父会话汇报", desc: "用 hc send 把结果发回主 Agent", control: this.toggle(t, "report", c.report !== false, ch("steer", "collab.report")) },
        ] },
        { title: "注入内容预览", rows: [
          { full: true, control: div().w_full().p(S.md).rounded(R.md).bg(t.hover).font_family(mono()).text_size(T.sm.size).text_color(t.muted)
            .children((this.rules || "…").split("\n").map((l) => div().child(l))) },
        ] },
      ];
    }
    if (page === "handoff") {
      const h = st.handoff ?? {};
      return [
        { title: "接手前", rows: [
          { title: "先读完整历史", desc: "从会话存档导出全部对话、当前改动和子 Agent，不只给摘要", control: this.value(t, "始终") },
          { title: "历史超出接手方的上下文窗口时", control: this.seg(t, "overflow", [["chunks", "分段读完并记笔记"], ["recent", "只读最近的部分"]], h.overflow ?? "chunks", ch("steer", "handoff.overflow")) },
        ] },
        { title: "读完之后", rows: [
          { title: "先复述，等你确认再继续", desc: "复述目标、已定决定、你的纠正和未完成事项", control: this.toggle(t, "restate", h.restate !== false, ch("steer", "handoff.restate")) },
        ] },
        { title: "默认", rows: [
          { title: "默认接手 Agent", desc: "交接卡片打开时预先选中", control: this.seg(t, "to", [["", "每次选择"], ...AGENTS.map((x) => [x.key, x.name])], h.default_to ?? "", ch("steer", "handoff.default_to")) },
        ], foot: "原 Agent 的会话总是保留，额度恢复后可以交回" },
      ];
    }
    if (page === "projects") {
      const ps = panes();
      const place = (s) => ps.find((p) => s.tabs.some((c) => c.id === p.tab) && p.cwd)?.cwd || s.folder;
      const projects = [...new Map(spaces().map((s) => [place(s), s.machine]).filter(([f]) => f)).entries()];
      return [
        { title: "项目", rows: projects.length ? projects.map(([f, m]) => ({ title: f.split("/").pop(), lead: icon("folder", 14, t.muted), desc: tilde(f), monoDesc: true, control: this.value(t, m ?? "本机") }))
          : [{ title: "还没有项目", desc: "用侧栏的 + 新建会话时选择文件夹", control: div() }] },
        { title: "worktree", rows: [
          { title: "存放位置", desc: "相对于项目根目录；新建会话和委派可写子 Agent 时使用", control: this.value(t, ".worktrees/") },
          { title: "新建 worktree 基于", control: this.value(t, "当前分支") },
        ] },
        { title: "外部工具", rows: [
          { title: "编辑器", desc: "文件面板的「在编辑器中打开」", control: this.editors.length
            ? this.seg(t, "editor", this.editors.map((e) => [e, e.replace("Visual Studio Code", "VS Code")]), st.projects?.editor ?? (this.editors.includes("Visual Studio Code") ? "Visual Studio Code" : this.editors[0]), ch("steer", "projects.editor"))
            : this.value(t, "没有找到编辑器") },
        ] },
      ];
    }
    if (page === "terminal") {
      const s = settings();
      const oa = pr.option_as_alt ?? "auto";
      return [
        { title: "文字", rows: [
          { title: "字体", desc: "终端和面板里的等宽字", control: this.input(t, "font") },
          { title: "字号", control: this.stepper(t, "size", pr.font_size ?? s.font_size ?? 13, { min: 9, max: 24 }, ch("prefs", "font_size")) },
          { title: "行高", control: this.stepper(t, "lh", pr.terminal_line_height ?? 1, { min: 0.8, max: 2, step: 0.1, digits: 1 }, ch("prefs", "terminal_line_height")) },
          { title: "连字", desc: "编程字体的合字", control: this.toggle(t, "lig", pr.font_ligatures === true, ch("prefs", "font_ligatures")) },
        ] },
        { title: "行为", rows: [
          { title: "选中文字即复制", control: this.toggle(t, "copy", pr.copy_on_select !== false, (v, cx) => this.change("prefs", "copy_on_select", v ? null : false, cx)) },
          { title: "Option 键作为 Meta 键", desc: "部分 CLI 的快捷键需要", control: this.seg(t, "alt", [["auto", "自动"], ["on", "开"], ["left", "左"], ["right", "右"], ["off", "关"]], oa, (v, cx) => this.change("prefs", "option_as_alt", v === "auto" ? null : v, cx)) },
        ] },
      ];
    }
    if (page === "archive") return [
      { title: "存放", rows: [
        { title: "位置", desc: "每个终端一份：分段记录和交接时导出的完整历史", control: h_flex().flex_none().gap(S.sm).items_center().child(this.value(t, tilde(`${appHome()}/sessions`)))
          .child(button(t, "open-archive", "打开", { onClick: (_e, cx) => cx.spawn(async () => { await exec("sh", ["-c", `mkdir -p "$1" && open "$1"`, "sh", `${appHome()}/sessions`]).catch(() => null); }) })) },
        { title: "原始记录", desc: "各 CLI 自己的会话记录，Steer 只读取不改动", control: this.value(t, "只读") },
      ] },
      { title: "恢复", rows: [
        { title: "重启后自动恢复 Agent", desc: "电脑重启或 core 崩溃后，原终端里的 Agent 接着原来的对话启动（子 Agent 也一样），不替你发任何消息；你自己退出的不恢复", control: this.toggle(t, "auto-resume", st.archive?.auto_resume !== false, (v, cx) => this.change("steer", "archive.auto_resume", v ? null : false, cx)) },
      ] },
      { title: "导入来源", rows: SOURCES.map((s) => ({ title: s.name, lead: this.letter(t, s.letter), desc: s.shown, monoDesc: true, note: s.note,
        control: this.sources[s.key] === undefined ? this.value(t, "…") : div().flex_none().text_size(T.sm.size).text_color(this.sources[s.key] ? t.done : t.dim).child(this.sources[s.key] ? "可读" : "没有记录") })) },
      { title: "记忆系统", rows: [
        { title: "接入外部记忆系统", desc: "例如 Nowledge Mem：后台整理历史会话，新会话启动时注入。以后的版本提供", control: div().flex_none().px(S.sm).h(Z.button - S.xs - S.xxs).rounded(R.md).border_1().border_color(t.input).flex().items_center().text_size(T.sm.size).text_color(t.dim).child("未开放") },
      ] },
    ];
    return [];
  }

  row(t, r, last) {
    if (r.full) return div().p(S.md).child(r.control);
    return h_flex().min_h(Z.header + S.md).px(S.lg).py(S.sm + S.xxs).gap(S.lg).items_center()
      .when(!last, (el) => el.border_b_1().border_color(t.border))
      .when(Boolean(r.lead), (el) => el.child(r.lead))
      .child(v_flex().flex_1().min_w(0).gap(S.xxs)
        .child(div().text_size(T.md.size).text_color(t.foreground).child(r.title))
        // Paths and versions in the code face; words in the text face.
        .when(Boolean(r.desc), (el) => el.child(div().text_size(T.sm.size).text_color(t.muted).when(Boolean(r.monoDesc), (d) => d.font_family(mono())).child(r.desc)))
        .when(Boolean(r.note), (el) => el.child(div().text_size(T.sm.size).text_color(t.dim).child(r.note))))
      .child(r.control);
  }

  group(t, g, i) {
    return v_flex().gap(S.sm)
      .child(h_flex().h(S.xl).px(S.xs).items_center().justify_between()
        .child(div().text_size(T.sm.size).font_semibold().text_color(t.muted).child(g.title)).when(Boolean(g.head), (el) => el.child(g.head)))
      .child(v_flex().rounded(R.lg).border_1().border_color(t.input).bg(t.background).children(g.rows.map((r, j) => this.row(t, r, j === g.rows.length - 1))))
      .when(Boolean(g.foot), (el) => el.child(div().px(S.xs).text_size(T.sm.size).text_color(t.dim).child(g.foot)));
  }

  render(cx) {
    const t = steerTheme();
    const q = this.query.toLowerCase();
    let title, sub, groups;
    if (q) {
      title = "搜索"; sub = `“${this.query}”`;
      groups = PAGES.flatMap((p) => this.groups(t, p.id).map((g) => ({ ...g, title: `${p.name} · ${g.title}`, head: null, foot: null,
        rows: g.rows.filter((r) => !r.full && `${r.title} ${r.desc ?? ""}`.toLowerCase().includes(q)) }))).filter((g) => g.rows.length);
    } else {
      const p = PAGES.find((x) => x.id === this.page);
      if (p.id === "agent" && !checking()) this.probe(cx);
      title = p.name; sub = p.sub; groups = this.loaded ? this.groups(t, p.id) : [];
    }
    // The column sits on the window's own background; the top 40 px stay empty for macOS's window buttons.
    const nav = v_flex().w(Z.sidebar - S.lg).flex_none().h_full().pt(S.xxl + S.sm).px(S.sm + S.xxs).pb(S.md).gap(S.xxs)
      .child(h_flex().id("back").h(Z.control).px(S.sm).gap(S.sm).items_center().rounded(R.md).cursor_pointer().text_size(T.md.size).text_color(t.muted)
        .hover((s) => s.text_color(t.foreground)).on_click(() => this.close())
        .child(icon("arrow-left", 14, t.muted)).child("返回会话"))
      .child(searchBox(t, "settings-search", this.search, this.searchFocused).my(S.sm))
      .children(PAGES.map((p) => {
        const on = !q && p.id === this.page;
        return h_flex().id(`nav-${p.id}`).h(Z.row).px(S.sm + S.xxs).gap(S.sm + S.xxs).items_center().rounded(R.md).cursor_pointer().text_size(T.md.size)
          .when(on, (el) => el.bg(t.selected)).when(!on, (el) => el.hover((s) => s.bg(t.hover)))
          .text_color(on ? t.foreground : t.muted)
          .on_click((_e, cx) => { this.page = p.id; if (this.query) { this.search.set_value(""); this.query = ""; } cx.notify(); })
          .child(icon(p.icon, 14, on ? t.foreground : t.muted)).child(p.name);
      }))
      .child(div().flex_1())
      .child(div().px(S.sm).text_size(T.sm.size).font_family(mono()).text_color(t.dim).child(this.version ? `Steer · herdr-app ${this.version.replace(/^steer\s*/, "")}` : ""));
    const empty = q && !groups.length ? div().text_size(T.md.size).text_color(t.dim).child("没有匹配的设置项") : null;
    // The page is a floating card (DESIGN 4: window_gap from the edges, radius.lg, a 1px border).
    const body = v_flex().flex_1().min_w(0).h_full().bg(t.surface ?? t.background).rounded(R.lg).border_1().border_color(t.border).overflow_hidden()
      .child(v_flex().px(S.xl).pt(S.xl).pb(S.md).border_b_1().border_color(t.border)
        .child(div().text_size(T.lg.size).font_semibold().text_color(t.foreground).child(title))
        .child(div().text_size(T.md.size).text_color(t.muted).child(sub)))
      .when(Boolean(this.error), (el) => el.child(h_flex().mx(S.xl).mt(S.md).gap(S.xs + S.xxs).items_center().text_size(T.sm.size).text_color(t.blocked)
        .child(icon("triangle-alert", 12, t.blocked)).child(this.error)))
      .child(v_flex().id("settings-body").flex_1().min_h(0).overflow_y_scrollbar().px(S.xl).py(S.lg).gap(S.xl)
        .when(!this.loaded, (el) => el.child(div().text_size(T.sm.size).text_color(t.dim).child("正在读取设置…")))
        .children(groups.map((g, i) => this.group(t, g, i)))
        .when(Boolean(empty), (el) => el.child(empty)));
    // A full-window overlay has no frame of its own: paint the window's background. The corners
    // stay just inside the frame's radius (props().radius when the host gives it), for a host
    // that shows it as a framed window; the nav has no background of its own.
    const radius = typeof props()?.radius === "number" ? props().radius : R.lg - 1;
    return h_flex().size_full().bg(t.canvas ?? t.background).rounded(radius).track_focus(this.handle)
      .on_key_down((e, cx) => { if (e.key === "escape") { cx.stop_propagation(); this.close(); } })
      .child(nav)
      .child(v_flex().flex_1().min_w(0).h_full().py(Z.window_gap).pr(Z.window_gap).child(body));
  }
}
