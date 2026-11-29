# Steer 验收记录

2026-11-29，本机 macOS（Apple Silicon）。全部在隔离环境中进行：`HC_SESSION=steer-dev`、`STEER_HOME=/var/tmp/steer-dev/home`，开发包 `/var/tmp/steer-dev/SteerDev.app`。使用者自己的 Herdr 与 core（default 会话）全程未停止、未连接。

## 1. 自动测试

| 范围 | 结果 |
|---|---|
| herdr-app + steer-status（Linux CI `46266720548`） | 649 通过，0 失败，2 忽略（另集成测试 commands / notices / skill / colrv1 全通过） |
| herdr-app + steer-status（macOS release CI `46266720548`） | 645 通过，0 失败，2 忽略（5 个依赖 `debug_bounds` 的测试仅跑 Linux） |
| herdr-shell（上游，未改动） | 734 通过，2 失败 |
| `bun scripts/steer-tokens.ts --check` | 通过（主题与 tokens.js 与 DESIGN.md 一致） |
| `steer check <mod>`（10 个 steer-* mod） | 全部通过 |

herdr-shell 的 2 个失败与 Steer 无关：

- `a_readonly_script_editor_remains_selectable`：在上游 fork 点 4c14b47 的原始代码上同样失败（render.rs:5796 断言），fork 之后 `crates/` 没有任何改动。
- `websocket_sends_ordinary_and_custom_protocol_headers`：单独运行通过，只在整套并行运行时偶发失败。
- 上游 `ci.yml` 也写明 herdr-shell 的测试在 macOS / Windows 上本就失败，只在 Linux 上运行。

## 2. 端到端流程（真实 CLI）

| 流程 | 做法 | 结果 |
|---|---|---|
| 启动（M3） | 启动卡片：选 Devin、ho-test、任务、勾「新建独立 worktree」 | 新建 `.worktrees/steer-…` 与分支 `steer/…`，Devin 在新 space 中带任务启动 |
| 统一状态栏（M4） | 5 家各跑一轮 | Claude Code：`○ 空闲 │ DeepSeek-V4.1-Flash · WorkBuddy · high`；Codex：内置条目 `Working · 模型 high · Context · 额度`；Antigravity（PinGate）：`✓ 已完成 │ Gemini 4 Neon · high │ Context 3% │ 5h 99% · 7d 80%`；droid：`✓ 已完成 │ Opus 5.5 · medium │ Context 2%`；Devin 原生：`SWE-2 Flash Medium · Context 7%` |
| 并行委派（M5） | droid 主会话 t5 收到「并行做两件只读小事」 | 按注入规则用 `hc run --bg … steer run <agent> --child` 同时启动 t6（droid）、t7（Devin）；侧栏子行、协作记录、收件箱角标、t7「待确认」都正确；两份 `hc send` 汇报回到 t5 并汇总 |
| 手动委派（M5） | 「…」→ 委派子任务：只读一次、可写一次 | 只读 t8 汇报文件列表；可写 t9 在新 `.worktrees/droid-l7os` 中提交 `add colors`，主目录不变 |
| 交接（M6） | t1：Claude Code（WorkBuddy 429）→ 卡片交接 Codex → 命令行交接 Antigravity | 同一终端、同一会话；Antigravity 读完 5 段完整历史，复述目标 / 决定 / 纠正 / 已完成 / 未完成（含补充说明），停下等确认；确认后完成任务 |
| 设置（M7） | 7 页逐页打开；改协作上限、允许的 Agent、默认接手、终端字号 | steer.json / settings.json 正确写入且保留未知键；`steer rules` 立即变化；终端字号实时变化；测试值已恢复 |
| 重启后自动恢复 | 用启动卡片新开 droid（t13）、Antigravity（t14）、Devin（t15），各答一句；手动退出 t15 的 Devin；只杀 steer-dev 的 core holder 模拟崩溃 | core 重建后约 30 秒内，t13 自动跑 `droid --resume 682f…`，t14 自动跑 `agy --conversation 4e84…`，都回到原对话（之前的回答还在），状态栏正常，agy 仍走 PinGate；t15 判为「用户退出」，没有被拉起；没记 shell 的旧会话（t1、t5…）不动 |
| 打包 | `scripts/package` | `dist/steer-macos-aarch64.tar.gz`，内含 `Steer.app`（`io.github.wuxudongxd.steer`，ad hoc 签名） |

安全核对：

- Antigravity 进程带 PinGate 的代理变量，外连全部到 127.0.0.1:17899（`lsof` 核对）。
- 状态栏原始 JSON 去掉 email 后才落盘。
- 未设置 `HERDR_APP_RELEASE`，因此 herdr 的更新、遥测、反馈发送在编译期关闭。

## 3. 截图

`docs/verify/`：

- 01 深色 · 会话信息（历史 5 段、交接记录）
- 02 深色 · 并行委派中（子 Agent 树、待确认、协作记录）
- 03 浅色 · 变更面板按范围切换（master / 子 Agent worktree）
- 04 浅色 · 协作记录
- 05 交接卡片
- 06 委派卡片
- 07 启动卡片
- 10–16 设置 7 页

## 4. 与画板 / DESIGN 的偏差

设置页只放真正生效的项。下列画板中的项，herdr 当前不支持或 Steer 一期不做，未做成假开关：

| 项 | 原因 |
|---|---|
| 终端回滚行数、光标样式、光标闪烁 | herdr 的 settings.json 没有对应字段 |
| 界面字号（不影响终端） | herdr 只有整体缩放（影响终端）或布局级 ui_font_size |
| 分项系统通知（待确认 / 完成 / 子 Agent 汇报）、通知声音选择 | herdr 自己发通知，只提供提示音总开关（已做） |
| 启动时恢复上次会话 | core 本就保留终端；没有可切换的选项 |
| worktree 会话关闭后清理、合并工具 | 未实现清理；Steer 不做合并 |
| 会话存档保留时长 | 未实现自动删除，目前永久保留 |
| 额度用尽时提示交接 | 未实现（只能靠状态栏额度与 CLI 报错判断，留作后续） |

浅色收件箱角标是红色实底，提交按钮在写了提交说明后才变成实色。这两处按 DESIGN v0.4.0 的令牌和状态规则走，和早期画板不同。

## 5. 已知问题

- Devin 每次启动都询问主题。选「不再询问」会改它的全局配置，所以没选；它在询问时不上报状态，herdr 不把它算作待确认。
- Claude Code 和 Codex 本机走 WorkBuddy，测试当天被限流（429）。Codex 交接这一跳只验证到「收到交接提示并开始工作」，没有拿到模型回复，后半程改用 Antigravity 验证。
- 首次在新目录启动时，各 CLI 会问一次是否信任该目录，这是 CLI 自己的行为。
- 会话名在命令行直接 `steer run` 时取 Agent 名；经启动卡片且填写了任务时取任务名。
- 本机装了 herdr 的 Revive mod，它通过各 CLI 的全局 hook 和 `~/.zshrc` 在新 shell 里恢复会话。为免同一终端恢复两次，`steer run` 给自己的终端打上 Revive 自带的 `revive.auto=off` 标签：这些终端由 Steer 恢复，Revive 里手动恢复仍可用，Revive 的文件不动。`steer resume` 也会给已有 Steer 存档的旧终端补上这个标签。
- 11-29 PinGate 报告「agy 未走代理」：Antigravity CLI 安装器在 `~/.zshrc` 末尾加了 `export PATH="/opt/homebrew/bin:$PATH"`，把 `/opt/homebrew/bin/agy` 排到 PinGate 的 `~/.local/bin/agy` 前面；core 重建后 Revive 在两个没打标签的旧终端里用裸 `agy --conversation` 恢复，绕过了 PinGate。已停掉这两个进程，在那一行后面把 `~/.local/bin` 放回最前（备份 `~/.zshrc.bak-20261129-pingate`）。Steer 自己始终用 `~/.local/bin/agy`，缺失时拒绝启动。
- 本机 oh-my-zsh 的「Would you like to update? [Y/n]」曾挡住新终端里的第一条命令。11-29 经使用者同意，在 `~/.zshrc` 里加了 `zstyle ':omz:update' mode disabled`（备份 `~/.zshrc.bak-20261129-omz`），需要时手动 `omz update`。
- droid 每 60 秒无条件轮询两次：页脚 PR 状态 `gh pr view --json url,number,baseRefName`（gh 再跑 `git remote -v`、`git config --get-regexp`），以及自动化调度器探测暗唤醒的 `pmset -g systemstate`；droid 没有对应设置、参数或环境变量。Steer 启动的 droid 会话（新建、恢复、子 Agent 都走 `steer run`）只给该 droid 进程设置 `PATH=$STEER_HOME/run/droid-bin:$PATH`，目录里两个 0700 的 sh 脚本 `gh`、`pmset` 只按参数完全一致地应答这两条调用（gh 回「no pull requests found」退出 1，pmset 回 Power State 4），其余调用把自己的目录从 PATH 去掉（纯 sh 参数展开，不起额外进程）后原样交给真正的 gh / pmset；没装 gh 时照常报 `gh: command not found`、退出 127。其他 Agent、全局配置都不动。代价：droid 页脚不再显示 PR；droid 里的 Agent 自己执行的命令也继承这个 PATH，若恰好跑完全相同的 `gh pr view --json url,number,baseRefName` 也会得到「无 PR」。开关是 steer.json 的 `agents.droid.quiet_polls`（默认 true，写 false 则不放脚本）；设置页暂无对应行，需要时手改 steer.json。

## 5a. 端到端测试遗留问题与复测修复（2026-11-29）

第一轮全矩阵（CI 46252531914）记录了 5 项失败与 3 项警告（证据 `/var/tmp/steer-dev/e2e-final/`）。后续提交 `9d96b9c`、`64e20f0`、`18bc96c`（CI `46266720548`，Linux 649 / macOS 645 全部通过）已逐项修复并复测：

1. **core 崩溃后自动恢复与子 Agent `holder_lost` 恢复（R07）— 已修复并通过实测**
   - 修复：`src/archive.rs` 在 holder 未就绪（`state != "live"` 或 `pid == null`）时延迟重试不标 `resume_sent`，`hc send` 失败时原子回滚 `resume_sent`/`resume_tries` 并返回 `retry: true`；`end_finished` 对 `reason == "holder_lost"` 且 `in_shell == false` 的子 Agent 查原 `native` 会话 ID 并通过 `hc run --bg ... steer run <agent> --child --resume-id <id>` 重建；`src/window.rs` 在事件后台循环中直接进程内触发自动恢复（不依赖侧栏 `render()`，窗口隐藏或被遮挡时也能恢复，遇瞬态失败按 1s/2s/4s/8s 最多重试 4 次，无空闲轮询）；`steer-sidebar` 非 0 退出也触发重试。
   - 复测（`/var/tmp/steer-dev/e2e/20261129-212522`）：窗口全程在后台静默运行，杀 `steer-dev` holder 后 `t57`（droid）、`t58`（agy，`--conversation` + PinGate）、委派子 Agent（`t5b → t5c`）全部自动恢复，用户主动退出的 `t59` 未被拉起，N01/N02/V01 全绿。
2. **droid 状态栏停在「● 运行中」（S04）— 已定位为上游 CLI 限制，并加兜底**
   - 根因：在 `t52` 上核对时间戳与 `droid v1.23.0` 自身的 `StatusLineService.buildSnapshotKey` 确认，droid 仅在 `{config, sessionId, model, reasoningEffort, cwd, lastTokenUsage, prState}` 变化时才调用 `statusLine.command`；`lastTokenUsage` 在轮次结束前约 240–300 ms 更新，轮次结束后不再变化（也不监听 `--settings`、`SIGWINCH` 不触发重跑）。
   - 处理：Steer 侧栏与会话信息面板已实时读 `herdr-core` 状态显示 `✓ 已完成`；`crates/steer-status` 增加 `droid_transcript_outcome()` 读 `transcript_path` 末尾 ≤4 KB，后续任一次刷新或恢复时自动翻为 `✓ 已完成`。
3. **交接卡片：被信号杀死的程序会让终端整个退出（H03、H05）— 已修复并通过 E2E**
   - `src/window.rs` 的 POSIX 包装命令改为 `trap : INT; "$@"; exec "$0" -li`，被 SIGINT 中断后仍正常 `exec` 回交互 shell；`src/archive.rs` 的 `shell_has_terminal` 增加 `state == "live"` 检查。`H03`、`H05` 复测通过（`/var/tmp/steer-dev/e2e/20261129-203259`）。
4. **agy 会话的信息面板显示「—」（I02）— 已修复并通过 LCU 截图验证**
   - 根因：`steer-info/main.js` 将纯本地文件读取（`status`/`segs`/`rules`）也卡在 `windowActive()` 门控下，窗口未聚焦时切会话不读取，且 `watchFiles` 路径相等比较未兼容 `/var/tmp` ↔ `/private/var/tmp`。
   - 修复：纯本地文件读取放开为仅需 `panelShown("info")`（0 子进程），`git rev-list` 仍受 `windowActive() && panelShown("info")` 门控；LCU 截图确认 `t14` 立即显示 `Gemini 4 Neon · high` / `2% · 21K / 1049K` / `5h 96% · 7d 78%`。
5. **警告项（C09 / X04 / E04）**
   - **C09（已修复）**：`steer-settings/main.js` 监听 `steer.json`/`settings.json`，外部修好 JSON 后实时重载并清除警告横幅、同步规则预览（截图验证通过）。
   - **X04（已修复）**：`steer-changes` 捕获目录 ENOENT 后显示中文「这个文件夹已不存在」并停止轮询（截图验证通过）。
   - **E04（预期内）**：`~/.claude/settings.json`、`~/.claude.json` 为 Claude Code 自身改写，Steer 标记行数不变。
6. **浮层去重与测试脚本 — 已修复**
   - `src/window.rs` 对 `OverlayKind::Dialog` 启用按 `key` 去重并让 `overlay.close` 支持 `id`/`key`/mod 名；启动/交接/委派卡片均加稳定 `key`，不再叠出多张卡片。
   - `scripts/steer-e2e.sh` 修复 `close_overlays`（局部变量与去重）、L04/L09/L10 误判，以及 R07 中 `tq` 退出后等待 `watch_exit` 2 秒确认窗与子 Agent 重建后新地址校验。

## 5b. 视觉精修、工作流优化与多 CLI 架构重构（2026-11-29）

在全量代码与界面审查后，分三批完成视觉、交互与架构收敛（提交 `c99a064`、`02b65be`，CI `46271507005` Linux + macOS 全绿，E2E 回归 `/var/tmp/steer-dev/e2e/20261129-230204` 28 PASS / 0 FAIL）：

1. **视觉边缘清晰度与 UI Kit 统一**：移除 `defaults/layouts/main.json` 中 `work` / `panel` 工作区卡片的 `shadow: "sm"`（消除 8px 缝隙与圆角边缘发虚阴影），微调 `DESIGN.md` `border`/`input` 对比度并同步 `PREVIOUS_STEER_THEMES` 自动迁移；在 `steer-kit` 抽象 `inputBox`（统一 `t.ring` 聚焦框）、`dialogFrame` 与克制语义着色的 5 家 CLI 字母徽章。
2. **去冗余与日常开发动线优化**：设置页从 7 页收束为 4 页（保留 `PAGE_ALIAS` 兼容旧入口）并去除只读占位项；委派卡片去掉无用的 `hc machine ls` 子进程与禁用行；交接卡片改用 `steer history --stats`（不再向磁盘遗留 `preview.md`）；侧栏支持项目分组快捷 `+`、最近目录持久化、选中行与已完成子 Agent 快捷 `×`、收件箱「待确认」单行提示预览；面包屑在侧栏收起时提供鼠标一键展开按钮；会话信息 `…` 菜单支持清理 Steer 管理的 worktree；移除 `steer-sidebar` 中重复的 JS 自动恢复逻辑，统一由 Rust 后台事件循环负责。
3. **多 CLI 分层架构与 `steer-kit` 解耦**：将 `src/steer.rs` 与 `src/archive.rs` 中分散的 5 家 CLI 逻辑统一抽为 `src/steer/adapters/` 下的 `AgentAdapter` trait 与 `ALL` 注册表（新增 `steer agents [--json]` 统一元数据出口，并由单元测试校验与前端 `host.js` 一致）；将 `defaults/steer-kit/` 拆分为纯 UI 层 `ui.js`、宿主/Agent/Git 桥接层 `host.js` 与聚合入口 `kit.js`。

## 6. GitHub Actions

仓库：https://github.com/wuxudongxd/steer（公开，标准 runner 免费）。工作流是 `.github/workflows/steer.yml`，上游的 ci.yml 和 release.yml 不动。

- 每次推送 main、提交 PR 或手动触发（workflow_dispatch，任意分支）时：
  - Linux（ubuntu-22.04）：令牌校验（`bun scripts/steer-tokens.ts --check`）、herdr-app 测试（`--no-fail-fast`，一次跑完报出全部失败）；
  - macOS 15：`scripts/package` 打出 Steer.app 并上传构建产物 `steer-macos-aarch64`；用同一个 release 二进制 `steer check` 全部 steer-* mod（逐个检查，最后列出所有失败的 mod 再判失败）；再跑 `cargo test --release -p herdr-app --no-fail-fast`，复用打包的 release 缓存（gpui 只在 debug assertions 下记录元素位置 `debug_bounds`，靠它点击的 5 个界面测试在 macOS release 下跳过，Linux 照常跑）。
  - mod 只在 macOS 上检查；herdr-shell 的测试两边都不跑（上游已知在 macOS 上失败，见第 1 节）。
- 打 `steer-v*` 标签时，再用仓库自带的 GITHUB_TOKEN 发布 GitHub Release。
- 不需要额外密钥，不设 `HERDR_APP_RELEASE`；所用 action 的固定版本都与上游一致。
- 耗时：首次无缓存约 14 分钟；缓存（`scripts/ci-sources` 保留源码时间戳，键 `steer-v2-*`，只在作业成功时保存）生效后 Linux 约 3 分钟、macOS 约 2 分钟（其中 release 测试约 25 秒）；Cargo.lock 变化后首次的 macOS 约 8 分钟。
- 本地不反复编译：用 `gh run download <run> --name steer-macos-aarch64` 取 CI 打好的 Steer.app，`BIN=…/Steer.app/Contents/MacOS/Steer /var/tmp/steer-dev/relaunch.sh` 装进 SteerDev；只改 JS mod 时直接热拷。
