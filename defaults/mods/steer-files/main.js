// A lazy file browser for the focused pane's folder, with bounded read-only previews.
import { View, div } from "gpui-kit";
import { v_flex, h_flex, Editor, EditorState, InputState } from "gpui-base";
import { spaces, panes, focused, exec, readTextFile, settings, window } from "herdr";
import { S, R as RAD, Z, T, icon, button, mono, repoStatus, repoRoot, refreshIfDue, watchRepo, gitNoise, inIgnored, readSteerConfig, searchBox, scrollY, panelShown, windowActive, FOOTER, steerTheme } from "./kit.js";

const PAGE = "files";
const CHEVRON = 12; // the folder chevron's box; a child row indents by it and the gap

function location() {
  const space = spaces().find(s => s.active), f = focused();
  const pane = f?.pane ? panes().find(p => p.pane === f.pane) : null;
  const on = f?.pane === null ? (f.terminal?.includes("/") ? f.terminal.split("/")[0] : null) : space?.machine ?? null;
  return { cwd: pane?.cwd || f?.cwd || space?.folder, on, space: space?.id };
}
const key = () => JSON.stringify(location());
const LANG = { ts: "js", tsx: "js", mts: "js", cts: "js", jsx: "js", mjs: "js", toml: "yaml", jsonc: "json", svelte: "html", vue: "html" };
const PER_FOLDER = 500, TOTAL = 5000;

async function directory(path, on) {
  const windowsDirectory = async () => {
    // Windows PowerShell otherwise uses the console code page; exec decodes UTF-8.
    // Links keep directory attributes even when dangling; check their target.
    // Other reparse points (OneDrive's folders) have no LinkType and are folders.
    // PowerShell reads curly single quotes as quotes too, so they're doubled like '.
    const r = await exec("powershell", ["-NoProfile", "-Command", "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); & { param($p) @(Get-ChildItem -LiteralPath $p -Force -ErrorAction Stop | Where-Object Name -ne '.git' | Select-Object -First 501 | ForEach-Object { @{ name=$_.Name; dir=($_.PSIsContainer -and (-not ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) -or -not $_.LinkType -or ($_.Target -and [IO.Directory]::Exists(([IO.Path]::Combine([IO.Path]::GetDirectoryName($_.FullName), $_.Target[0])))))) } }) | ConvertTo-Json -Compress } '" + path.replace(/['‘’‚‛]/g, "$&$&") + "'"], { on });
    if (r.code !== 0) throw new Error(r.stderr || "无法列出这个文件夹");
    const result = JSON.parse(r.stdout || "[]");
    return Array.isArray(result) ? result : [result];
  };
  if (!on && window()?.platform === "windows") return windowsDirectory();
  const script = 'n=0; for p in "$1"/* "$1"/.[!.]* "$1"/..?*; do [ -e "$p" ] || [ -L "$p" ] || continue; name=${p##*/}; [ "$name" = .git ] && continue; if [ -d "$p" ]; then kind=d; else kind=f; fi; printf "%s\\0%s\\0" "$kind" "$name"; n=$((n+1)); [ "$n" -gt 500 ] && break; done; test -d "$1"';
  let r;
  try { r = await exec("sh", ["-c", script, "files", path], { on }); }
  catch (e) {
    if (on && String(e).includes("cannot start sh: program not found")) return windowsDirectory();
    throw e;
  }
  if (r.code !== 0) throw new Error(r.stderr || "无法列出这个文件夹");
  const fields = r.stdout.split("\0"), out = [];
  for (let i = 0; i + 1 < fields.length; i += 2) out.push({ name: fields[i + 1], dir: fields[i] === "d" });
  return out;
}

export default class Files extends View {
  init(_props, cx) {
    this.query = ""; this.results = null;
    this.searchInput = InputState.new({ placeholder: "搜索文件名或内容" });
    // Search as you type, once typing pauses (each search runs git twice).
    this.searchInput.on("change", (_e, cx) => {
      this.query = this.searchInput.value().trim();
      this.searchTimer?.cancel();
      if (!this.query) { this.asked = (this.asked ?? 0) + 1; this.results = null; cx.notify(); return; }
      this.searchTimer = cx.timer.after(250, (cx) => this.search(cx));
    });
    this.searchInput.on("focus", (_e, cx) => { this.searchFocused = true; cx.notify(); });
    this.searchInput.on("blur", (_e, cx) => { this.searchFocused = false; cx.notify(); });
    this.names = null; // { key, list }: git ls-files for a root, until its folder changes
    this.saved = new Map();
    this.entries = new Map(); this.folders = new Set(); this.pending = new Set(); this.marks = {};
    this.refresh(cx);
  }

  refreshIfDue(cx) { refreshIfDue(this, PAGE, cx); }

  // The folder changed on disk: the file list for search is stale.
  dirty() { this.names = null; }

  // A file browser shows ignored folders too (dist/, target/, an opened node_modules/x).
  // Git's own churn is dropped. A change inside an ignored folder re-lists only the open
  // folder it is in (no git: its status can't change), at most once a second; anything
  // else reloads the panel. Returns whether to reload.
  watchBatch(paths, repo, ignored, cx) {
    const cwd = this.root;
    let reload = false;
    for (const p of paths) {
      if (p === cwd || p === repo) { reload = true; continue; }
      if (gitNoise(p, repo)) continue;
      if (!inIgnored(p, repo, ignored)) { reload = true; continue; }
      const rel = p.startsWith(`${cwd}/`) ? p.slice(cwd.length + 1) : null;
      if (rel === null) continue;
      const parent = rel.includes("/") ? rel.slice(0, rel.lastIndexOf("/")) : "";
      if (parent === "" || this.folders.has(parent)) (this.relist ??= new Set()).add(parent);
    }
    if (!reload && this.relist?.size && !this.relistTimer) {
      const context = this.context;
      this.relistTimer = cx.timer.after(1000, (cx) => {
        this.relistTimer = null;
        const folders = [...(this.relist ?? [])];
        this.relist = null;
        if (!this.current(context) || this.loading) return;
        cx.spawn(async (cx) => {
          for (const f of folders) {
            if (!this.current(context)) return;
            await this.loadFolder(f, context).catch(() => null);
          }
          cx.notify();
        });
      });
    }
    return reload;
  }

  current(context) {
    return this.context === context && key() === context.key;
  }

  async loadFolder(path, context) {
    const { on, cwd: root } = context;
    const entries = await directory(path ? `${root}/${path}` : root, on);
    if (!this.current(context) || (path && !this.folders.has(path))) return;
    const used = [...this.entries.entries()].filter(([p]) => p !== path).reduce((n, [, e]) => n + e.length, 0);
    this.entries.set(path, entries.slice(0, Math.max(0, Math.min(PER_FOLDER, TOTAL - used))).sort((a, b) => Number(b.dir) - Number(a.dir) || a.name.localeCompare(b.name)));
    if (entries.length > PER_FOLDER || used + entries.length > TOTAL) this.limited = true;
  }

  refresh(cx) {
    const { cwd, on } = location(), next = key();
    const visiting = next !== this.context?.key;
    if (visiting) {
      if (this.context) {
        this.saved.set(this.context.key, { folders: this.folders, file: this.file });
        this.context.watch?.pending?.cancel();
      }
      const saved = this.saved.get(next);
      this.context = { key: next, cwd, on, dirtyAt: 0 }; this.root = cwd; this.on = on; this.entries = new Map(); this.folders = new Set(saved?.folders);
      this.pending = new Set(); this.marks = {}; this.show(null); this.error = null; this.limited = false;
      this.loading = false;
      // Another session's folder: its search starts empty.
      this.searchTimer?.cancel(); this.asked = (this.asked ?? 0) + 1;
      if (this.query) { this.query = ""; this.searchInput.set_value(""); }
      this.results = null; this.names = null;
      if (saved?.file) this.show(saved.file, cx);
    }
    const context = this.context;
    const now = Date.now();
    if (!cwd) {
      context.catchUp = false;
      context.dirtyAt = 0;
      context.pollAt = Infinity; // nothing to read until another folder is shown
      return;
    }
    if (this.loading) return;
    if (context.catchUp && !context.dirtyAt) context.dirtyAt = now + 1;
    const request = {
      after: visiting ? now + 1 : context.dirtyAt || (context.lastStatus ?? -1) + 1,
      visiting,
      urgent: visiting || context.catchUp,
      allowInactive: visiting,
    };
    context.catchUp = false;
    context.pollAt = context.watchAt = now + 10000;
    this.loading = true;
    this.limited = false;
    cx.spawn(async cx => {
      try {
        const root = await repoRoot(cwd, on).catch(() => null);
        if (!this.current(context)) return;
        // A repo's folder is watched (noise dropped). Any other folder is not: a home folder
        // never stops changing (~/Library). It is read again when the panel is shown again,
        // another session is shown, or a folder is opened.
        if (root) watchRepo(this, PAGE, cwd, context, cx, root);
        else context.pollAt = Infinity;
        const dirtyAtListing = context.dirtyAt;
        for (const path of ["", ...this.folders]) {
          if (!this.current(context)) return;
          await this.loadFolder(path, context);
        }
        if (!this.current(context)) return;
        const marks = {};
        let covered = dirtyAtListing;
        if (root) {
          const scan = await repoStatus(root, on, request, cx, () => this.context === context);
          if (!scan || !this.current(context)) return;
          const { status, started, pollAt, watchAt } = scan;
          context.lastStatus = started;
          context.pollAt = pollAt;
          context.watchAt = watchAt;
          covered = Math.min(dirtyAtListing, started);
          if (request.urgent && request.after > started) context.catchUp = true;
          if (status?.code === 0) for (const entry of status.stdout.split("\0").filter(Boolean).slice(0, TOTAL)) {
            const xy = entry.slice(0, 2);
            marks[`${root}/${entry.slice(3)}`] = xy === "??" || xy.includes("A") ? "A" : xy.includes("U") ? "U" : xy.includes("D") ? "D" : "M";
          }
        } else {
          context.watchAt = Date.now();
        }
        if (!this.current(context)) return;
        if (context.dirtyAt <= covered) context.dirtyAt = 0;
        this.marks = marks; this.error = null;
      } catch (e) { if (this.current(context)) this.error = String(e); }
      finally {
        if (this.context === context) this.loading = false;
        cx.notify();
      }
    });
  }

  toggle(path, cx) {
    if (this.folders.has(path)) {
      for (const folder of [...this.folders]) if (folder === path || folder.startsWith(path + "/")) {
        this.folders.delete(folder);
        this.entries.delete(folder);
      }
    } else {
      this.folders.add(path);
      if (!this.entries.has(path) && !this.pending.has(path)) {
        const context = this.context;
        this.pending.add(path);
        cx.spawn(async cx => {
          try { await this.loadFolder(path, context); }
          catch (e) { if (this.current(context)) this.error = String(e); }
          finally { if (this.context === context) this.pending.delete(path); cx.notify(); }
        });
      }
    }
    cx.notify();
  }

  show(path, cx) {
    this.code?.release(); this.code = null; this.file = path; this.fileError = null;
    if (!path || !cx) return;
    const context = this.context, root = this.root, on = this.on;
    cx.spawn(async cx => {
      try {
        const text = await readTextFile(`${root}/${path}`, { on });
        if (this.file !== path || !this.current(context)) return;
        if (text === null) { this.fileError = "这个文件已不存在"; return; }
        if (text.includes("\0")) { this.fileError = "二进制文件，无法预览"; return; }
        const t = steerTheme(), ext = path.includes(".") ? path.split(".").pop() : "txt";
        this.code = EditorState.new({ language: LANG[ext] ?? ext, readonly: true,
          value: text.length > 400000 ? text.slice(0, 400000) + "\n… (file truncated)" : text,
          syntax: { keyword: t.ansi5, string: t.ansi2, comment: t.dim, function: t.ansi4, type: t.ansi3, number: t.ansi1, constant: t.ansi6 } });
      } catch { if (this.file === path && this.current(context)) this.fileError = "无法预览这个文件（二进制、太大或无法读取）"; }
      finally { cx.notify(); }
    });
  }

  rows(prefix, depth, out, t) {
    if (out.length >= TOTAL || depth > 40) return out;
    for (const entry of this.entries.get(prefix) ?? []) {
      if (out.length >= TOTAL) break;
      const path = prefix ? `${prefix}/${entry.name}` : entry.name, open = this.folders.has(path), mark = this.marks[`${this.root}/${path}`];
      out.push(h_flex().id(`file-${path}`).h(Z.button).flex_none().pl(S.sm + depth * (CHEVRON + S.sm)).pr(S.sm).gap(S.sm).items_center().rounded(RAD.md).cursor_pointer().hover(s => s.bg(t.hover))
        .on_click((_e, cx) => entry.dir ? this.toggle(path, cx) : this.show(path, cx))
        .child(entry.dir ? icon(`chevron-${open ? "down" : "right"}`, CHEVRON, t.dim) : div().w(CHEVRON).flex_none())
        .child(icon(entry.dir ? "folder" : "file", 14, t.muted))
        .child(div().flex_1().min_w(0).truncate().child(entry.name))
        // A fixed-width mark slot (DESIGN 7.2 文件树), colored as the changes panel colors it.
        .child(div().flex_none().w(S.md).text_size(T.xs.size).text_color(mark === "A" ? t.diff_add : mark === "D" || mark === "U" ? t.diff_del : t.blocked).child(mark ?? "")));
      if (entry.dir && open) this.rows(path, depth + 1, out, t);
    }
    return out;
  }

  // Search (DESIGN 7.2): file names and contents, through git, both local.
  search(cx) {
    const q = this.query, root = this.root, on = this.context?.on ?? null;
    if (!q || !root) { this.results = null; cx.notify(); return; }
    const ask = (this.asked = (this.asked ?? 0) + 1);
    const namesKey = JSON.stringify([on, root]);
    cx.spawn(async (cx) => {
      // The file list is read once per folder and kept until the folder changes (dirty()).
      let list = this.names?.key === namesKey ? this.names.list : null;
      if (!list) {
        const names = await exec("git", ["ls-files", "-co", "--exclude-standard"], { cwd: root, on }).catch(() => null);
        list = names?.code === 0 ? names.stdout.split("\n").filter(Boolean) : [];
        if (ask === this.asked && names?.code === 0) this.names = { key: namesKey, list };
      }
      if (ask !== this.asked) return;
      const hits = await exec("git", ["grep", "-I", "-i", "-n", "--max-count", "1", "-F", "--", q], { cwd: root, on }).catch(() => null);
      if (ask !== this.asked) return;
      const lower = q.toLowerCase();
      const byName = list.filter((f) => f.toLowerCase().includes(lower)).slice(0, 30).map((path) => ({ path }));
      const byText = (hits?.stdout ?? "").split("\n").filter(Boolean).slice(0, 30).map((l) => {
        const m = l.match(/^(.*?):(\d+):(.*)$/);
        return m ? { path: m[1], line: Number(m[2]), text: m[3].trim() } : null;
      }).filter((h) => h && !byName.some((n) => n.path === h.path));
      this.results = [...byName, ...byText];
      cx.notify();
    });
  }

  openInEditor(cx) {
    const path = this.file && this.root ? `${this.root}/${this.file}` : null;
    if (!path) return;
    cx.spawn(async () => {
      const { value: cfg } = await readSteerConfig();
      const app = cfg?.projects?.editor || "Visual Studio Code";
      await exec("open", ["-a", app, path]).catch(() => null);
    });
  }

  render(cx) {
    // Read a folder only while the panel is on screen; a hidden panel catches up when shown.
    const shown = windowActive() && panelShown(PAGE);
    if (key() !== this.context?.key) { if (shown || !this.context) this.refresh(cx); }
    else this.refreshIfDue(cx);
    const t = steerTheme();
    const font = this.code ? settings() : null;
    if (!this.searchInput) return div();
    const results = this.query && this.results ? this.results.map((r, i) => h_flex().id(`hit-${i}`).flex_none().min_h(Z.control).px(S.sm).gap(S.sm).items_center().rounded(RAD.md)
      .cursor_pointer().hover((s) => s.bg(t.hover)).on_click((_e, cx) => { this.show(r.path, cx); cx.notify(); })
      .child(icon("file", 13, t.muted))
      .child(v_flex().min_w(0).flex_1()
        .child(div().truncate().font_family(mono()).text_size(T.sm.size).text_color(t.foreground).child(r.path))
        .when(Boolean(r.text), (el) => el.child(div().truncate().text_size(T.sm.size).text_color(t.dim).child(`${r.line}: ${r.text}`))))) : null;
    return v_flex().id("files").size_full().min_h(0).text_color(t.foreground).text_size(T.md.size)
      .child(h_flex().h(Z.header).flex_none().px(S.lg).gap(S.sm).items_center().border_b_1().border_color(t.border)
        .when(Boolean(this.file), el => el.child(div().id("files-back").cursor_pointer().on_click((_e, cx) => { this.show(null); cx.notify(); }).child(icon("arrow-left", 14, t.muted))))
        .when(!this.file, (el) => el.child(icon("folder-tree", 14, t.foreground)))
        .child(div().text_size(T.lg.size).font_semibold().child("文件"))
        .child(div().flex_1().min_w(0).truncate().text_right().font_family(mono()).text_size(T.sm.size).text_color(t.dim).child(this.file ?? this.root?.split(/[\\/]/).pop() ?? "")))
      .when(!this.file, el => el
        .child(searchBox(t, "files-search", this.searchInput, this.searchFocused).flex_none().mx(S.md).mt(S.md))
        .child(scrollY("files-tree", v_flex().w_full().p(S.sm).children(results ?? this.rows("", 0, [], t))
          .when(Boolean(results) && !results.length, (el) => el.child(div().p(S.sm).text_size(T.sm.size).text_color(t.dim).child("没有匹配的文件")))
          .when(!results && (Boolean(this.error) || !this.entries.get("")?.length), el => el.child(div().p(S.sm).text_size(T.sm.size).text_color(t.dim).child(this.error || (this.loading ? "正在读取文件…" : this.root ? "没有文件" : "没有文件夹"))))
          .when(this.limited, el => el.child(div().p(S.sm).text_size(T.sm.size).text_color(t.dim).child("每个文件夹最多显示 500 项，共 5,000 项"))))))
      .when(Boolean(this.file), el => el.child(this.code
        ? Editor.new(this.code).font_family(font.font_family).text_size(Math.min(font.font_size ?? T.md.size, T.mono_md.size)).flex_1().min_h(0)
        : div().p(S.md).text_color(t.dim).child(this.fileError || "正在读取文件…"))
        .child(h_flex().flex_none().h(FOOTER).px(S.md).gap(S.sm).items_center().border_t_1().border_color(t.border)
          .child(div().flex_1())
          .child(button(t, "open-editor", "在编辑器中打开", { iconName: "external-link", onClick: (_e, cx) => this.openInEditor(cx) }))));
  }
}
