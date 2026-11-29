import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input, Scrollbar, v_virtual_list } from "gpui-base";
import { spaces, panes, focused, terminals, exec, hc, readTextFile, watchFolder, theme, settings, window } from "herdr";
import { S, R as RAD, Z, T, icon, button, tid, mono, ago } from "./kit.js";

// The panels share data in one VM, but their host tasks belong to separate copies.
const scans = globalThis[Symbol.for("herdr.repoStatus.v2")] ??= new Map();

async function repoStatus(root, on, { after, visiting, urgent, allowInactive }, cx, current) {
  const repo = JSON.stringify([on, root]), now = Date.now();
  for (const [key, scan] of scans) {
    if (scan.pollAt <= now || (!scan.pollAt && scan.task.is_done())) scans.delete(key);
  }
  while (current()) {
    let scan = scans.get(repo);
    const pending = scan && !scan.pollAt && !scan.task.is_done();
    const reusable = scan?.status?.code === 0 && Date.now() < scan.pollAt
      && (scan.started >= after || (!urgent && Date.now() < scan.watchAt));
    if (!reusable && (!pending || (visiting && scan.started !== undefined && scan.started < after))) {
      if (!allowInactive && window()?.active === false) return null;
      const next = {};
      next.task = cx.spawn(async cx => {
        await cx.sleep(25); // Let both listeners for a watch batch join before starting Git.
        if (!allowInactive && window()?.active === false) return;
        next.started = Date.now();
        try {
          next.status = await exec("git", ["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all"], { cwd: root, on });
        } catch (error) {
          next.error = error;
        } finally {
          const finished = Date.now(), duration = finished - next.started;
          const delay = duration < 500 ? 0 : Math.min(60000, 5 * duration);
          next.watchAt = finished + delay;
          next.pollAt = finished + Math.max(10000, delay);
          if (next.status?.code !== 0 && scans.get(repo) === next) scans.delete(repo);
        }
      });
      scans.set(repo, next);
      scan = next;
    }
    // Resume through our own host task, so another copy's close cannot cancel our follow-up work.
    while (current() && !scan.pollAt && !scan.task.is_done()) await cx.sleep(50);
    if (!current()) return null;
    if (!scan.pollAt) continue; // The scanning copy closed or reloaded.
    return scan;
  }
  return null;
}

// Steer (DESIGN 7.2 变更范围): the shown session, or one of its writable
// sub-agents' worktrees picked above the list. A sub-agent shown in its
// parent's pane is the default scope there.
let scopePick = null; // { owner: terminal, cwd }
function session() {
  const space = spaces().find((s) => s.active), f = focused();
  const pane = f?.pane ? panes().find(p => p.pane === f.pane) : null;
  const ts = terminals();
  const shown = f?.shown && pane && f.shown !== pane.terminal ? ts.find((t) => t.address === f.shown) : null;
  const owner = shown ? shown.address : pane?.terminal ?? null;
  const cwd = shown ? shown.cwd : (pane?.cwd || f?.cwd || space?.folder);
  return { space, pane, owner, cwd, ts };
}
// The places a session's work can be in: its own folder, then each sub-agent's own folder.
export function scopes() {
  const { owner, cwd, ts } = session();
  const out = cwd ? [{ cwd, terminal: owner, label: null }] : [];
  const walk = (parent, depth) => {
    if (depth > 3) return;
    for (const t of ts.filter((x) => x.parent === parent)) {
      if (t.cwd && !out.some((o) => o.cwd === t.cwd)) out.push({ cwd: t.cwd, terminal: t.address, label: t.cwd.split("/").pop() });
      walk(t.address, depth + 1);
    }
  };
  if (owner) walk(owner, 0);
  return out;
}
function location() {
  const { space, cwd, owner } = session(), f = focused();
  const on = f?.pane === null ? (f.terminal?.includes("/") ? f.terminal.split("/")[0] : null) : space?.machine ?? null;
  const picked = scopePick && scopePick.owner === owner && scopes().some((s) => s.cwd === scopePick.cwd) ? scopePick.cwd : null;
  return { cwd: picked || cwd, on };
}
const key = () => JSON.stringify(location());
// Reads write nothing under .git (no index refresh or lock, no fsmonitor cookie):
// the folder watch would see it, and every refresh would start the next one.
const READ = ["--no-optional-locks", "-c", "core.fsmonitor=false", "-c", "diff.autoRefreshIndex=false"];
const countLines = (text) => text ? text.split("\n").length - Number(text.endsWith("\n")) : 0;
const wideGlyph = /[\p{Ideographic}\p{Emoji_Presentation}\p{Extended_Pictographic}\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\ufe10-\ufe19\ufe30-\ufe6f\uff01-\uff60\uffe0-\uffe6]/gu;

// Keep room for spacing marks and give wide glyphs at least two columns.
function displayColumns(text) {
  let columns = text.length;
  for (const glyph of text.match(wideGlyph) ?? []) {
    if (glyph.length === 1) columns++;
  }
  return columns;
}

// The diff was laid out for 11px text: 20px rows, 7px characters.
const rowHeight = size => Math.ceil(size * 1.8), charWidth = size => size * 0.64;

// Text draws a tab as nothing: pad each to the next 4-column stop.
const untab = (text) => text.replace(/[^\t]*\t/g, (s) => s.slice(0, -1).padEnd((s.length - 1) - (s.length - 1) % 4 + 4));

// Numbers each diff line once, so a frame only draws the rows on screen.
function diffRows(lines) {
  let old = 0, next = 0;
  return lines.map((line) => {
    const match = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(line);
    if (match) { old = +match[1]; next = +match[2]; return { kind: "@", text: line }; }
    const kind = line[0];
    if (kind === "-") return { kind, number: old++, text: untab(line.slice(1)) || " " };
    if (kind === "+") return { kind, number: next++, text: untab(line.slice(1)) || " " };
    if (kind === " ") { old++; return { kind, number: next++, text: untab(line.slice(1)) || " " }; }
    return { kind: "", text: line };
  });
}

export default class Changes extends View {
  init(_props, cx) {
    this.files = []; this.rows = []; this.longest = 0; this.gutterChars = 4; this.message = ""; this.handle = cx.focus_handle();
    this.input = InputState.new({ placeholder: "提交说明" });
    this.backInput = InputState.new({ placeholder: "要 Agent 怎么改" });
    this.backInput.on("submit", (_e, cx) => this.sendBack(cx));
    this.input.on("change", (_e, cx) => {
      const hadMessage = Boolean(this.message.trim());
      this.message = this.input.value();
      if (hadMessage !== Boolean(this.message.trim())) cx.notify();
    });
    this.input.on("submit", (_e, cx) => this.commit(cx));
    this.input.on("focus", (_e, cx) => { this.typing = true; cx.notify(); });
    this.input.on("blur", (_e, cx) => { this.typing = false; cx.notify(); });
    this.refresh(cx);
    cx.timer.every(500, cx => this.refreshIfDue(cx));
  }

  refreshIfDue(cx) {
    const active = window()?.active !== false, context = this.context;
    const refocused = active && this.windowActive === false;
    this.windowActive = active;
    if (!context) return;
    if (refocused && (context.dirtyAt || !context.watch)) context.catchUp = true;
    if (!active || this.loading || this.busy) return;
    const now = Date.now();
    if (context.catchUp || (context.dirtyAt && now >= context.watchAt) || now >= context.pollAt) this.refresh(cx);
  }

  watch(root, context, cx) {
    if (context.on || context.watch?.root === root) return;
    context.watch?.pending?.cancel();
    const watch = { root };
    context.watch = watch;
    cx.spawn(async cx => {
      try {
        while (this.context === context && context.watch === watch) {
          watch.pending = watchFolder(root);
          const paths = await watch.pending;
          if (paths.length && context.watch === watch && this.current(context)) {
            context.dirtyAt = Date.now() + 1;
            this.refreshIfDue(cx);
          }
        }
      } catch {
        if (context.watch === watch) context.watch = null;
      }
    });
  }

  // One visit to a folder: results from an earlier visit to the same folder are stale too.
  current(context) {
    return this.context === context && key() === context.key;
  }

  refresh(cx, force = false) {
    const { cwd, on } = location(), next = key();
    const visiting = next !== this.context?.key;
    if (visiting) {
      this.context?.watch?.pending?.cancel();
      this.context = { key: next, on, dirtyAt: 0 }; this.root = null; this.files = []; this.open = null;
      this.setLines([]); this.message = ""; this.input.set_value(""); this.error = null; this.note = null; this.closed = false; this.limited = false;
      this.loading = false;
    }
    // A load left behind in another folder (a slow git, a read that never ends) must not hold this one.
    const context = this.context;
    const now = Date.now();
    if (!cwd) {
      context.catchUp = false;
      context.dirtyAt = 0;
      context.pollAt = now + 10000;
      return;
    }
    if (this.loading || this.busy) return;
    if (force || (context.catchUp && !context.dirtyAt)) context.dirtyAt = now + 1;
    const request = {
      after: visiting ? now + 1 : context.dirtyAt || (context.lastStatus ?? -1) + 1,
      visiting,
      urgent: force || visiting || context.catchUp,
      allowInactive: force || visiting,
    };
    context.catchUp = false;
    context.pollAt = context.watchAt = now + 10000;
    this.loading = true;
    cx.spawn(async (cx) => {
      try {
        const top = await exec("git", ["rev-parse", "--show-toplevel"], { cwd, on });
        if (!this.current(context)) return;
        if (top.code !== 0) { this.root = null; this.files = []; this.setLines([]); this.open = null; this.error = "这里不是 git 仓库"; return; }
        const root = top.stdout.trim(), git = (args) => exec("git", [...READ, ...args], { cwd: root, on });
        this.watch(root, context, cx);
        const scan = await repoStatus(root, on, request, cx, () => this.context === context);
        if (!scan || !this.current(context)) return;
        const { status, started, pollAt, watchAt } = scan;
        context.lastStatus = started;
        context.pollAt = pollAt;
        context.watchAt = watchAt;
        // A failed scan still answers the edit that asked for it: retrying at once would spin.
        if (context.dirtyAt <= started) context.dirtyAt = 0;
        if (scan.error) throw scan.error;
        if (status.code !== 0) throw new Error(status.stderr);
        if (request.urgent && request.after > started) context.catchUp = true;
        const entries = status.stdout.split("\0").filter(Boolean), shown = entries.slice(0, 1000);
        const tracked = shown.some(entry => !entry.startsWith("??"));
        const hasHead = tracked && (await git(["rev-parse", "--verify", "HEAD"])).code === 0;
        const stats = {};
        const results = !tracked ? [] : hasHead ? [await git(["diff", "HEAD", "--numstat", "-z", "--no-renames"])] : [await git(["diff", "--cached", "--numstat", "-z", "--no-renames"]), await git(["diff", "--numstat", "-z", "--no-renames"])];
        for (const result of results) {
          if (result.code !== 0) throw new Error(result.stderr);
          for (const entry of result.stdout.split("\0")) {
            const [a, d, ...parts] = entry.split("\t");
            if (!parts.length) continue;
            const path = parts.join("\t"), old = stats[path] ?? { add: 0, del: 0 };
            stats[path] = { add: old.add + (Number(a) || 0), del: old.del + (Number(d) || 0), binary: a === "-" };
          }
        }
        const files = [];
        for (const entry of shown) {
          const xy = entry.slice(0, 2), path = entry.slice(3), fresh = xy === "??";
          const conflict = xy.includes("U") || xy === "AA" || xy === "DD";
          const s = conflict ? "U" : xy.includes("D") ? "D" : fresh || xy.includes("A") ? "A" : "M";
          const stat = stats[path] ?? { add: 0, del: 0 };
          files.push({ path, status: s, fresh, ...stat });
        }
        if (!this.current(context)) return;
        this.root = root; this.on = on; this.hasHead = hasHead; this.files = files; this.limited = entries.length > 1000; this.error = null;
        if (this.open && !files.some((f) => f.path === this.open)) { this.open = null; this.setLines([]); }
        // The first file's diff shows until you pick another.
        if (!this.open && !this.closed && files.length) this.open = files[0].path;
        if (this.open) {
          try { await this.load(this.open, context); }
          catch { if (this.current(context)) this.setLines(["无法预览这个改动（太大或无法读取）"]); }
        }
      } catch (e) { if (this.current(context)) this.error = String(e); }
      finally {
        if (this.context === context) this.loading = false;
        cx.notify();
      }
    });
  }

  async load(path, context) {
    const file = this.files.find((f) => f.path === path), root = this.root, on = this.on;
    if (!file) return;
    let lines;
    if (file.fresh || (!this.hasHead && file.status === "A")) {
      const text = await readTextFile(`${root}/${path}`, { on }).catch(() => null);
      if (text === null) lines = ["无法预览这个文件（二进制、太大或无法读取）"];
      else if (text.includes("\0")) lines = ["二进制文件，没有文本差异"];
      else {
        file.add = countLines(text);
        lines = [`@@ -0,0 +1,${file.add} @@`, ...text.slice(0, 400000).replace(/\n$/, "").split("\n").slice(0, 1500).map(l => `+${l}`)];
      }
    } else {
      const r = await exec("git", [...READ, "diff", ...(this.hasHead ? ["HEAD"] : []), "--no-ext-diff", "--no-textconv", "--no-color", "--", path], { cwd: root, on });
      if (r.code !== 0) throw new Error(r.stderr);
      const all = r.stdout.replace(/\n$/, "").split("\n"), first = all.findIndex((l) => l.startsWith("@@"));
      lines = first < 0 ? [file.binary ? "二进制文件有改动" : "没有文本差异"] : all.slice(first);
    }
    if (this.current(context) && this.open === path) this.setLines(lines.slice(0, 1500).map(line => line.length > 4000 ? line.slice(0, 4000) + "…（此行过长已截断）" : line));
  }

  setLines(lines) {
    this.rows = diffRows(lines);
    this.longest = Math.max(0, ...this.rows.map(row => displayColumns(row.text)));
    this.gutterChars = Math.max(4, String(Math.max(0, ...this.rows.map(row => row.number ?? 0))).length);
  }

  pick(path, cx) {
    this.open = this.open === path ? null : path; this.setLines([]); this.note = null;
    this.closed = !this.open;
    const context = this.context;
    if (this.open) cx.spawn(async (cx) => {
      try { await this.load(path, context); }
      catch (e) { if (this.current(context) && this.open === path) this.note = `无法预览这个改动：${e}`; }
      cx.notify();
    });
    cx.notify();
  }

  commit(cx) {
    if (!this.message.trim() || !this.root || this.busy || this.loading || this.context?.key !== key()) return;
    const root = this.root, on = this.on, context = this.context, message = this.message.trim();
    this.busy = true; this.note = null;
    cx.spawn(async (cx) => {
      try {
        for (const args of [["add", "-A"], ["commit", "-m", message]]) {
          const r = await exec("git", args, { cwd: root, on });
          if (r.code !== 0) throw new Error((r.stderr || r.stdout).trim());
        }
        if (this.current(context)) { this.message = ""; this.input.set_value(""); }
      } catch (e) { if (this.current(context)) this.note = `提交失败：${e}`; }
      finally { this.busy = false; this.refresh(cx, true); cx.notify(); }
    });
    cx.notify();
  }

  gutter(size) { return Math.ceil(this.gutterChars * charWidth(size)) + 2; }

  diffRow({ kind, number, text }, t, size) {
    const height = rowHeight(size);
    if (kind === "@") return div().w_full().px(12).h(height).flex_none().truncate().bg(t.hover).text_color(t.dim).child(text);
    return h_flex().w_full().h(height).flex_none().gap(10)
      .when(kind === "+", (e) => e.bg(t.diff_add_bg ?? t.ansi2 + "18").text_color(t.diff_add ?? t.foreground))
      .when(kind === "-", (e) => e.bg(t.diff_del_bg ?? t.ansi1 + "18").text_color(t.diff_del ?? t.foreground))
      .child(div().w(this.gutter(size)).flex_none().text_right().text_color(t.dim).child(number === undefined ? "" : String(number)))
      .child(div().flex_1().min_w(0).truncate().child(text));
  }

  loadBranch(cx) {
    const root = this.root, on = this.on;
    if (!root) return;
    cx.spawn(async (cx) => {
      const r = await exec("git", [...READ, "branch", "--show-current"], { cwd: root, on }).catch(() => null);
      if (this.root === root) { this.branchHere = r?.stdout?.trim() || null; cx.notify(); }
    });
  }

  loadLog(cx) {
    const root = this.root, on = this.on;
    if (!root) return;
    cx.spawn(async (cx) => {
      const r = await exec("git", [...READ, "log", "-30", "--format=%h%x09%s%x09%an%x09%at"], { cwd: root, on }).catch(() => null);
      this.log = (r?.stdout ?? "").split("\n").filter(Boolean).map((l) => { const [hash, subject, author, when] = l.split("\t"); return { hash, subject, author, when: ago(Number(when) * 1000) }; });
      cx.notify();
    });
  }

  // 退回修改: the note goes to the agent working in this scope, as text it reads.
  sendBack(cx) {
    const note = this.backInput?.value().trim();
    const target = this.backTarget;
    if (!note || !target) return;
    const scope = scopes().find((s) => s.cwd === location().cwd);
    const terminal = scope?.terminal;
    if (!terminal) return;
    const text = `请修改 ${target}：${note}`;
    cx.spawn(async (cx) => {
      const r = await hc(["send", terminal, text]).catch((e) => ({ code: 1, stderr: String(e) }));
      this.note = r?.code === 0 ? `已发给 ${tid(terminal)}` : `发送失败：${r?.stderr ?? ""}`;
      this.backTarget = null; this.backInput.set_value("");
      cx.notify();
    });
  }

  render(cx) {
    if (key() !== this.context?.key) { this.refresh(cx); this.log = null; }
    else this.refreshIfDue(cx);
    const t = theme(), size = Math.min(settings().font_size ?? 13, 12.5);
    const tab = this.tab ?? "uncommitted";
    // The log belongs to the scope shown: switching scope loads that one's.
    if (this.root !== this.logRoot) { this.logRoot = this.root; this.log = null; this.branchHere = null; this.loadBranch(cx); }
    if (tab === "commits" && this.log == null && this.root) { this.log = []; this.loadLog(cx); }
    const enabled = Boolean(this.message.trim() && this.root && !this.busy && !this.loading);
    const all = scopes(), here = location().cwd;
    const branch = this.branchHere ?? (spaces().find((x) => x.active)?.branch) ?? null;
    const seg = (id, label) => h_flex().id(`ctab-${id}`).flex_1().h(26).rounded(RAD.md - 2).justify_center().items_center().gap(S.xs + 2).cursor_pointer().text_size(T.sm.size)
      .when(tab === id, (el) => el.bg(t.surface).border_1().border_color(t.input).text_color(t.foreground))
      .when(tab !== id, (el) => el.text_color(t.muted))
      .on_click((_e, cx) => { this.tab = id; cx.notify(); })
      .child(label);
    const fileCard = (f) => {
      const open = this.open === f.path;
      return v_flex().id(`card-${f.path}`).flex_none().mx(S.md).mb(S.sm).rounded(RAD.lg).border_1().border_color(t.input).overflow_hidden()
        .child(h_flex().id(`change-${f.path}`).h(34).px(S.md).gap(S.sm).items_center().cursor_pointer().hover((s) => s.bg(t.hover)).on_click((_e, cx) => this.pick(f.path, cx))
          .child(div().w(12).text_size(T.xs.size).text_color(f.status === "A" ? t.diff_add : f.status === "D" || f.status === "U" ? t.diff_del : t.blocked).child(f.status))
          .child(div().flex_1().min_w(0).truncate().font_family(mono()).text_size(T.sm.size).text_color(t.foreground).child(f.path))
          .when(f.add > 0, (e) => e.child(div().font_family(mono()).text_size(T.sm.size).text_color(t.diff_add).child(`+${f.add}`)))
          .when(f.del > 0, (e) => e.child(div().font_family(mono()).text_size(T.sm.size).text_color(t.diff_del).child(`−${f.del}`))))
        .when(open, (el) => el.child(div().h(Math.min(320, Math.max(1, this.rows.length) * rowHeight(size))).relative().border_t_1().border_color(t.border).font_family(mono()).text_size(size)
            .child(div().id("changes-diff-x").size_full().overflow_x_scrollbar()
              .child(div().w_full().min_w(Math.max(300, this.longest * charWidth(size) + this.gutter(size) + 20)).h_full().child(v_virtual_list("changes-diff", this.rows.length, rowHeight(size), (i) => String(i),
                (range) => this.rows.slice(range.start, range.end).map((row) => this.diffRow(row, t, size))).size_full())))
            .child(Scrollbar.vertical("changes-diff").viewport_from_layout().absolute().inset_0()))
          .child(h_flex().h(40).px(S.md).gap(S.sm).items_center().border_t_1().border_color(t.border)
            .when(this.backTarget === f.path, (el) => el
              .child(h_flex().id("back-note").flex_1().h(28).px(S.sm).rounded(RAD.md).bg(t.hover).items_center().on_mouse_down("left", (_e, cx) => cx.stop_propagation())
                .child(Input.new(this.backInput).flex_1().h_full().text_size(T.sm.size).text_color(t.foreground)))
              .child(button(t, "back-send", "发送", { primary: true, onClick: (_e, cx) => this.sendBack(cx) })))
            .when(this.backTarget !== f.path, (el) => el.child(div().flex_1())
              .child(button(t, `back-${f.path}`, "退回修改", { iconName: "undo-2", onClick: (_e, cx) => { this.backTarget = f.path; this.backInput.focus(); cx.notify(); } })))));
    };
    const list = tab === "uncommitted"
      ? (this.files.length ? this.files.map(fileCard) : [div().px(S.lg).py(S.md).text_size(T.sm.size).text_color(t.dim)
          .child(this.error ? "这里不是 git 仓库" : this.loading ? "正在读取改动…" : this.root ? "没有未提交的改动" : "没有文件夹")])
      : (this.log ?? []).map((c, i) => h_flex().id(`commit-${c.hash}`).flex_none().h(44).mx(S.md).px(S.sm).gap(S.sm + 2).items_center()
          .when(i > 0, (el) => el.border_t_1().border_color(t.border))
          .child(div().w(8).h(8).rounded(4).when(i === 0, (el) => el.bg(t.foreground)).when(i > 0, (el) => el.border_1().border_color(t.dim)))
          .child(v_flex().flex_1().min_w(0)
            .child(div().truncate().text_size(T.md.size).text_color(t.foreground).child(c.subject))
            .child(div().truncate().text_size(T.sm.size).text_color(t.dim).child(`${c.hash} · ${c.author} · ${c.when}`))));
    return v_flex().id("changes").size_full().min_h(0).text_color(t.foreground).text_size(T.md.size).track_focus(this.handle)
      .on_key_down((e, cx) => {
        if (e.key === "escape" && this.typing) { this.typing = false; this.handle.focus(); cx.stop_propagation(); cx.notify(); }
      })
      .child(h_flex().h(Z.header).flex_none().px(S.lg).gap(S.sm).items_center().border_b_1().border_color(t.border)
        .child(icon("git-compare-arrows", 14, t.foreground)).child(div().text_size(T.lg.size).font_semibold().child("变更")))
      .child(h_flex().mx(S.md).mt(S.md).p(2).gap(2).rounded(RAD.md).bg(t.hover)
        .child(seg("uncommitted", h_flex().gap(S.xs + 2).child("未提交").child(div().font_family(mono()).text_color(t.dim).child(String(this.files.length)))))
        .child(seg("commits", "提交记录")))
      .when(all.length > 1, (el) => el.child(h_flex().mx(S.md).mt(S.sm).gap(S.xs + 2).flex_wrap().children(all.map((sc, i) => {
        const on = sc.cwd === here;
        return h_flex().id(`scope-${i}`).h(28).px(S.sm + 2).gap(S.xs + 2).rounded(RAD.md).items_center().cursor_pointer().font_family(mono()).text_size(T.sm.size)
          .when(on, (e) => e.border_1().border_color(t.input).text_color(t.foreground)).when(!on, (e) => e.text_color(t.muted).hover((s) => s.bg(t.hover)))
          .on_click((_e, cx) => { scopePick = { owner: session().owner, cwd: sc.cwd }; this.refresh(cx); cx.notify(); })
          .child(sc.label ?? (branch || sc.cwd.split("/").pop()))
          .when(Boolean(sc.label), (e) => e.child(div().text_color(t.dim).child(tid(sc.terminal))));
      }))))
      .child(v_flex().id("changes-list").flex_1().min_h(0).pt(S.md).overflow_y_scrollbar().children(list))
      .when(this.limited, el => el.child(div().px(S.md).py(S.xs).text_size(T.xs.size).text_color(t.dim).child("只显示前 1,000 个改动的文件")))
      .when(Boolean(this.note), (e) => e.child(div().px(S.md).pb(S.sm).text_size(T.sm.size).text_color(t.muted).child(this.note)))
      .when(tab === "uncommitted" && this.files.length > 0, (el) => el.child(h_flex().flex_none().px(S.md).pt(S.sm).gap(S.sm)
        .child(div().id("commit-message").flex_1().min_w(0).h(Z.control).px(S.sm + 2).flex().items_center().rounded(RAD.md).bg(t.hover).cursor_text().on_mouse_down("left", (_e, cx) => cx.stop_propagation())
          .child(Input.new(this.input).h_full().text_size(T.sm.size).text_color(t.foreground)))))
      .child(h_flex().flex_none().h(52).px(S.md).gap(S.sm).items_center().border_t_1().border_color(t.border)
        .child(div().flex_1().min_w(0).truncate().font_family(mono()).text_size(T.sm.size).text_color(t.muted)
          .child(this.root ? `${here?.split("/").pop() === this.root.split("/").pop() && branch ? branch : here?.split("/").pop()} · ${this.files.length} 个未暂存` : ""))
        .child(button(t, "commit", this.busy ? "正在提交…" : "暂存并提交", { primary: enabled, onClick: (_e, cx) => this.commit(cx) })));
  }
}
