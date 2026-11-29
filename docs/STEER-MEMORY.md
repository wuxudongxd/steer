# Steer 项目进展与决策记忆

本文件沉淀 Steer 的阶段进展、关键架构决策、外部 CLI 行为/合规踩坑记录与研发工作流约定，方便后续迭代和跨会话快速接续上下文。

> 配套文档：[DESIGN.md](../DESIGN.md)（设计规范与令牌） · [STEER-PLAN.md](STEER-PLAN.md)（里程碑与时间线） · [STEER-VERIFY.md](STEER-VERIFY.md)（验收记录） · [STEER-E2E.md](STEER-E2E.md)（端到端矩阵） · [STEER-PERF.md](STEER-PERF.md)（性能基线）

---

## 1. 当前版本与里程碑状态（2026-11-30）

- **主干状态**：M0–M8 全部验收完成；首轮 E2E 遗留问题、性能预算（B0–B3 / RSS）、视觉精修、日常动线优化、多 CLI 架构重构与 Antigravity 额度护栏均已合入 `main` 并通过 GitHub Actions CI（Linux + macOS 全绿）。
- **版本发布**：已发布首个标签 `steer-v0.1.0`；最新构建已安装至 `/Applications/Steer.app` 与 `~/.local/bin/steer`。

---

## 2. 关键架构决策（ADR）

| 主题 | 决策 | 原因与收益 |
|---|---|---|
| **与上游 Herdr 边界** | 绝不修改 `herdr-core`；界面与交互尽量写成 `defaults/mods/steer-*` 与 layout，最小化侵入上游 Rust 代码 | 保持 `herdr-core` 零分叉，方便跟进上游更新 |
| **多 CLI 统一适配层** | 5 家 CLI 的启动参数、会话发现、历史解析、安装检测与能力元数据全部收归 `src/steer/adapters/`（`AgentAdapter` trait + `AgentSpec` + `ALL` 注册表），并提供 `steer agents [--json]` | 消除 `steer` / `archive` / 前端多处重复判断；新增第 6 家 CLI 只需加一个适配器文件；单测强制校验 Rust 注册表与前端 `host.js` 一致 |
| **前端 `steer-kit` 分层** | 拆分为纯 UI 原语层 `ui.js`（零子进程/FS/Git）、宿主桥接层 `host.js`（零 GPUI 组件）与聚合入口 `kit.js`，由 `scripts/steer-tokens.ts` 自动同步并校验 | 避免 UI 组件与底层 Git/进程逻辑耦合，CI 自动防漂移 |
| **轻量化状态栏二进制** | 拆分独立 `crates/steer-status`（~676 KB，无 GPUI/GUI 依赖）直接执行状态栏命令 | 替代主二进制启动，单次调用 CPU 从 ~25 ms 降至 ~2.8 ms |
| **崩溃自动恢复单源化** | 仅由 Rust 后台事件循环（`src/window.rs`）触发 `archive::resume_auto_in_process()`，移除 `steer-sidebar` 中重复的 JS 恢复逻辑 | GPUI 在窗口被遮挡或后台时不执行 `render()`；Rust 后台循环确保静默窗口也能可靠恢复主会话与 `holder_lost` 子 Agent |
| **视觉边缘清晰度** | 移除 `defaults/layouts/main.json` 中 `work`/`panel` 工作区卡片的 `shadow: "sm"`，微调 `border`/`input` 对比度，仅保留弹窗阴影 | 消除 8 px 缝隙与圆角处的灰雾发虚阴影，并经 `PREVIOUS_STEER_THEMES` 自动无感迁移旧主题 |
| **设置与弹窗去噪** | 设置页从 7 页收束为 4 页（保留 `PAGE_ALIAS` 兼容旧入口）；交接卡片改用 `steer history --stats`；委派卡片去掉禁用行与多余 `hc machine ls` | 减少无用入口与磁盘 `preview.md` 残留，聚焦日常高频操作 |

---

## 3. 外部 CLI 合规与踩坑记忆

### Antigravity CLI（`agy`）
- **代理与路径约束**：始终通过 `~/.local/bin/agy`（PinGate 脚本）启动，缺失时拒绝启动；任何 Agent 的自定义 `path` 若指向非 PinGate 的 `agy`/Antigravity 二进制也会被 `refuse_unpinned_agy` 拦截。
- **合规边界（Antigravity Additional ToS 第 6 条）**：
  - **合规**：在 Steer（终端外壳）中运行官方原版 `agy` 交互会话；通过官方 `--settings` `statusLine` 被动从 stdin 接收模型与额度 JSON（零额外网络请求、不轮询 `/usage`、不读 OAuth 凭据）；由 `agy` 经 `hc run` 调用各自使用独立账号/API Key 的 Claude Code / Codex / droid / Devin。
  - **禁止触碰**：不得使用第三方反代、OAuth 桥接、多账号切号池或无人值守外部脚本将 `agy` 包装成无头 API 对外服务。
- **4× 自定义 Agent 扣额度（`google-antigravity/antigravity-cli#1890`）**：
  - `agy ≥ 1.5.17` 对 `--agent <custom>`、`.agents/agents/*`、插件自定义 Agent 及自定义 Agent 派生的子智能体按 4× 扣额度（官方确认为有意设计）；**默认 Agent 与内置 Agent 仍为 1×**。
  - **Steer 护栏**：`src/steer/adapters/agy.rs` 默认拦截 `user_args`/`extra` 中的 `--agent` / `--agent=...`（可通过 `agents.agy.allow_custom_agent: true` 显式放开）；规则与流程一律写在 `GEMINI.md` / `AGENTS.md` / `skills/`，不建自定义 Agent。
- **后台安全复审额外耗额（`#1886` / `#1823`）**：
  - `agy` 内置三级工具安全管线（`agy_tool_safety` → `sir_flash_lite` → `severe_internal_risks_agy`），对含管道符（`|`/`&&`）的命令、`write_file`/`edit_file` 或未知命令易升级预检；遇上游 429/503 或 10 s 超时时会回退到重型模型复审。
  - **Steer 护栏**：`collab.allowed` 默认不含 `agy`（仅 `["claude", "codex"]`）；新建会话、委派卡片与设置页在选用 `agy` 且存在并发风险时给出温和琥珀色提醒。日常推荐用 `agy` 做主控规划/审查，高频改文件与并行子任务交给其他 CLI。

### Factory droid
- **状态栏刷新限制（`droid v1.23.0`）**：仅在自身 snapshot key 变化时调用 `statusLine.command`，轮次结束后不再重跑。Steer 侧栏与信息面板直接读 `herdr-core` 实时状态，`steer-status` 额外用 `droid_transcript_outcome()` 读 `transcript_path` 末尾 ≤4 KB 兜底翻为「已完成」。
- **60 秒静默轮询**：droid 无条件每 60 秒轮询 `gh pr view` 与 `pmset -g systemstate`；Steer 为 droid 会话注入 `$STEER_HOME/run/droid-bin`（0700 脚本，仅拦截这两条精确调用，其余透明透传真实程序），开关 `agents.droid.quiet_polls`（默认 `true`）。

### Devin / Codex / Claude Code
- **Devin**：无状态栏接口，保持原生样式；每次启动询问主题（因不修改全局配置而保留原行为）；不支持 `effort` 参数。
- **Codex**：通过 `-c tui.status_line=...` 使用内置状态栏条目，通过 `-c developer_instructions=...` 按会话注入规则。
- **Claude Code**：新会话预先生成 `--session-id` UUID，存档首刻即知原生 ID；通过 `--settings` 注入状态栏、`--append-system-prompt` 注入规则。

---

## 4. 研发与验证约定

- **隔离开发**：始终使用 `HC_SESSION=steer-dev STEER_HOME=/var/tmp/steer-dev/home` 验证，不触碰日常 Herdr/`default` 会话及任何 CLI 全局配置。
- **远程构建优先**：不在本机执行重型 Rust 编译；Linux 编译与单测优先卸载到云端高内存 Linux VM（快速增量验证，用完即停），macOS Apple Silicon `.app` 打包与最终发布走 GitHub Actions `macos-15`（`.github/workflows/steer.yml`）。
- **静默调试不抢焦点**：本地重启开发包使用后台启动（`open -g`），优先使用 `steer do` / `steer shot` / `steer status` 静默验证。
- **隐私红线**：不设置 `HERDR_APP_RELEASE`；任何落盘文件与导出历史均经过 `scrub_emails` 脱敏，仓库文档与提交严禁包含个人邮箱或私有云项目凭据。

---

## 5. 后续可选演进（二期备忘，按需推进）

- 侧栏会话内联重命名（双击 / 右键改名）
- 会话存档按保留时长自动清理
- 额度将尽时的主动交接提示
- 刷新 `docs/readme/` 截图以匹配去阴影后的最新深/浅色主界面与 4 页设置
