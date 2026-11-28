window.STEER_PANELS = {
  changes: {
    title: "变更审阅 · 3 个文件",
    html: `
      <div id="steer-toast" class="toast-banner">已通过 hc send t4 将行级修改意见发回当前 Antigravity 会话</div>
      <div class="diff-card">
        <div class="diff-file-head">
          <span>crates/ade-engine/src/sessions.rs</span>
          <span><span class="diff-stats-add">+42</span><span class="diff-stats-del">-8</span></span>
        </div>
        <div class="diff-lines">
          <div class="diff-line"><span class="diff-ln">48</span><span>pub fn query_unified(filter: &amp;Scope) -&gt; Vec&lt;Session&gt; {</span></div>
          <div class="diff-line del"><span class="diff-ln">49</span><span>-   exec_python_reader(&amp;filter.cwd)</span></div>
          <div class="diff-line add"><span class="diff-ln">49</span><span>+   let agy = self.scan_agy_sqlite(&amp;filter)?;</span></div>
          <div class="diff-line add"><span class="diff-ln">50</span><span>+   let cc  = self.scan_claude_jsonl(&amp;filter)?;</span></div>
          <div class="diff-line add"><span class="diff-ln">51</span><span>+   let cx  = self.scan_codex_state(&amp;filter)?;</span></div>
          <div class="diff-line add"><span class="diff-ln">52</span><span>+   merge_with_live_hc_terminals(agy, cc, cx)</span></div>
          <div class="diff-line"><span class="diff-ln">53</span><span>}</span></div>
        </div>
        <div class="review-box">
          <span style="font-size:12px;color:var(--text-secondary)">第 49–52 行 · 已支持 OSC 7577 唤醒</span>
          <button type="button" class="action-btn" data-send-review="1">
            <ryugi-icon name="send" size="13"></ryugi-icon>
            打回 Agent 微调
          </button>
        </div>
      </div>
      <div class="diff-card">
        <div class="diff-file-head">
          <span>crates/ade-engine/src/worktree.rs</span>
          <span><span class="diff-stats-add">+26</span><span class="diff-stats-del">-0</span></span>
        </div>
        <div class="diff-lines">
          <div class="diff-line add"><span class="diff-ln">14</span><span>+ pub fn spawn_isolated_task(repo: &amp;Path, branch: &amp;str)</span></div>
          <div class="diff-line add"><span class="diff-ln">15</span><span>+     -&gt; Result&lt;WorktreeHandle&gt;</span></div>
        </div>
      </div>
      <div style="display:flex;justify-content:space-between;align-items:center;padding-top:4px">
        <span style="font-size:12px;color:var(--text-muted)">分支 feat/session-hub · 2 个待暂存</span>
        <button type="button" class="action-btn primary">暂存并提交变更</button>
      </div>
    `
  },
  history: {
    title: "统一历史归档 · 62 条",
    html: `
      <div style="font-size:12px;color:var(--text-secondary);padding:2px 2px 4px">
        原生聚合 Antigravity / Claude Code / Codex 本地库，点击直接原位唤醒
      </div>
      <div class="history-item">
        <div class="history-top">
          <div style="display:flex;align-items:center;gap:8px">
            <span class="agent-tag">A</span>
            <strong style="font-size:13px">PingGate 自动更新失败排查</strong>
          </div>
          <span class="row-meta">14h</span>
        </div>
        <div class="row-sub">~/Code/pingate · Antigravity · 24 轮对话</div>
        <div><button type="button" class="quiet-btn"><ryugi-icon name="rotate-ccw" size="13"></ryugi-icon> 在原目录唤醒会话</button></div>
      </div>
      <div class="history-item">
        <div class="history-top">
          <div style="display:flex;align-items:center;gap:8px">
            <span class="agent-tag">C</span>
            <strong style="font-size:13px">Workers D1 多节点延迟聚合优化</strong>
          </div>
          <span class="row-meta">1d</span>
        </div>
        <div class="row-sub">~/Code/CF-Server-Monitor · Claude Code · Magpie</div>
        <div><button type="button" class="quiet-btn"><ryugi-icon name="rotate-ccw" size="13"></ryugi-icon> 在原目录唤醒会话</button></div>
      </div>
      <div class="history-item">
        <div class="history-top">
          <div style="display:flex;align-items:center;gap:8px">
            <span class="agent-tag">X</span>
            <strong style="font-size:13px">播放器插件沙盒生命周期重构</strong>
          </div>
          <span class="row-meta">2d</span>
        </div>
        <div class="row-sub">~/Code/hghub-new · Codex · worktree/plugin-api</div>
        <div><button type="button" class="quiet-btn"><ryugi-icon name="rotate-ccw" size="13"></ryugi-icon> 在原目录唤醒会话</button></div>
      </div>
    `
  },
  files: {
    title: "工作区文件 · steer",
    html: `
      <div class="diff-card" style="padding:8px">
        <div class="nav-row"><ryugi-icon name="folder" size="15"></ryugi-icon><span class="row-title">crates/ade-engine/src</span><span class="row-meta">4 项</span></div>
        <div class="nav-row is-active" style="padding-left:26px"><span class="row-title" style="font-family:var(--font-mono);font-size:12px">sessions.rs</span><span class="row-meta" style="color:var(--diff-add-text)">M</span></div>
        <div class="nav-row" style="padding-left:26px"><span class="row-title" style="font-family:var(--font-mono);font-size:12px">worktree.rs</span><span class="row-meta" style="color:var(--diff-add-text)">A</span></div>
        <div class="nav-row"><ryugi-icon name="folder" size="15"></ryugi-icon><span class="row-title">defaults/mods/workbench</span><span class="row-meta">6 项</span></div>
        <div class="nav-row"><ryugi-icon name="folder" size="15"></ryugi-icon><span class="row-title">src (GPUI Host)</span><span class="row-meta">28 项</span></div>
      </div>
      <div style="font-size:12px;color:var(--text-muted);padding:0 4px">右键任意文件可一键插入当前 Agent 终端路径</div>
    `
  },
  git: {
    title: "提交泳道图 · 3 个活跃分支",
    html: `
      <div class="history-item">
        <div class="history-top"><strong style="font-size:13px">feat(ade): Rust FTS5 三家历史会话聚合</strong><span class="row-meta">HEAD</span></div>
        <div class="row-sub"><span class="crumb-branch">feat/session-hub</span> · 刚刚</div>
      </div>
      <div class="history-item">
        <div class="history-top"><strong style="font-size:13px">chore: 独立白牌化 Steer.app 与 ~/.config/steer</strong><span class="row-meta">c81f20a</span></div>
        <div class="row-sub"><span class="crumb-branch">main</span> · 28 分钟前</div>
      </div>
      <div class="history-item">
        <div class="history-top"><strong style="font-size:13px">upstream: 同步 herdr-app 0.1.18 与 OSC 7577</strong><span class="row-meta">94ab112</span></div>
        <div class="row-sub"><span class="crumb-branch">upstream/master</span> · 昨天</div>
      </div>
    `
  }
};

window.renderSidebarItems = function (mode) {
  if (mode === "inbox") {
    return `
      <div class="section-label"><span>需要你确认</span><span>2</span></div>
      <button type="button" class="nav-row">
        <span class="status-dot blocked"></span>
        <span class="agent-tag">C</span>
        <span class="row-main">
          <div class="row-title">审批 D1 迁移 SQL 执行权限</div>
          <div class="row-sub">CF-Server-Monitor · Claude</div>
        </span>
        <span class="row-meta blocked">待拍板</span>
      </button>
      <button type="button" class="nav-row">
        <span class="status-dot done"></span>
        <span class="agent-tag">X</span>
        <span class="row-main">
          <div class="row-title">完成代理出口泄漏单测补齐</div>
          <div class="row-sub">pingate · Codex · +84 -12</div>
        </span>
        <span class="row-meta" style="color:var(--status-done)">待审阅</span>
      </button>
      <div class="section-label"><span>后台运行中</span><span>2</span></div>
      <button type="button" class="nav-row is-active">
        <span class="status-dot working"></span>
        <span class="agent-tag">A</span>
        <span class="row-main">
          <div class="row-title">统一会话索引引擎架构实现</div>
          <div class="row-sub">steer · Antigravity + 子终端 t5</div>
        </span>
        <span class="row-meta">运行中</span>
      </button>
    `;
  }
  return `
    <div class="section-label"><span>steer</span><span style="font-family:var(--font-mono)">feat/session-hub</span></div>
    <button type="button" class="nav-row is-active">
      <span class="status-dot working"></span>
      <span class="agent-tag">A</span>
      <span class="row-main">
        <div class="row-title">统一会话索引引擎架构实现</div>
        <div class="row-sub">t4 主会话 · 挂载子 Agent t5</div>
      </span>
      <span class="row-meta">2m</span>
    </button>
    <button type="button" class="nav-row">
      <span class="status-dot idle"></span>
      <span class="agent-tag">C</span>
      <span class="row-main">
        <div class="row-title">GPUI 浅色/深色 Token 校准</div>
        <div class="row-sub">已收纳 · 点击原位恢复</div>
      </span>
      <span class="row-meta">1h</span>
    </button>
    <div class="section-label"><span>CF-Server-Monitor</span><span style="font-family:var(--font-mono)">main</span></div>
    <button type="button" class="nav-row">
      <span class="status-dot blocked"></span>
      <span class="agent-tag">C</span>
      <span class="row-main">
        <div class="row-title">审批 D1 迁移 SQL 执行权限</div>
        <div class="row-sub">worktree/d1-alert · Claude</div>
      </span>
      <span class="row-meta blocked">待拍板</span>
    </button>
    <div class="section-label"><span>pingate</span><span style="font-family:var(--font-mono)">fix/leak-guard</span></div>
    <button type="button" class="nav-row">
      <span class="status-dot done"></span>
      <span class="agent-tag">X</span>
      <span class="row-main">
        <div class="row-title">完成代理出口泄漏单测补齐</div>
        <div class="row-sub">Codex · 待审阅 Diff</div>
      </span>
      <span class="row-meta">18m</span>
    </button>
  `;
};

window.STEER_TERMINAL_HTML = `
  <div>
    <div class="term-user">把 Antigravity、Claude Code 和 Codex 的本地会话统一收进 Rust SQLite 索引里，派 Claude 核对一下 Codex 的表结构。</div>
    <div class="term-block">
      <div class="term-step"><span class="term-ok">✓</span><span>已读取 ~/.gemini/antigravity-cli/conversation_summaries.db（FTS5 索引就绪）</span></div>
      <div class="term-step"><span class="term-ok">✓</span><span>已通过 hc run --bg --name schema-scout 拉起子终端 t5 (Claude Code)</span></div>
    </div>
    <div class="term-hc-card">
      <div class="term-hc-head">
        <span>&lt;hc from="t5 · schema-scout"&gt; 子智能体回报</span>
        <span>耗时 14s · 点击可弹窗预览 t5</span>
      </div>
      <div class="term-hc-body">
        已核对 ~/.codex/state_5.sqlite 与 session_index.jsonl：可直接按 cwd 规范化路径并与 hc 活跃终端的 OSC 7577 标签实时合并，无需任何外部 Python 脚本。
      </div>
    </div>
    <div class="term-block">
      <div class="term-step"><span style="color:var(--status-working)">●</span><span>正在生成 crates/ade-engine/src/sessions.rs 并运行 cargo test...</span></div>
    </div>
  </div>
  <div class="term-prompt-box">
    <div class="term-input-line">
      <span style="color:var(--text-muted)">&gt;</span>
      <span style="color:var(--text-muted)">继续输入指令，或按 ⌥M 立即插话...</span>
      <span class="term-cursor"></span>
    </div>
    <div class="agy-statusline">
      <span>● 运行中 · Gemini 4 Carbon · ~/Code/steer · t4</span>
      <span class="quota-track">额度 <span class="quota-bar"><span class="quota-fill"></span></span> 66% 剩余 · herdr-core 0.1.22</span>
    </div>
  </div>
`;
