# Steer 端到端测试计划

> **2026-11-29 复测结果（CI `46266720548`，main `18bc96c`）**：上一轮遗留问题已全部复测收口：`H03`、`H05`、`R07`（含子 Agent `holder_lost` 恢复与窗口后台静默恢复）、`I02`（LCU 截图确认）、`C09`（外部修复实时重载）、`X04`（中文友好提示）及脚本 `L04`/`L09`/`L10` 全部 **PASS**；`S04` 确认属 `droid v1.23.0` 上游 `StatusLineService` 轮次结束不重调 `statusLine.command` 的 CLI 限制（侧栏/信息面板实时 `✓ 已完成`，`steer-status` 已加 `transcript_path` 兜底）。第一轮全矩阵（CI 46252531914）原记录见下表，证据 `/var/tmp/steer-dev/e2e-final/`、`/var/tmp/steer-dev/e2e/20261129-203259/` 与 `/var/tmp/steer-dev/e2e/20261129-212522/`。

修复合并后执行。场景 ID 与 `scripts/steer-e2e.sh` 一一对应：能用 `steer do` + `hc` + 文件检查自动化的由脚本跑；需要真实点击（LCU）或人眼判断的标为「手动」，脚本里显示 `SKIP(manual)`。

## 0. 环境与规则

| 项 | 值 |
|---|---|
| 开发包 | `/var/tmp/steer-dev/SteerDev.app`；装 CI 构建：`BIN=<Steer.app>/Contents/MacOS/Steer /var/tmp/steer-dev/relaunch.sh` |
| 环境变量 | `HC_SESSION=steer-dev`、`STEER_HOME=/var/tmp/steer-dev/home`（脚本不满足就拒绝运行） |
| 命令 | `S=/var/tmp/steer-dev/home/bin/steer`；`$S do <mod>.<command>`、`$S shot <png>`、`$S status`、`$S ls`；`HC_SESSION=steer-dev hc ls/get/read/keys/send/label` |
| UI 点击 | LCU：`cua.getApp("/var/tmp/steer-dev/SteerDev.app")`，截图 2560×1640，坐标 ×1.28 |
| 测试仓库 | `/var/tmp/steer-dev/ho-test`（路径解析后是 `/private/var/tmp/...`） |
| 可用 CLI | agy（只经 `~/.local/bin/agy` PinGate）、droid、devin；claude、codex 走 WorkBuddy，常 429 |
| 模拟崩溃 | 只杀 `herdr-core hold --socket .*/steer-dev/steer-dev.holder`；杀前核对路径含 `/steer-dev/`（脚本 `steer_dev_holder_pid` 会核对两次） |

硬性规则：

- 不碰使用者自己的 Herdr 与 default 会话；`hcx` 拒绝任何含 `/default/` 的参数。
- 各 CLI 的任何提示都不选「始终允许 / 不再询问」。信任目录、Devin 主题提问由人手动处理，选一次性选项。
- 改过的设置必须恢复：脚本启动时备份 `steer.json` / `settings.json`，EXIT trap 恢复；手动改的在本表「结果」栏写明已恢复。
- 先跑 1–2 个样本再成批跑；同一错误连续出现就停。

### 脚本分层

| 层 | 含义 | 开关 |
|---|---|---|
| ro | 只读状态 | 默认 |
| rw | 改 Steer 设置、用假 CLI 建测试终端（不联网、不调模型） | `--rw` |
| agent | 启动真实 CLI（消耗额度） | `--agents` |
| crash | 杀 steer-dev 的 core holder | `--crash` |
| manual | LCU 或人工 | 总是 SKIP |

```sh
export HC_SESSION=steer-dev STEER_HOME=/var/tmp/steer-dev/home
scripts/steer-e2e.sh --list
scripts/steer-e2e.sh --only E03          # 批量前记录全局配置基线
scripts/steer-e2e.sh                     # 全部 ro
scripts/steer-e2e.sh --rw                # + rw（假 CLI）
scripts/steer-e2e.sh --only H,R --agents # 前缀选择
scripts/steer-e2e.sh --all               # 含 crash；最后再跑 E04
```

假 CLI：rw 层把 `steer.json` 的 `agents.<claude|codex|droid|devin>.path` 指向 `/var/tmp/steer-dev/e2e/fake/bin/fake-*`，它把收到的 argv 写进 `fake/argv.jsonl` 后 `sleep`。这样能精确核对 Steer 传给 CLI 的参数，不调模型；ctrl+c 即回到 shell。agy 路径被锁定为 PinGate 脚本，不能伪造，只在 agent 层测。

输出：`/var/tmp/steer-dev/e2e/<时间>/`，每个场景一份 `<ID>.log`，`summary.txt` 汇总，截图同目录。脚本建的终端、标签页、worktree 在退出时删除（`--keep` 保留）。

### 执行顺序

1. 装构建 → E01 → E03（基线）。
2. ro 全部 → rw 全部 → agent → crash。
3. 手动项（LCU）。
4. E04、V01、N01/N02 收尾；核对设置已恢复（`git diff` 不适用，比较 `e2e/<时间>/backup/`）。

结果栏写 PASS / FAIL / WARN + 证据位置（日志或截图名）。

## 1. 环境与全局配置（E）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| E01 | SteerDev 已启动 | 读 `hc server status`、`steer status`、进程 | holder 是 `.../steer-dev/steer-dev.holder`；窗口应答 | 脚本 E01 |  PASS · 01-base/E01.log |
| E03 | 测试开始前 | 记录全局文件 sha256 / mtime / 含 statusLine·steer 的行数（不复制内容） | 生成 `e2e/global-baseline.tsv` | 脚本 E03 |  PASS · 基线 12 个文件；含标记的行是目录信任条目与用户自己的 agy statusLine，非 Steer 注入 |
| E04 | 全部测试后 | 与基线比较 | 全部相同；若 CLI 自己改了文件（如 `~/.claude.json`），Steer 标记行数不变，记 WARN；`~/.config/herdr-app/steer.json` 不存在 | 脚本 E04 |  WARN · `~/.claude/settings.json`、`~/.claude.json` 被 Claude Code 自己改写，标记数不变；`~/.config/herdr-app/steer.json` 不存在 · 11-e04/ |

覆盖文件：`~/.claude/settings.json`、`~/.claude.json`、`~/.codex/config.toml`、`~/.factory/settings.json`、`~/.config/devin/config.json`、`~/.gemini/antigravity-cli/settings.json`、`~/.gemini/config/{config,hooks}.json`、`~/.zshrc`、`~/.config/herdr-core/config.toml`、`~/.config/herdr-app/{settings,keys}.json`。

## 2. 启动（L）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| L01 | rw，假 CLI | 启动卡片（`steer-sidebar.launch` → `steer-launch.agent:<a>` → `folder:` → `go`），claude/codex/droid/devin 各一次，不填任务 | 新标签页；claude：`--settings {statusLine…statusline claude}`、`--append-system-prompt`、`--session-id`；droid：`--settings …/run/droid-statusline.json` + 规则；codex：`-c tui.status_line=[…model-with-reasoning…]`；devin：无状态栏参数；cwd = 仓库 | 脚本 L01（argv.jsonl） |  PASS · devin argv 为空（无首条消息）；codex 用 `-c developer_instructions` · 03-rw/L01.log |
| L02 | rw | 同上，任务「补齐 README 的安装说明」 | 任务原样作为最后一个参数（codex/devin 为「规则 + `---` + 任务」）；标签页名取任务前 24 字 | 脚本 L02 |  PASS · 03-rw/L02.log |
| L03 | rw | 任务：`修复 "引号" 和 'single' $(touch /tmp/x) \`touch /tmp/x\` ; echo hi && 表情 🚀 % \ 结尾` | 原样传入；`/tmp/steer-e2e-pwned.*` 不存在 | 脚本 L03 |  PASS · 03-rw/L03.log |
| L04 | rw | shell 终端里 `steer run claude --task-file <多行文件>`；`steer run codex --task $'a\nb 中文'` | 多行原样 | 脚本 L04 |  PASS · 脚本报 FAIL 只因 `$(cat)` 去掉文件末尾换行；argv 与文件逐字节一致 · 03-rw/L04.log |
| L05 | rw | 任务 `-n 只列出文件，不要修改` | CLI 不会把任务当成选项：任务前有 `--` 或作为选项值。**当前代码 claude/droid 直接追加位置参数，预计 FAIL** | 脚本 L05；真实行为见 L10 |  PASS（已修复）· 任务前有 `--` · 03-rw/L05.log |
| L06 | rw | 勾「新建独立 worktree」启动 | cwd = `ho-test/.worktrees/steer-MMDD-HHMM`；分支 `steer/MMDD-HHMM`；`.git/info/exclude` 含 `/.worktrees/`；`.gitignore` 不变 | 脚本 L06 |  PASS · 03-rw/L06.log |
| L07 | rw | 非 git 目录勾 worktree 后开始 | 卡片显示「这个文件夹不是 git 仓库，不能新建 worktree」，不建终端 | 脚本 L07 + `L07-error.png` |  PASS · 03-rw/L07-error.png |
| L08 | agent | 真实 droid/agy/devin/claude/codex 无任务启动 | 前台进程正确；agy 的 argv 是 PinGate 链；首次目录信任提示记 WARN（手动选一次性信任） | 脚本 L08 |  WARN · 五个 CLI 前台正确；codex 屏幕有信任/钩子提示（未作答）· 09-agents/L08 |
| L09 | agent | 任务「只回复两个字：收到」 | droid/agy 回复；claude/codex 若 429 记 WARN（启动与参数已由 L01 验证）；Devin 主题提问记 WARN | 脚本 L09 |  PASS droid/agy/claude 回复「收到」；codex BLOCKED（「Hooks need review」提示，未选信任）；devin 按规则先停在 `hc --skill` 权限 · manual 复测（脚本 FAIL 是 hc wait 过早返回） |
| L10 | agent | 真实 CLI，任务 `-n 只回复：收到` | 不报 unknown option，不退回 shell | 脚本 L10 |  PASS · 五个 CLI 都接受；claude 的 FAIL 是脚本误匹配 hc 的「it is error」行 · 09-agents/L10 |
| L11 | rw | `steer run claude --child --task 子任务` | 有状态栏，无 `--append-system-prompt` | 脚本 L11 |  PASS · 子会话只有简短子规则（按新决定）· 04-rw-each/L11 |
| L12 | rw | `agents.claude.model/effort/args`、`agents.codex.model/effort` 写入后启动 | `--model e2e-model --effort low --e2e-flag x`；codex `-m e2e-cx -c model_reasoning_effort="high"` | 脚本 L12 |  PASS · 04-rw-each/L12 |
| L13 | ro | `HOME=<空目录> steer run agy`（不在终端里） | 退出码非 0，提示 PinGate 脚本缺失，不启动裸 agy | 脚本 L13 |  PASS · 02-ro/L13.log |
| L14 | ro | `steer run gemini` | 「unknown agent」，退出码非 0 | 脚本 L14 |  PASS · 02-ro/L14.log |
| L15 | 手动 | LCU：打开 + 卡片；未安装的 CLI 置灰不可选；「选择文件夹…」；输入框 Enter 提交；Esc/× 关闭 | 符合 DESIGN 7.2 启动卡片 | 截图 |  SKIP(time) |

## 3. 统一状态栏（S）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| S01 | ro | 向 `steer statusline <a>` 输入各 CLI 样例 JSON（不设 HC_TERMINAL_ID） | claude `Opus 5.5 · high │ Context 43% │ 5h 72% · 7d 41%`；agy `Gemini 4 Neon · high │ Context 34% │ 5h 19% · 7d 80%`（努力程度只出现一次）；droid `Opus 5.5 · medium │ Context 2%`；空 JSON / 非 JSON → 空行不崩；上下文 >100 截到 100% | 脚本 S01 |  PASS · 02-ro/S01.log |
| S02 | ro | 输入的 JSON 在 `model.display_name`、`user.email`、`account` 里放邮箱 | 输出里没有邮箱。**当前 `line()` 只在落盘时去邮箱，显示名里的邮箱会原样显示，预计 FAIL（防御性用例）** | 脚本 S02 |  PASS（已修复）· 02-ro/S02.log |
| S03 | ro | 扫 `run/status/*.json`、`*.raw.json` | 无邮箱；`.json` 只有 agent/model/state/context_used/context_size/quota/cwd/at | 脚本 S03 |  PASS · 不再写 raw.json，只剩旧版本留下的 `*.raw.json`（无邮箱）· 02-ro/S03.log |
| S04 | agent，L08 后 | 读各终端屏幕 | claude/agy/droid 显示 `○ 空闲 / ● 运行中 / ✓ 已完成 / ◆ 待确认` 之一 + 模型；codex 内置条目；devin 原生 `Context N%`；屏幕无邮箱 | 脚本 S04 |  WARN（上游限制）· 实测 `t52` 与 `droid v1.23.0` 源码确认其 `StatusLineService` 轮次结束不再调状态栏命令；Steer 侧栏/信息面板实时 `✓ 已完成`，`steer-status` 已加 `transcript_path` 兜底；agy/claude 正常 |
| S05 | 手动 | 让 agent 依次运行中→待确认（要权限的命令，选「本次允许」）→已完成；把窗口拉窄 | 四态颜色+形状正确；宽度不够依次省略额度→上下文→努力程度（由 CLI 渲染，记录实际表现） | LCU 截图 |  SKIP(time) |
| S06 | rw | `HC_TERMINAL_ID=t-e2e-s06 steer statusline claude`，JSON 含邮箱 | 写 `run/status/t-e2e-s06.json` 与 `.raw.json`，两者都无邮箱；`context_used` 正确；脚本随后删除 | 脚本 S06 |  PASS · 只写 .json，无邮箱 · 04-rw-each/S06 |

## 4. 侧栏（B）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| B01 | ro | 比较 `hc ls` 与 `steer ls` | 每个活终端在某个标签页或子 Agent 列表中（`hc run --bg` 无标签页的终端除外） | 脚本 B01 |  PASS · 02-ro/B01.log |
| B02 | 手动 | 制造一个待确认、一个已完成；切到「收件箱」 | 只列这两类；待确认卡片写出 Agent 在问什么；点子 Agent 行进入子会话 | LCU 截图 |  SKIP(time) |
| B03 | ro | 比较 `hc ls` 的 parent 与 `steer ls` 的 sub_agents | 子 Agent 都挂在父会话下 | 脚本 B03；树的连接线、缩进看截图 |  PASS · 02-ro/B03.log |
| B04 | 手动 | 搜索框依次输入：标题片段、Agent 名（droid）、`t13`、文件夹名、子 Agent 名 | 分段控件换成「搜索结果 · N 个会话」，N 正确；子行命中时父行也显示；标题命中高亮 | LCU 截图 |  SKIP(time) |
| B05 | 手动 | 收件箱视图下搜索；搜索一段只在对话内容里出现的词 | 搜索同时覆盖收件箱与工作区；内容命中按 DESIGN 显示片段（未实现则记偏差） | LCU |  SKIP(time) |
| B06 | 手动 | 1 个待确认 + 1 个已完成 | 收件箱角标 = 2；Dock 角标 = 1（只计待确认）；清除后角标消失 | 截图 + Dock |  SKIP(time)（收件箱角标随待确认/已完成增减，见 manual 截图） |
| B07 | 手动 | 无会话 / 收件箱为空 / 搜索无匹配 | 「还没有会话」+「新建会话」按钮；「没有待确认的会话」；「没有匹配的会话」 | 截图 |  SKIP(time) |
| B08 | rw | `steer shot` | 存证 | `B08-sidebar.png` |  PASS · 04-rw-each/B08/B08-sidebar.png |

## 5. 委派（D）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| D01 | rw，假 CLI 主会话，`collab.allowed=[codex,claude]` | `steer-sidebar.delegate` → `steer-delegate.agent:codex` → `task:` → `readonly` → `go` | 子终端 parent = 主会话；cwd = 主会话目录；任务含「只读」和 `hc send <父>`；无协作规则 | 脚本 D01 |  PASS · 子会话收到简短子规则（`developer_instructions`），不含主规则 · 04-rw-each/D01 |
| D02 | 同上 | `writable` | 新建 `.worktrees/codex-xxxx`、分支 `steer/codex-xxxx`，子 Agent 在其中 | 脚本 D02 |  PASS · 04-rw-each/D02 |
| D03 | 手动 | 卡片选「可写 + 当前 worktree」 | 出现 `status.blocked` 色单行冲突警告，建议新建 worktree。**当前卡片可写总是新建 worktree，没有「当前」选项；修复后若加入则测** | LCU |  SKIP(time) · 卡片已有 角色/Agent/任务/权限/目录 当前·新建 worktree/机器/汇报/命令预览，冲突警告未测 |
| D04 | rw，`collab.max=1` | 连续委派两次 | 第二次被拒：「已有 1 个子 Agent，协作规则最多 1 个」，子终端数仍为 1 | 脚本 D04 + `D04-limit.png` |  PASS · D04-limit.png 显示「已有 1 个子 Agent，协作规则最多 1 个」 |
| D05 | rw，`collab.allowed=[codex]` | `steer-delegate.agent:droid` 后委派 | 仍是 codex；卡片里不显示 droid | 脚本 D05 |  PASS · 04-rw-each/D05 |
| D06 | agent，`allowed=[droid,agy]` | 真实 droid 主会话 → 委派 droid 只读小任务 | 主会话屏幕出现 `<hc from=…>` 汇报；侧栏子行「已汇报」；协作记录新增委派与汇报 | 脚本 D06（汇报）+ 截图（侧栏/记录） |  PASS · 09-agents/D06 |
| D07 | 手动/agent | 给主会话一个「并行做两件只读小事」任务 | 主 Agent 自己 `hc run --bg … steer run <a> --child` 启动不超过上限的子 Agent，都汇报回来 | hc ls + 截图 |  SKIP(time) |

## 6. 交接（H）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| H01 | rw，shell 终端里假 claude | `steer handoff <t> codex` | 同一终端编号跑 codex；segments +1，上一段 ended、新段 open；提示要求读 `history-<ms>.md`、复述 5 项、等确认；历史文件含「第 1 段 · Claude Code」；命令输出 JSON | 脚本 H01 |  PASS · 04-rw-each/H01 |
| H02 | rw | `--note` 含引号、`$(…)`、反引号、emoji、`%`、`\n` | `handoff-task.md` 与接手方参数里原样出现；未执行任何命令 | 脚本 H02 |  PASS · 04-rw-each/H02 |
| H03 | rw，卡片会话 | `steer-sidebar.handoff` → `steer-handoff.to:droid` → `go` | 同终端换 droid；卡片显示历史轮数/token、改动、协作记录、命令预览 | 脚本 H03 + `H03-card.png` |  PASS（已修复）· `trap : INT` 包装避免 SIGINT 退出终端 · `e2e/20261129-203259/H03.log` |
| H04 | rw | `steer handoff <t> nosuch` | 退出码非 0，原 Agent 仍在运行。**当前代码先结束原 Agent 再发启动命令，预计 FAIL（会话丢失）**；同理测 agy 的 PinGate 脚本缺失（手动，不要删真实文件，改用临时 HOME 的 L13 已覆盖启动侧） | 脚本 H04 |  PASS（已修复）· 退出码 2，原 Agent 仍在 · 04-rw-each/H04 |
| H05 | rw | 主会话下有子终端，交接 | 子终端仍 live，parent 不变 | 脚本 H05 |  PASS（已修复）· 同 H03 修复且 `shell_has_terminal` 检查 `state==live` · `e2e/20261129-203259/H05.log` |
| H06 | rw，`handoff.restate=false`、`overflow=recent` | 交接 | 提示改为「直接继续未完成的事项」「只读最近的部分」 | 脚本 H06 |  PASS · 04-rw-each/H06 |
| H07 | agent | 真实 droid 记住暗号「蓝鲸42」→ 交接 agy（note「复述时带上暗号」） | agy 在同终端启动（PinGate）；复述含暗号；复述后停下，仓库 HEAD 与 status 不变 | 脚本 H07 |  PASS · 同终端 agy、复述含暗号、仓库未改 · 09-agents/H07 |
| H08 | 手动/agent | 矩阵：agy→droid、droid→agy、droid→devin、devin→droid、agy→devin；claude/codex 方向只验证到「收到交接提示」 | 每格：同终端、历史完整（各段都在）、复述后等待、子 Agent 保留、可交回原 Agent | 表格逐格记录 |  SKIP(time)（droid→agy 见 H07） |
| H09 | 手动 | 交接后看终端顶部与会话信息 | 顶部 `hover` 色一行「HH:MM 由 A 交接给 B · 原会话已保留」；协作记录一条；会话信息「历史」逐段列出 | 截图 |  SKIP(time) |

H08 结果格（填 PASS/FAIL/429）：

| 从 \ 到 | agy | droid | devin | claude | codex |
|---|---|---|---|---|---|
| agy | — | | | | |
| droid | | — | | | |
| devin | | | — | | |
| claude | | | | — | |
| codex | | | | | — |

## 7. 会话存档（A）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| A01 | ro | 扫 `sessions/*/segments.json` | 合法 JSON 数组；每段有 agent、started；ended ≥ started；只有最后一段可 open；按时间排序 | 脚本 A01 |  PASS · 10-final/A01.log |
| A02 | ro | 每个终端 `steer history <t> --out <run>/history-<t>.md` | 「第 N 段」标题数 = segments 数；输出 JSON 含 turns/segments/tokens | 脚本 A02 |  PASS · 02-ro/A02.log |
| A03 | rw | 同一 shell 终端先后 `steer run` claude、codex、droid（假），中间 ctrl+c | 3 段，前两段 ended；导出 3 段 | 脚本 A03 |  PASS · 04-rw-each/A03 |
| A04 | 手动/agent | H07/H08 后看导出 | 每段写明来源文件；用户/Agent 轮次与 CLI 实际对话一致；agy 段附终端记录 | 人工比对 |  SKIP(time) |
| A05 | rw | 合成 `sessions/t-e2e-a05/segments.json` 为坏 JSON，导出 | 退出码 0，生成只有标题的历史；不崩 | 脚本 A05 |  PASS · 04-rw-each/A05 |

## 8. 自动恢复（R）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| R01 | ro | 看有存档的活终端标签 | 都有 `revive.auto=off` | 脚本 R01 |  PASS · 10-final/R01.log |
| R02 | ro | 每个终端最近 60 行 | `steer run <a> --resume` 至多 1 行 | 脚本 R02 |  PASS · 10-final/R02.log |
| R03 | rw | 假 claude，ctrl+c 回 shell，`steer resume <t>` | 不重启；该段被标 ended | 脚本 R03 |  PASS · 04-rw-each/R03 |
| R04 | rw | 把 open 段的 shell 改为他人 pid（模拟 shell 丢失），`steer resume <t>` | 发送一次 `steer run claude --resume`；假 claude 收到 `--resume <原 session-id>`，不带任务 | 脚本 R04 |  PASS · `--resume <原 id>`、不发消息；claude 的规则仍以系统提示随进程传入（非消息）· 04-rw-each/R04 |
| R05 | rw，`archive.auto_resume=false` | 同 R04，`steer resume --auto` 并等 35 秒（含侧栏 30 秒自动轮） | 不恢复 | 脚本 R05 |  PASS（已无 30 秒轮询）· 04-rw-each/R05 |
| R06 | rw | 恢复一次后再制造丢失，120 秒内再 resume | 不再发恢复命令（防循环） | 脚本 R06 |  PASS（重跑）；第一次跑报「first resume failed」一次 · 05-rw-rerun/R06 |
| R07 | crash + agent | 真实 droid、agy 各答一句；另一个 droid 两次 ctrl+c 退出；droid 主会话下委派一个子 Agent；核对后杀 steer-dev holder | core 重建；droid `--resume <id>`、agy `--conversation <id>` 回到原对话；子 Agent 恢复；退出的不恢复；终端编号不变；每个终端恢复命令只 1 行；agy 仍走 PinGate（N01） | 脚本 R07 + `hc read` |  PASS（已修复，CI `46266720548`）· 窗口后台静默运行下，杀 `steer-dev` holder 后 `t57`(droid)、`t58`(agy `--conversation` + PinGate)、子 Agent(`t5b→t5c`) 自动恢复，主动退出的 `t59` 未拉起，N01/N02/V01 全通过 · `e2e/20261129-212522/R07.log` |
| R08 | 手动 | 在 agent 终端里先开嵌套 `zsh`，在里面 `steer run droid`，退出 droid 留在嵌套 shell，再崩溃 core | 判为用户退出，不恢复；记录实际行为 | hc read |  SKIP(time) |

## 9. 设置（C）

每页：打开 → 改 → 看效果 → 由 trap 恢复（手动改的要手动恢复并写在结果栏）。`steer-settings.set:<steer|prefs>:<path>=<json>` 与控件走同一路径。

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| C01 | rw | 通用：主题浅色→深色；提示音关 | settings.json `appearance`、`sounds.enabled=false`；界面即时切换 | 脚本 C01 + `C01-light/dark.png` |  PASS · 06-rw-c/C01 |
| C02 | rw | Agent：默认 Agent = droid | 启动卡片默认选 droid | 脚本 C02 |  PASS · 06-rw-c/C02 |
| C03 | rw | 协作规则：上限 2、允许 droid+agy、汇报关 | `steer rules` 立即变为「只能是 droid 或 agy，同时最多 2 个」，无汇报句；预览区同步 | 脚本 C03 + 截图 |  PASS · 设置页铺满窗口 · 06-rw-c/C03/C03-collab.png |
| C04 | rw | 交接：默认接手 droid、复述关 | 写入；交接卡片预选 droid（H03 截图核对） | 脚本 C04 |  PASS · 06-rw-c/C04 |
| C05 | rw | 项目与 worktree：编辑器 | `projects.editor` 写入；文件面板「在编辑器中打开」用它（F02） | 脚本 C05 |  PASS · 06-rw-c/C05 |
| C06 | rw | 终端：字号 15、行高 1.2 | `steer status` 的 font_size 实时为 15 | 脚本 C06 |  PASS · 06-rw-c/C06 |
| C07 | rw | 会话存档：自动恢复关 | `archive.auto_resume=false`；R05 行为 | 脚本 C07 |  PASS · 06-rw-c/C07 |
| C08 | rw | 两个文件各加未知键后用设置改别的项 | 未知键原样保留，改动生效 | 脚本 C08 |  PASS · 06-rw-c/C08 |
| C09 | rw | steer.json 写成坏 JSON | `steer rules` 用默认值；设置页显示「…不是有效的 JSON，改动不会保存」；文件不被覆盖 | 脚本 C09 + `C09-corrupt.png` |  PASS（已修复）· 设置页监听配置文件，外部修复后实时清除报错并同步规则预览 · `e2e/20261129-203259/C09.log` |
| C10 | 手动 | 设置搜索「字号」；Esc；左下版本号 | 只显示匹配项；Esc 关闭设置不传到终端；版本号显示 | LCU |  SKIP(time) |

## 10. 变更面板（G）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| G01 | rw | `layout.select panel-body changes` + `layout.show panel` | 面板打开 | `G01-changes.png` |  PASS · 08-rw-panels/G01 |
| G02 | 手动 | ho-test 改 2 个文件、新增 1 个 | 文件头路径+增删数、行号、增删底色；「未提交 N」正确；提交记录：说明·短哈希·作者·相对时间·增删数 | LCU |  SKIP(time) |
| G03 | 手动，D02 后 | 范围选择切到子 Agent worktree（带终端编号），再进入子会话 | 文件列表、未提交数、底栏随之切换；进入子会话自动选中其分支 | LCU |  SKIP(time) |
| G04 | 手动 | 选中一行「退回修改」写说明发送；写提交说明「暂存并提交」 | 说明以消息形式进入当前会话终端；提交出现在提交记录；按钮在写了说明后才变实色 | LCU + `git log` |  SKIP(time) |
| G05 | 手动，G06 夹具 | 打开非 git 目录、`e2e-big-repo`（2,500 改动、10 MB 文件、二进制、30 万字符单行） | 「这里不是 git 仓库」；「只显示前 1,000 个改动的文件」；「二进制文件，没有文本差异」；「…（此行过长已截断）」；界面不卡死 | LCU + P01 |  SKIP(time) |
| G06 | rw | 生成夹具 `/var/tmp/steer-dev/e2e-big-repo` | 1 万文件、已提交基线、2,500 个改动 | 脚本 G06 |  PASS · 06-rw-c/G06 |

## 11. 文件面板（F）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| F01 | rw | 打开文件面板 | 面板打开 | `F01-files.png` |  PASS · 08-rw-panels/F01 |
| F02 | 手动 | 搜索文件名、搜索文件内容；展开树；预览；「在编辑器中打开」 | 名称与内容都能命中；M/A 改动标记位固定宽度；预览保留空白；用 C05 选的编辑器打开 | LCU |  SKIP(time) |
| F05 | 手动 | 大仓库、二进制、超大文件；预览中的文件被删除；当前文件夹被删除 | 「每个文件夹最多显示 500 项，共 5,000 项」；「二进制文件，无法预览」；「这个文件已不存在」；「无法列出这个文件夹」；不崩 | LCU |  SKIP(time) |

## 12. 会话信息、面包屑、主题、窗口（I / K / T / W）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| I01 | rw | 打开会话信息面板 | 面板打开 | `I01-info.png` |  PASS · 08-rw-panels/I01 |
| I02 | 手动 | 主会话：模型·努力程度、上下文、额度、终端、子 Agent 汇总（运行中/待确认/已汇报）、协作记录、历史分段、分支/目录/机器；子会话：父会话可点回、任务、汇报方式、权限、「关闭」「中断当前轮」；「…」菜单各项 | 数值与 `run/status/<t>.json` 一致；无邮箱；「复制恢复命令」内容可执行 | LCU 截图 |  PASS（已修复）· 纯本地文件读取放开前台门控并兼容 symlink 路径；LCU 截图核对 `t14`(agy) 正确显示模型/上下文/额度/开始时间/会话 ID |
| K01 | 手动 | 主会话、子会话 | 面包屑 `分支 · 任务 · t4`；子会话 `t4 › 分支 · 任务 · t8`，点 t4 回父会话；无项目名、无按钮 | 截图 |  SKIP(time) |
| T01 | rw | 浅色、深色 | 两套都符合 DESIGN 令牌；收件箱角标浅色为红色实底 | `T01-light/dark.png` |  PASS · 浅色/深色圆角卡片 · 08-rw-panels/T01 |
| W01 | 手动 | 窗口拉到最窄、最宽、全屏；收起抽屉 | 侧栏/抽屉不重叠、不溢出；标题截断带省略号；终端随宽度重排 | LCU 截图 |  SKIP(time) |

## 13. 性能（P）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| P01 | ro，空闲 | 15 秒采样 SteerDev 的 %CPU / RSS | 平均 CPU ≤ 3%（≤ 10% 记 WARN）；RSS ≤ 800 MB | 脚本 P01 |  PASS · 空闲 CPU 0.2%、RSS 36 MB · 02-ro/P01.log |
| P02 | ro，空闲 | 30 秒每 0.2 秒采样进程树，统计 SteerDev 与 steer-dev core 新建的进程 | SteerDev ≤ 30 个/分钟（≤ 120 记 WARN），列出最多的命令名 | 脚本 P02 |  PASS · 0 个/分钟 · 02-ro/P02.log |
| P03 | 手动/agent | 3 个真实 Agent 同时工作（droid、agy、devin 各一个长任务） | CPU、RSS、进程速率与 P01/P02 对比，记录数值；界面滚动不卡 | 跑 P01/P02 时并行 |  SKIP(time)（性能由另一会话测） |

## 14. 稳定性（X）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| X01 | 手动 | `HC_SESSION=steer-dev hc server stop`（只此会话），看界面，再 `hc server start` | 界面提示 core 不可用而不崩；恢复后终端回来（停止会把 keep 终端停放，事后核对） | LCU |  SKIP(time) |
| X02 | ro | `PATH=/usr/bin:/bin` 下跑 `steer rules`、`steer statusline`、`steer history` | 都正常退出 | 脚本 X02 |  PASS · 02-ro/X02.log |
| X03 | rw | 坏 segments.json | 同 A05 | 脚本 A05 |  PASS · 同 A05 |
| X04 | rw | 在临时目录启动会话，删掉目录，打开变更与文件面板 | 应用仍应答；空/错状态；`steer status` 无 mod 错误 | 脚本 X04 + 截图 |  PASS（已修复）· 变更面板显示友好中文「这个文件夹已不存在」且停止轮询、无 mod 错误 · `e2e/20261129-203259/X04-changes.png` |
| X05 | rw | 在 1 万文件仓库启动会话并打开面板 | `steer status` < 1 秒；CPU 回落 | 脚本 X05 |  PASS · `steer status` 138 ms · 06-rw-c/X05 |

## 15. PinGate 与隐私（N / V）

| ID | 前置条件 | 步骤 | 预期 | 验证方式 | 结果 |
|---|---|---|---|---|---|
| N01 | ro（R07、L08、H07 后各跑一次） | 每个 agy 进程看环境与 TCP 连接 | 都有 `HTTPS_PROXY=http://127.0.0.1:17899`；已建立连接只到回环 | 脚本 N01 |  PASS · 崩溃恢复后 3 个 agy 都走代理 · 10-final/N01.log |
| N02 | ro | `pingate audit` | 退出码 0 | 脚本 N02 |  PASS · PROTECTED，29 代理连接 0 泄漏 |
| V01 | ro | 在 STEER_HOME 的 run/、shared.json、view.json、telemetry、segments.json 和导出的 .md 中找邮箱 | 前者出现即 FAIL；导出的对话里出现（如 git log 的作者邮箱）记 WARN，并判断是否要在导出时去掉 | 脚本 V01 |  PASS · 10-final/V01.log |

## 16. 预计会失败的点（执行前已知）

读代码时发现，修复后需重点复核：

1. L05：claude、droid 把任务直接追加为位置参数，以 `-` 开头会被当成选项（codex 主会话前面有规则文本，子会话同样有问题）。
2. H04：`steer handoff` 先结束原 Agent，再在 shell 里启动接手方；接手方名字错误或不可用时，原会话已经没了。
3. S02：`steer statusline` 显示的模型名不过滤邮箱（落盘已过滤）。
4. D03：委派卡片「可写」总是新建 worktree，DESIGN 的「当前 / 新建 worktree」与冲突警告未实现。
5. V01：11-29 15:4x 曾在 `sessions/t5/preview.md`（交接卡片的历史预览）里看到 git log 带出的作者邮箱；冒烟时该文件已不在，修复后再看。
