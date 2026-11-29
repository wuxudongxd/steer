<div align="center">

<img src="assets/icons/steer/steer-icon.svg" width="112" height="112" alt="Steer icon">

# Steer

**One desktop workbench for several coding-agent CLIs: see their status, delegate, hand off and review in one place.**

[简体中文](README.md) · English

[![CI](https://img.shields.io/github/actions/workflow/status/wuxudongxd/steer/steer.yml?branch=main&label=CI)](https://github.com/wuxudongxd/steer/actions/workflows/steer.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-macOS%20(Apple%20Silicon)-lightgrey)](#install)
[![Release](https://img.shields.io/github/v/release/wuxudongxd/steer?include_prereleases&label=release)](https://github.com/wuxudongxd/steer/releases)
[![Rust](https://img.shields.io/badge/rust-1.95-orange)](https://www.rust-lang.org)
[![Built on herdr](https://img.shields.io/badge/built%20on-herdr-6b5bd6)](https://github.com/herdrdev/herdr-app)

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/delegation-dark.jpg">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/collab-light.jpg">
  <img src="docs/readme/collab-light.jpg" alt="Steer's main window: session tree with child agents on the left, the agent's real terminal with the unified status line in the middle, session info and collaboration log on the right">
</picture>

<!--
  Demo placeholder: record docs/readme/demo.gif after the UI fixes land (20–40 s: new session → parallel delegation → handoff),
  then uncomment the line below. Keep it commented until the file exists so GitHub shows no broken image.
  <p align="center"><img src="docs/readme/demo.gif" width="860" alt="Steer demo"></p>
-->

Steer is an ADE (Agent Development Environment). The middle of the window is a real terminal running the native UI of Claude Code, Codex, Antigravity, Factory droid or Devin; the shell around it finds sessions, shows their state, delegates subtasks, hands a session from one agent to another and reviews changes. It is a fork of [herdr-app](https://github.com/herdrdev/herdr-app); terminals run in an unmodified [herdr-core](https://github.com/herdrdev/herdr-core), so closing the window doesn't stop them.

> [!NOTE]
> Steer is the author's own tool. Its interface is in Simplified Chinese only, and only macOS (Apple Silicon) builds are published. Design: [DESIGN.md](DESIGN.md) · plan: [docs/STEER-PLAN.md](docs/STEER-PLAN.md) · acceptance record: [docs/STEER-VERIFY.md](docs/STEER-VERIFY.md) (all in Chinese).

## Features

- **Inbox and session tree.** The sidebar groups sessions by project, with child agents under their parent. The inbox holds only sessions that need you (blocked) or have finished, with a badge. Sessions are searchable.
- **Unified status line.** Claude Code, Antigravity and droid show the same shape (Codex uses its built-in items, Devin keeps its native look), `● state │ model · effort │ Context N% │ 5h N% · 7d N%`, built only from the JSON the CLI hands its own status line. Fields a CLI doesn't report are not shown.
- **Delegate to child agents.** A main session starts with collaboration rules injected for that session only; the main agent starts children itself with `hc run --bg`, and they report back with `hc send` when done or blocked. Manual delegation (read-only or writable, writable in a new worktree) is in the "…" menu.
- **Handoff.** The same session continues with another agent: terminal, branch, folder and children stay. The new agent first reads the full history (not a summary), restates goals, decisions, your corrections and open items, and waits for your confirmation. The previous agent's conversation is kept, so you can hand back later.
- **Session archive.** For each terminal Steer records which CLI ran each segment, in which folder, when, and the CLI's own session id; the full conversation is exported read-only from each CLI's local records when needed.
- **Auto-resume after a restart.** After a reboot or a core crash, agents come back in their terminals on their own conversation, using each CLI's resume flag, with nothing sent to them. Agents you quit yourself stay quit. Can be turned off in settings.
- **Review drawer** with three panels:
  - **Changes**, scoped by branch (the session's branch and each writable child's worktree), "send back" a file with a note to the session, stage and commit;
  - **Files**, search names or contents, tree, preview, open in an external editor;
  - **Session info**, agent and model, context, quota, child summary, collaboration log, handoff history, branch and folder.
- **New session card**: pick the agent, project and task, optionally in a new isolated worktree.
- **Settings window** with seven pages (General, Agents, Collaboration, Handoff, Projects & worktrees, Terminal, Archive), holding only settings that actually take effect.

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/readme/handoff-history-dark.jpg" alt="After a handoff: the new agent restates and waits; session info lists 5 history segments"></td>
    <td width="50%"><img src="docs/readme/changes-light.jpg" alt="Changes panel switching between the main branch and a child's worktree"></td>
  </tr>
  <tr>
    <td align="center">After a handoff: read, restate, wait</td>
    <td align="center">Changes, scoped by branch</td>
  </tr>
  <tr>
    <td><img src="docs/readme/handoff-card.jpg" alt="Handoff card"></td>
    <td><img src="docs/readme/delegate-card.jpg" alt="Delegate card"></td>
  </tr>
  <tr>
    <td align="center">Handoff card, showing the command it runs</td>
    <td align="center">Manual delegation</td>
  </tr>
  <tr>
    <td><img src="docs/readme/launch-card.jpg" alt="New session card"></td>
    <td><img src="docs/readme/settings-agent.jpg" alt="Settings: agents"></td>
  </tr>
  <tr>
    <td align="center">New session, optionally in a new worktree</td>
    <td align="center">Settings: discovered CLIs and status line source</td>
  </tr>
</table>

<details>
<summary>More settings pages</summary>

| | |
|---|---|
| ![General](docs/readme/settings-general.jpg) | ![Collaboration](docs/readme/settings-collab.jpg) |
| General | Collaboration rules (with the injected text) |
| ![Handoff](docs/readme/settings-handoff.jpg) | ![Projects](docs/readme/settings-projects.jpg) |
| Handoff | Projects & worktrees |
| ![Terminal](docs/readme/settings-terminal.jpg) | ![Archive](docs/readme/settings-archive.jpg) |
| Terminal | Session archive |

</details>

Screenshots come from an isolated test setup (`/var/tmp/steer-dev`); projects and tasks in them are test data.

## Supported agents

| Agent | Status line source | Rules injected via | Resume |
|---|---|---|---|
| Claude Code | status line command (`steer statusline`) passed with `--settings`; reads `effort.level`, `rate_limits.five_hour / seven_day` | `--append-system-prompt` | `--resume <id>` (new sessions get their id up front with `--session-id`) |
| Codex | built-in `tui.status_line` items passed with `-c`: run state, model with reasoning, context, 5-hour and weekly limits | passed per session with `-c developer_instructions` | `codex resume <id>` |
| Antigravity | status line command passed with `--settings`; reads `model.effort` and quota | with the first task when there is one (`--prompt-interactive`); a blank session gets nothing until you press 「告知规则」 | `--conversation <id>` |
| Factory droid | `--settings` pointing at a file Steer writes; reads `reasoning_effort` (droid reports no quota) | `--append-system-prompt` | `--resume <id>` |
| Devin | no status line interface; its native look is kept | with the first task when there is one; a blank session gets nothing until you press 「告知规则」 | `--resume <id>` |

- All of this applies to the one session Steer starts; no CLI's global configuration is changed.
- Resume ids come from the status line JSON for Claude Code, droid and Antigravity, and from the CLI's local records (by folder and start time) for Codex and Devin.
- **Antigravity is only started through `~/.local/bin/agy`** (the PinGate proxy script on the author's machine). If that file is missing, Steer refuses to start Antigravity rather than fall back to the `agy` on PATH.

## Install

### Download

Releases are published from `steer-v*` tags on the [Releases](https://github.com/wuxudongxd/steer/releases) page as `steer-macos-aarch64.tar.gz` (containing `Steer.app`). Every CI run on main also uploads the same artifact, downloadable from [Actions](https://github.com/wuxudongxd/steer/actions/workflows/steer.yml) or with:

```sh
gh run download --repo wuxudongxd/steer --name steer-macos-aarch64
```

Unpack and move `Steer.app` to Applications. The app is signed ad hoc: right-click → Open the first time; if macOS still blocks it, use "Open Anyway" in System Settings → Privacy & Security.

### Build from source

Needs [Rust](https://www.rust-lang.org) 1.95.0, [Zig](https://ziglang.org) 0.16.0 and [just](https://github.com/casey/just); mod tests and the token check also need [Bun](https://bun.sh).

```sh
git clone --recurse-submodules https://github.com/wuxudongxd/steer.git
cd steer
just build          # cargo build --locked
just install        # macOS: release build into ~/Applications/Steer.app, links steer into ~/.local/bin
```

To package without installing: `scripts/package`, which writes `dist/steer-macos-aarch64.tar.gz` (the same as CI).

### Requirements

- **herdr-core** (`hc`) runs the terminals; the oldest supported version is in [distribution/core-version](distribution/core-version). If it is missing, Steer says so and can install it with herdr-core's own installer.
- **Agent CLIs**: install the ones you want; Settings → Agents lists the paths and versions Steer found.
- Data lives in `~/.config/steer` by default; set `STEER_HOME` to use another folder.

## Quick start

1. Open Steer, click "+" at the top of the sidebar, and pick the agent, project and task; tick the new-worktree box to isolate it.
2. The agent starts in the middle terminal with the unified status line. The main session already has the collaboration rules, so you can ask it to do several things in parallel; children appear under it in the sidebar.
3. Sessions that need a decision go to the inbox, marked blocked. The right-hand rail opens the Changes, Files and Session info panels.
4. When quota runs out or a model is stuck, click "交接…" (Hand off) at the bottom of Session info and pick the next agent.

The same from the command line. `just install` links `steer` into `~/.local/bin`; with a downloaded build, call `~/.config/steer/bin/steer` (Steer rewrites that script on every start to point at the current app and home).

```sh
steer run claude --task "add contrast tests"   # start claude / codex / agy / droid / devin as a Steer session
steer handoff t4 codex                          # same session, next agent
steer history t4                                # the whole conversation as Markdown
steer rules                                     # the collaboration rules a main session starts with
steer resume                                    # restart agents lost with their shell
steer --help
```

## How it works

```
Steer.app (fork of herdr-app, Rust + GPUI)
├─ window shell: a layout and 10 steer-* JavaScript mods
│   sidebar · breadcrumb · rail · changes / files / session info · new / delegate / handoff cards · settings
├─ steer subcommands: run / statusline / history / handoff / resume / rules
└─ session archive: $STEER_HOME/sessions/<terminal>/
        │
        ▼
herdr-core (hc, unmodified): runs terminals, parent/child tree, hc run / send / read, events
        │
        ▼
each agent CLI's native UI (terminal rendering on libghostty)
```

- **herdr core.** Terminals run in herdr-core; the window only shows and arranges them. Child trees, report messages and states (working / blocked / done / idle) come from herdr-core events; panels refresh only when files change, and nothing runs on a timer while idle.
- **Mods.** Most of Steer's UI is herdr JavaScript mods (`defaults/mods/steer-*`), keeping changes to upstream code small so herdr-app updates merge easily.
- **Starting a session.** `steer run <agent>` adds the status line command and collaboration rules for that one session, then replaces itself with the CLI.
- **Archive and handoff.** Each segment records the CLI, folder, times and native session id. A handoff exports the full history from the CLIs' local records (JSONL for Claude Code, Codex and droid, SQLite for Devin, terminal output as a fallback when Antigravity's store can't be read), ends the current agent and starts the next one in the same terminal, told to read, restate and wait.
- **Auto-resume.** `steer resume --auto` only touches sessions whose shell is gone (reboot, core crash). If the shell is still there and the agent isn't, you quit it, and it stays quit.

## Privacy and safety

- **No extra requests to any service, no quota polling.** Status, quota, context and model come only from the data a CLI gives its status line or from local files.
- **Per-session injection, no global config changes.** Status lines and rules are passed as launch arguments to that one session; nothing is written to `~/.claude`, `~/.codex` or any other global settings.
- **Email is never stored.** Before the raw status line JSON is saved, fields containing "email" and email-like values are removed; identity fields are never shown.
- **The archive stays local.** It only reads the CLIs' local records, lives in `$STEER_HOME`, is never uploaded and never sent to a model.
- **Herdr's updater, telemetry and feedback are off.** Steer builds never set `HERDR_APP_RELEASE`, which compiles those features out.
- **Revive.** If herdr's Revive mod is installed, Steer labels its own terminals `revive.auto=off` so an agent isn't resumed twice; Revive's files are left alone.
- Mods are trusted code, not sandboxed extensions. Read [docs/security.md](docs/security.md) before installing someone else's mod.

## Status

Milestones M0–M8 in the [plan](docs/STEER-PLAN.md) are done and were accepted against the real CLIs (layout, three panels, launch and injection, unified status line, parallel delegation, archive and handoff, settings, final acceptance).

Not done, or out of scope:

- archive retention and cleanup, worktree cleanup, prompting a handoff when quota runs out;
- terminal scrollback, cursor style and UI-only font size (herdr's settings have no such fields);
- keybinding settings and browser / computer-use features; memory systems only have an extension point;
- merging is left to external tools.

Known issues ([STEER-VERIFY §5](docs/STEER-VERIFY.md#5-已知问题)): Devin asks for a theme on every start and reports no state while asking; each CLI asks once whether to trust a new folder.

## Development

```sh
just test                                  # bun mod tests + cargo test (herdr-app, herdr-shell)
bun scripts/steer-tokens.ts --check        # themes and tokens.js must match DESIGN.md's design tokens
target/release/herdr-app check defaults/mods/steer-sidebar   # = steer check <mod>: load a mod once and report problems
```

- **CI**: [`.github/workflows/steer.yml`](.github/workflows/steer.yml). On pushes to main and PRs, Linux runs the token check and the herdr-app tests; macOS 15 packages Steer.app with `scripts/package`, checks every `steer-*` mod with the same release binary, and uploads the artifact. A `steer-v*` tag publishes a GitHub Release. Upstream's `ci.yml` and `release.yml` are left untouched.
- **Isolated testing**: don't test against the Herdr / core you are using. Use a separate session and home, e.g. `HC_SESSION=steer-dev STEER_HOME=/var/tmp/steer-dev/home`.
- **UI changes**: read [DESIGN.md](DESIGN.md) first. UI code uses semantic tokens only, no raw colors or pixel values; check both light and dark.
- **Contributing**: issues and small, focused PRs are welcome. Discuss bigger changes in an issue first, and prefer mods over changes to upstream code.

## Credits and license

Steer is built on [Herdr](https://github.com/herdrdev/herdr-app) (herdr-app, Apache-2.0) and [herdr-core](https://github.com/herdrdev/herdr-core); the window, terminals, mod system and remote machines all come from Herdr. Upstream's docs are still in [docs/](docs/) ([mods](docs/mods.md), [commands](docs/commands.md), [security](docs/security.md)). Terminal rendering uses [Ghostty](https://github.com/ghostty-org/ghostty); the UI framework is [GPUI](https://www.gpui.rs).

Licensed under the [Apache License 2.0](LICENSE). Third-party licenses are in [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES) and [licenses/](licenses/). Steer is not affiliated with the Herdr project.
