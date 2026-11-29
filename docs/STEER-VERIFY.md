# Steer 验收记录

2026-11-29，本机 macOS（Apple Silicon）。全部在隔离环境中进行：`HC_SESSION=steer-dev`、`STEER_HOME=/var/tmp/steer-dev/home`，开发包 `/var/tmp/steer-dev/SteerDev.app`。使用者自己的 Herdr 与 core（default 会话）全程未停止、未连接。

## 1. 自动测试

| 范围 | 结果 |
|---|---|
| herdr-app（含 Steer 的 steer / archive / 渲染测试） | 589 通过，0 失败，2 忽略 |
| herdr-app 集成测试（commands / notices / skill / colrv1 / shot_pixels） | 全部通过 |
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

## 5a. 端到端测试遗留问题（2026-11-29，待修）

最终合并构建（CI 46252531914）的全矩阵结果在 `docs/STEER-E2E.md`：64 通过、5 失败、3 警告、24 跳过。使用者决定先记录、之后处理。证据在 `/var/tmp/steer-dev/e2e-final/`。

1. **core 崩溃后不自动恢复（严重，R07）**
   - 现象：core 被杀约 0.6 秒、新 holder 还没起来时，SteerDev 就跑了 `steer resume --auto`。`decide()` 先写 `resume_sent`/`resume_tries` 再 `hc send`（`src/archive.rs` 约 985-993）。send 失败，标记却留下了。新 holder 起来后，由 pid 变化触发的那次恢复命中 `recent("resume_sent")`，被跳过（约 967 行）。现在没有轮询，之后再也不会重试。
   - 子 Agent：委派出去的子 Agent 状态变成 `finished (holder_lost)`，没有被 core 重跑。
   - 手动再跑一次 `steer resume` 结果正确：6 个会话按原 id 回到原对话，退出过的 Agent 没有被拉起，没有重复行，Revive 也没有再恢复一次。
   - 建议：send 失败时撤回标记；或者等新 core 能响应后再恢复。子 Agent 不被重跑的原因（`keep:false` 终端在 holder 丢失后的行为）要单独查。
2. **droid 状态栏停在「● 运行中」（S04）**：一轮结束后 droid 不再调用状态栏命令，app 写好的 done 状态显示不出来。agy 正常。
3. **交接卡片：被信号杀死的程序会让终端整个退出（H03、H05）**
   - 包装命令 `zsh -lic '"$@"; exec "$0" -li'` 遇到程序被 SIGINT 杀死时，会跳过 `exec`。
   - `shell_has_terminal` 不检查 `state=="finished"`（`src/archive.rs` 约 836-841），于是交接仍往已经结束的终端发送。
   - 真实的 droid → agy 交接（H07）通过；这个问题只在用 sleep 冒充 CLI 时出现。
4. **agy 会话的信息面板：模型、上下文、额度一直显示「—」（I02）**：status 文件里有值，droid 会话正常，根因未查明。
5. **警告**
   - C09：设置页开着时，steer.json 修好也不会重读。
   - X04：会话目录被删后，变更面板直接显示英文原始报错 `herdr.exec: cannot run git…`。
   - E04：`~/.claude/settings.json`、`~/.claude.json` 被 Claude Code 自己改写过，与 Steer 有关的行数不变。
6. **测试脚本本身的问题**
   - `scripts/steer-e2e.sh` 的 `close_overlays` 用 mod 名当 id，关不掉浮层，还会覆盖循环变量 `$i`。
   - L04、L09、L10 是误判。
   - 多张启动卡片叠在一起时，会同时收到同一个「开始」命令，这一点可能是产品问题。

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
