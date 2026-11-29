<div align="center">

<img src="assets/icons/steer/steer-icon.svg" width="112" height="112" alt="Steer 图标">

# Steer

**把多个编程 Agent CLI 放进同一个桌面工作台：一处看状态、委派、交接、审改动。**

简体中文 · [English](README.en.md)

[![CI](https://img.shields.io/github/actions/workflow/status/wuxudongxd/steer/steer.yml?branch=main&label=CI)](https://github.com/wuxudongxd/steer/actions/workflows/steer.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-macOS%20(Apple%20Silicon)-lightgrey)](#安装)
[![Release](https://img.shields.io/github/v/release/wuxudongxd/steer?include_prereleases&label=release)](https://github.com/wuxudongxd/steer/releases)
[![Rust](https://img.shields.io/badge/rust-1.95-orange)](https://www.rust-lang.org)
[![Built on herdr](https://img.shields.io/badge/built%20on-herdr-6b5bd6)](https://github.com/herdrdev/herdr-app)

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/delegation-dark.jpg">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/collab-light.jpg">
  <img src="docs/readme/collab-light.jpg" alt="Steer 主窗口：左侧会话树与子 Agent，中间是 Agent 的真终端和统一状态栏，右侧是会话信息与协作记录">
</picture>

<!--
  演示动图占位：UI 修整完成后录制 docs/readme/demo.gif（建议 20–40 秒：新建会话 → 主 Agent 并行委派 → 交接），
  然后把下面这行取消注释。文件不存在前不要启用，以免 GitHub 显示破图。
  <p align="center"><img src="docs/readme/demo.gif" width="860" alt="Steer 演示"></p>
-->

Steer 是一个 ADE（Agent Development Environment）：中间是真终端，里面直接跑 Claude Code、Codex、Antigravity、Factory droid、Devin 这些 CLI Agent 的原生界面；外壳负责找会话、看状态、委派子任务、在 Agent 之间交接、审阅改动。它是 [herdr-app](https://github.com/herdrdev/herdr-app) 的 fork，终端由未修改的 [herdr-core](https://github.com/herdrdev/herdr-core) 运行，关掉窗口终端也不会停。

> [!NOTE]
> Steer 是作者给自己用的工具，界面只有简体中文，目前只发布 macOS（Apple Silicon）版本。设计取舍见 [DESIGN.md](DESIGN.md)，进度见 [docs/STEER-PLAN.md](docs/STEER-PLAN.md)，验收记录见 [docs/STEER-VERIFY.md](docs/STEER-VERIFY.md)。

## 目录

- [功能](#功能)
- [截图](#截图)
- [支持的 Agent](#支持的-agent)
- [安装](#安装)
- [快速上手](#快速上手)
- [工作原理](#工作原理)
- [隐私与安全](#隐私与安全)
- [项目状态](#项目状态)
- [开发](#开发)
- [致谢与许可](#致谢与许可)

## 功能

- **收件箱 + 会话树**：侧栏按项目分组列出会话，子 Agent 挂在父会话下面；收件箱只收「待确认」和「已完成」的会话，带角标。顶部可搜索会话。
- **统一状态栏**：Claude Code、Antigravity、droid 底部显示同一种格式 `● 状态 │ 模型 · 努力程度 │ Context N% │ 5h N% · 7d N%`（Codex 用它内置的状态栏条目，Devin 保留原生样式），数据只来自 CLI 自己交给状态栏的 JSON，没提供的字段就不显示。
- **委派子 Agent**：启动主会话时按会话注入协作规则，主 Agent 自己用 `hc run --bg` 并行启动子 Agent，子 Agent 完成或受阻时用 `hc send` 汇报。也可以从「…」菜单手动委派（只读 / 可写，可写时新建 worktree）。
- **交接**：同一个会话换一个 Agent 接着做。终端、分支、目录、子 Agent 都不变；接手方先读完整历史（不是摘要），复述目标、已定决定、你的纠正和未完成事项，等你确认后才继续。原 Agent 的会话保留，额度恢复后可以交回。
- **会话存档**：Steer 按终端记录每段由哪个 CLI 运行、在哪个目录、何时开始结束，以及 CLI 自己的会话 ID；需要时从各 CLI 的本地记录只读导出完整对话。
- **重启后自动恢复**：电脑重启或 core 崩溃后，原终端里的 Agent 用各自的 resume 参数接着原来的对话启动，不替你发任何消息；你自己退出的不会被拉起。可在设置里关掉。
- **审阅抽屉**：右侧图标栏三个面板：
  - **变更**：按分支范围查看（当前会话分支和各可写子 Agent 的 worktree），选中文件「退回修改」把批注发给当前会话，填写提交说明后「暂存并提交」；
  - **文件**：搜索文件名或内容、文件树、预览、在外部编辑器打开；
  - **会话信息**：Agent 与模型、上下文、额度、子 Agent 汇总、协作记录、交接历史、分支与目录。
- **新建会话卡片**：选 Agent、项目、任务，可勾选「新建独立 worktree 隔离运行」。
- **设置窗口**：通用、Agent、协作规则、交接、项目与 worktree、终端、会话存档七页，只放真正生效的项。

## 截图

<table>
  <tr>
    <td width="50%"><img src="docs/readme/handoff-history-dark.jpg" alt="交接后的会话：接手方复述并等待确认，会话信息显示 5 段历史"></td>
    <td width="50%"><img src="docs/readme/changes-light.jpg" alt="变更面板：在主分支和子 Agent 的 worktree 之间切换"></td>
  </tr>
  <tr>
    <td align="center">交接后：接手方读完历史、复述、等确认</td>
    <td align="center">变更面板：按分支范围审阅、退回修改</td>
  </tr>
  <tr>
    <td><img src="docs/readme/handoff-card.jpg" alt="交接卡片"></td>
    <td><img src="docs/readme/delegate-card.jpg" alt="委派卡片"></td>
  </tr>
  <tr>
    <td align="center">交接卡片：底部显示将执行的命令</td>
    <td align="center">手动委派：只读或可写</td>
  </tr>
  <tr>
    <td><img src="docs/readme/launch-card.jpg" alt="新建会话卡片"></td>
    <td><img src="docs/readme/settings-agent.jpg" alt="设置 · Agent"></td>
  </tr>
  <tr>
    <td align="center">新建会话：可新建独立 worktree</td>
    <td align="center">设置 · Agent：自动发现的 CLI 与状态栏接入方式</td>
  </tr>
</table>

<details>
<summary>更多设置页截图</summary>

| | |
|---|---|
| ![设置 · 通用](docs/readme/settings-general.jpg) | ![设置 · 协作规则](docs/readme/settings-collab.jpg) |
| 通用 | 协作规则（含注入原文预览） |
| ![设置 · 交接](docs/readme/settings-handoff.jpg) | ![设置 · 项目与 worktree](docs/readme/settings-projects.jpg) |
| 交接 | 项目与 worktree |
| ![设置 · 终端](docs/readme/settings-terminal.jpg) | ![设置 · 会话存档](docs/readme/settings-archive.jpg) |
| 终端 | 会话存档 |

</details>

截图来自隔离测试环境（`/var/tmp/steer-dev`），其中的项目和任务都是测试数据。

## 支持的 Agent

| Agent | 状态栏来源 | 协作规则注入 | 恢复会话 |
|---|---|---|---|
| Claude Code | `--settings` 指定的状态栏命令（`steer statusline`），读 `effort.level`、`rate_limits.five_hour / seven_day` | `--append-system-prompt` | `--resume <id>`（新会话用 `--session-id` 预先定下 ID） |
| Codex | 内置 `tui.status_line` 条目（`-c` 传入）：运行状态、模型与推理强度、上下文、5 小时与每周额度 | `-c developer_instructions` 按会话传入 | `codex resume <id>` |
| Antigravity | `--settings` 指定的状态栏命令，读 `model.effort` 与额度 | 填了任务时随首条任务发送（`--prompt-interactive`）；空白会话不发，可在会话信息里点「告知规则」 | `--conversation <id>` |
| Factory droid | `--settings` 指向 Steer 写的设置文件，读 `reasoning_effort`（droid 不提供额度） | `--append-system-prompt` | `--resume <id>` |
| Devin | 无状态栏接口，保留原生样式 | 填了任务时随首条任务发送；空白会话不发，可点「告知规则」 | `--resume <id>` |

- 以上参数都只对 Steer 启动的这一个会话生效，不改各 CLI 的全局配置。
- 恢复用的会话 ID：Claude Code、droid、Antigravity 来自状态栏 JSON；Codex、Devin 按目录和启动时间在它们的本地记录里查找。
- **Antigravity 只通过 `~/.local/bin/agy` 启动**（作者本机的 PinGate 代理脚本）；该文件不存在时 Steer 拒绝启动 Antigravity，不会退回 PATH 上的 `agy`。

## 安装

### 下载

Steer 的发布由 `steer-v*` 标签触发，在 [Releases](https://github.com/wuxudongxd/steer/releases) 页面提供 `steer-macos-aarch64.tar.gz`（内含 `Steer.app`）。每次推送 main 的 CI 运行也会上传同名构建产物，可以在 [Actions](https://github.com/wuxudongxd/steer/actions/workflows/steer.yml) 里下载，或者：

```sh
gh run download --repo wuxudongxd/steer --name steer-macos-aarch64
```

解压后把 `Steer.app` 放进「应用程序」。应用是 ad hoc 签名，第一次打开需要右键 →「打开」；若仍被拦截，到「系统设置 → 隐私与安全性」点「仍要打开」。

### 从源码构建

需要 [Rust](https://www.rust-lang.org) 1.95.0、[Zig](https://ziglang.org) 0.16.0、[just](https://github.com/casey/just)，跑 mod 测试和令牌校验还需要 [Bun](https://bun.sh)。

```sh
git clone --recurse-submodules https://github.com/wuxudongxd/steer.git
cd steer
just build          # cargo build --locked
just install        # macOS：release 构建，装到 ~/Applications/Steer.app，并把 steer 链到 ~/.local/bin
```

只打包不安装：`scripts/package`，产物在 `dist/steer-macos-aarch64.tar.gz`（与 CI 相同）。

### 运行条件

- **herdr-core**：终端由 herdr-core（`hc`）运行，最低版本见 [distribution/core-version](distribution/core-version)。没装时 Steer 会提示，并可以用 herdr-core 自己的安装脚本代为安装。
- **Agent CLI**：想用哪个就装哪个，Steer 会在设置 → Agent 里列出自动发现的路径和版本。
- 数据目录默认 `~/.config/steer`，可用环境变量 `STEER_HOME` 改到别处。

## 快速上手

1. 打开 Steer，点侧栏顶部的「+」，选 Agent、项目和任务；需要隔离时勾选「新建独立 worktree 隔离运行」。
2. Agent 在中间的终端里启动，底部是统一状态栏。主会话已带上协作规则，可以直接让它「并行做几件事」，子 Agent 会出现在侧栏的父会话下面。
3. 需要你决定的会话进收件箱，标为「待确认」。右侧图标栏打开变更、文件、会话信息面板。
4. 额度不够或模型受阻时，点会话信息底部的「交接…」，选接手的 Agent。

命令行也能做同样的事。`just install` 会把 `steer` 链到 `~/.local/bin`；用下载版时可以直接调用 `~/.config/steer/bin/steer`（Steer 每次启动都会写这个脚本，它固定指向当前的应用和数据目录）。

```sh
steer run claude --task "补对比度测试"   # 以 Steer 会话启动 claude / codex / agy / droid / devin
steer agents [--json]                   # 查看 Steer 支持的 CLI 与能力注册表
steer handoff t4 codex                  # 同一会话交给另一个 Agent
steer history t4 [--stats]              # 导出会话完整对话（--stats 仅返回轮数/段数/估算 token）
steer rules                             # 查看主会话启动时注入的协作规则
steer resume                            # 恢复随 shell 一起丢失的 Agent
steer --help
```

## 工作原理

```
Steer.app（herdr-app 的 fork，Rust + GPUI）
├─ 窗口外壳：布局与 10 个 steer-* JavaScript mod（steer-kit 分层：ui.js / host.js / kit.js）
│   侧栏 · 面包屑 · 图标栏 · 变更 / 文件 / 会话信息 · 新建 / 委派 / 交接卡片 · 4 页设置
├─ steer 子命令：run / agents / statusline / history / handoff / resume / rules
│   多 CLI 统一适配层（src/steer/adapters/）：AgentAdapter + AgentSpec 注册表
└─ 会话存档：$STEER_HOME/sessions/<终端>/
        │
        ▼
herdr-core（hc，未修改）：运行终端、父子关系、hc run / send / read、事件
        │
        ▼
各 CLI Agent 的原生界面（终端渲染基于 libghostty）
```

- **herdr 核心**：终端在 herdr-core 里运行，窗口只负责显示和排布；关窗口不影响正在跑的 Agent。子 Agent 树、汇报消息、状态（运行中 / 待确认 / 完成 / 空闲）都来自 herdr-core 的事件；面板只在文件变化时刷新，空闲时不起任何定时进程。
- **mods**：Steer 的界面大部分写成 herdr 的 JavaScript mod（`defaults/mods/steer-*`），尽量不动上游代码，方便合并 herdr-app 的更新。
- **会话启动**：`steer run <agent>` 给这一次会话加上状态栏命令和协作规则，然后用对应 CLI 替换自身进程。
- **存档与交接**：每段记录 CLI、目录、时间和原生会话 ID；交接时从各 CLI 的本地记录（Claude Code、Codex、droid 的 JSONL，Devin 的 SQLite，Antigravity 读不了时用终端输出兜底）导出完整历史，结束当前 Agent，在同一个终端里启动接手方并让它先读、再复述、等确认。
- **自动恢复**：`steer resume --auto` 只处理 shell 已经不在（重启、core 崩溃）的会话；shell 还在而 Agent 退出了，视为你自己退出，不恢复。

## 隐私与安全

- **不额外请求任何服务，不轮询额度**：状态栏、额度、上下文、模型只取自 CLI 交给状态栏的数据或本地文件；CLI 没给的就不显示。
- **按会话注入，不改全局配置**：状态栏和协作规则都通过启动参数传给这一次会话，不写 `~/.claude`、`~/.codex` 等任何全局设置。
- **不存邮箱**：状态栏原始 JSON 落盘前会去掉含 email 的字段和像邮箱的值；界面不显示账号身份字段。
- **存档只在本机**：只读各 CLI 的本地记录，存放在 `$STEER_HOME`，不上传，也不调用任何模型。
- **Herdr 的更新、遥测、反馈都关闭**：Steer 构建从不设置 `HERDR_APP_RELEASE`，这些功能在编译期就关掉了。
- **Revive 兼容**：如果装了 herdr 的 Revive mod，Steer 会给自己的终端打上 `revive.auto=off` 标签，避免同一个 Agent 被恢复两次；Revive 的文件不动。
- mod 是受信任的代码，不是沙盒插件，安装别人的 mod 前请先阅读 [docs/security.md](docs/security.md)。

## 项目状态

[开发计划](docs/STEER-PLAN.md)里的 M0–M8 都已完成并在真实 CLI 上验收（布局、三个面板、启动与注入、统一状态栏、并行委派、存档与交接、设置、总验收）。

尚未做或明确不做的：

- 会话存档的保留时长与自动清理、额度用尽时提示交接（Steer 管理的 worktree 已可在会话信息「…」菜单中一键清理）；
- 终端回滚行数、光标样式、界面字号（herdr 的设置没有对应字段）；
- 快捷键设置、浏览器 / 电脑操作能力；记忆系统只预留扩展点；
- 合并交给外部工具，Steer 不做。

已知问题（详见 [STEER-VERIFY §5](docs/STEER-VERIFY.md#5-已知问题)）：Devin 每次启动都会问主题，询问时不上报状态；各 CLI 首次在新目录启动时会问是否信任该目录。

## 开发

```sh
just test                                  # bun 的 mod 测试 + cargo test（herdr-app、herdr-shell）
bun scripts/steer-tokens.ts --check        # 主题与 tokens.js 必须和 DESIGN.md 的设计令牌一致
target/release/herdr-app check defaults/mods/steer-sidebar   # 即 steer check <mod>，加载一次 mod 并报告问题
```

- **CI**：[`.github/workflows/steer.yml`](.github/workflows/steer.yml)。推送 main 或提 PR 时，Linux 跑令牌校验和 herdr-app 测试；macOS 15 用 `scripts/package` 打出 Steer.app，再用同一个 release 二进制 `check` 全部 `steer-*` mod，并上传构建产物。打 `steer-v*` 标签时发布 GitHub Release。上游的 `ci.yml`、`release.yml` 保持不动。
- **隔离测试**：别对着自己正在用的 Herdr / core 测。用独立的会话和数据目录，例如 `HC_SESSION=steer-dev STEER_HOME=/var/tmp/steer-dev/home`。
- **界面改动**：先读 [DESIGN.md](DESIGN.md)。界面代码只用语义令牌，不写裸色值和裸像素；深浅两套都要截图检查。
- **贡献**：欢迎提 issue 和小而专注的 PR。较大的改动请先开 issue 讨论；尽量写成 mod，少改上游代码。

## 致谢与许可

Steer 建立在 [Herdr](https://github.com/herdrdev/herdr-app)（herdr-app，Apache-2.0）和 [herdr-core](https://github.com/herdrdev/herdr-core) 之上，窗口、终端、mod 系统、远程机器等能力都来自 Herdr。上游原有的文档仍在 [docs/](docs/)（[mods](docs/mods.md)、[commands](docs/commands.md)、[security](docs/security.md)）。终端渲染使用 [Ghostty](https://github.com/ghostty-org/ghostty)，界面框架是 [GPUI](https://www.gpui.rs)。

本项目以 [Apache License 2.0](LICENSE) 发布。第三方组件的许可见 [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES) 和 [licenses/](licenses/)。Steer 与 Herdr 官方没有关联。
