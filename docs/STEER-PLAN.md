# Steer 开发计划

DESIGN.md（v0.4.0）定界面与行为；本文件只记顺序、进度和验收方式。每完成一项就更新状态。

## 约束（不可违反）

- 不改 herdr-core；app 侧与上游差异尽量小，新东西优先写成 mod / layout。
- 测试只用隔离环境：`HC_SESSION=steer-dev STEER_HOME=/var/tmp/steer-dev/home`；绝不停止、重启使用者正在用的 Herdr 与 core。
- 不改各 CLI 的全局配置：状态栏、协作规则、提示都按会话注入。
- 不额外请求任何服务、不轮询；只用 CLI 自带数据和本地文件。
- Antigravity 一律用 `~/.local/bin/agy`（PinGate 脚本）；不显示、不记录邮箱。
- 不设置 `HERDR_APP_RELEASE`；不创建、不推送远程仓库（需使用者确认）。
- 浏览器 / 电脑操作能力（LCU）不做；快捷键设置不做；记忆系统只留扩展点。

## 里程碑

| # | 内容 | 验收 | 状态 |
|---|---|---|---|
| M0 | fork、改名、关闭 Herdr 更新与遥测、令牌层（主题 + tokens.js）、能编译 | `cargo build`、`cargo test` 通过；`--check` 通过 | 完成 |
| M1 | Steer 布局骨架：侧栏（搜索、收件箱/工作区、按项目分组的会话树与子 Agent 行）、顶栏面包屑、终端卡片、右侧图标栏 + 抽屉 | 隔离环境截图与画板对照（深浅两套） | 完成：深浅两套已截图对照 |
| M2 | 三个面板：变更（按分支范围、退回修改、暂存并提交）、文件（搜索、树、预览）、会话信息（汇总卡、协作记录、子会话视图） | 截图对照；对真实 git 仓库操作 | 完成 |
| M3 | 启动：自动发现 CLI、启动卡片、按会话注入（状态栏、协作规则、`hc --skill` 提示）；agy 走 PinGate | 隔离环境实际启动 5 家 CLI | 完成：5 家实测，启动卡片 + worktree 实测 |
| M4 | 统一状态栏：claude / agy / droid 命令型、codex 内置条目、devin 原生 | 各 CLI 实测一轮，状态栏格式符合 DESIGN 7.2 | 完成：5 家实测 |
| M5 | 协作：父子会话树、协作记录、收件箱「待确认」与通知、协作规则、手动委派（「…」菜单） | 主 Agent 实际并行调用子 Agent 一次 | 完成：droid 主会话并行调 droid + Devin |
| M6 | 会话存档与交接：5 家导入器、导出 history.md、同会话换 Agent、复述后等确认 | 实测 Claude Code → Codex 交接一次 | 完成：Claude Code → Codex → Antigravity 实测 |
| M7 | 设置：通用 / Agent / 协作规则 / 交接 / 项目与 worktree / 终端 / 会话存档 | 截图对照画板 | 完成（只放生效的项，见 STEER-VERIFY 偏差表） |
| M8 | 总验收：测试、截图逐张对照、端到端流程、文档 | 验收记录写入 docs/STEER-VERIFY.md | 完成 |

## 进度记录

- 2026-11-29：M0 改名、令牌脚本完成；首次 release 编译中。
- 2026-11-29：布局骨架与 6 个 steer-* mod 在隔离窗口跑通；`steer run` / `steer statusline` / `steer rules` 完成，Claude Code 实测显示统一状态栏（`○ 空闲 │ 模型 · high`）。Codex 状态栏改用其内置 `tui.status_line` 条目（含 model-with-reasoning），不走 MCP。
- 2026-11-29：M6 完成。`steer history` / `steer handoff`、交接卡片（steer-handoff）、委派卡片（steer-delegate）、会话信息「历史」分段与交接记录。实测 t1：Claude Code（WorkBuddy 429）→ 卡片交接 Codex（同一 WorkBuddy 也限流，卡住）→ 命令行交接 Antigravity（经 PinGate，已核对进程代理变量与连接全部走 127.0.0.1:17899）；agy 读完 5 段历史、复述 5 项含补充说明、停下等确认，确认后完成任务。修正：CLI 退出需两次快速 ctrl+c（间隔 250ms）。侧栏新增命令 steer-sidebar.launch / handoff / delegate / settings[:页]。
- 开发注意：LCU 操作 SteerDev.app 需使用者批准，未批准前用 `steer do` 命令通道驱动；`/var/tmp/steer-dev/relaunch.sh` 原子替换二进制后重启。
- 2026-11-29：M7 完成。steer-settings 窗口 7 页，herdr 的偏好写 settings.json（热加载）、Steer 的写 steer.json（保留未知键、写冲突时重读再写）。实测：collab.max / allowed 改后 `steer rules` 立即变化；font_size 改后窗口实时变 15。交接提示读取 handoff.overflow / restate，并要求看 git diff 与子 Agent；交接卡片读取 handoff.default_to。画板中 herdr 不支持的项未做（回滚行数、光标样式、分项通知、启动恢复、worktree 清理、存档保留、额度提示、界面字号、合并工具）。
- 2026-11-29：M4 完成。droid：`✓ 已完成 │ Opus 5.5 · medium │ Context 2%`（droid 不给额度字段，不显示）；Devin 原生 `SWE-2 Flash Medium · Context 7%`；agy、Codex、Claude 已在 M6 中实测。状态栏原始 JSON（去掉 email）存 run/status/<t>.raw.json 供排查。
- 2026-11-29：M5 完成。t5（droid）按注入规则用 `hc run --bg … steer run <agent> --child` 并行启动 t6（droid）与 t7（Devin），侧栏子行、协作记录、收件箱角标、待确认（t7 等 hc send 权限）均正确，主 Agent 收到两份 hc send 汇报并汇总。手动委派卡片：只读（t8）与可写（t9，新建 .worktrees/droid-l7os 并提交）均通过。修正：规则里直接写主会话终端 ID；新建 worktree 时把 /.worktrees/ 写入 .git/info/exclude；侧栏会话名优先用识别出的 Agent 名；handoff 第二次 ctrl+d 前先确认还没回到 shell。
- 已知：Devin 每次启动都问一次主题（选「不再询问」会改它的全局配置，未选）；Devin 在问主题时不上报状态，herdr 不把它算作待确认。
- 2026-11-29：M1 浅色截图与画板对照；M3 启动卡片「新建 worktree」实测（分支名改用本地时间）；打包产物改名 `dist/steer-<target>.tar.gz`。M8 验收记录见 docs/STEER-VERIFY.md（含偏差表与已知问题）。
- 2026-11-29：修复首轮 E2E 遗留问题（R07 后台崩溃自动恢复与子 Agent `holder_lost` 重建、H03/H05 SIGINT 保留 shell、I02 agy 信息面板、C09 损坏配置热恢复、X04 删目录容错、浮层按 key 去重）与 B1/B2/B3/RSS 性能基线（新增独立 `steer-status` 轻量化二进制、`git check-ignore` 增量缓存、`paint_grid` 复用）。
- 2026-11-29：视觉与工作流收敛（移除 `work`/`panel` 模糊阴影、微调 `border`/`input` 对比度、设置页 7→4 页、交接改用 `steer history --stats`、侧栏快捷 `+`/`×` 与待确认预览、面包屑展开侧栏、`steer-info` 清理 worktree、移除重复 JS 自动恢复），并完成多 CLI `AgentAdapter` 统一适配层重构（`src/steer/adapters/` + `steer agents [--json]`）与 `steer-kit` 三层拆分（`ui.js`/`host.js`/`kit.js`）。
- 2026-11-30：发布 `steer-v0.1.0` 并安装至 `/Applications/Steer.app`；针对 `agy ≥ 1.5.17` 额度问题（`#1890` / `#1886`）新增 `agy --agent` 默认拦截护栏与新建/委派/设置页并发提醒；建立 `docs/STEER-MEMORY.md` 沉淀架构决策与外部 CLI 踩坑记忆。
