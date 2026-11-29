# Steer 性能记录与待优化项

2026-11-29 测量。方法与原始数据：

- 测量脚本在 `/var/tmp/steer-perf/`：
  - `trace.py`：每 4 ms 轮询 libproc，记录新进程、父进程链、时长与 CPU。
  - `samp.py`：每秒采样 CPU 与 RSS。
  - `an.py`、`summ.py`：按来源归类。
  - `bench.py`、`bench2.py`：状态栏耗时。
- 修复后数据在 `/var/tmp/steer-perf/after/`，含各场景的 `.jsonl` / `.cpu` / `.an`、`B1noise*` 和 profile `sample_S2fg.txt`、`sample_S1idle.txt`。
- 修复后测的是 main b8a8f5d，在独立会话 `HC_SESSION=perf-main` 里运行，用 `/var/tmp/steer-perf/SteerPerf.app`。
- 之后合入的 6789079（圆角、浮层、通知）没有复测。

## 修复前后

| 场景 | 修复前 | 修复后 |
|---|---|---|
| S0 空闲，窗口在后台，抽屉开 | 124 个子进程/分，CPU 1.56% | 0 个，CPU 0.24% |
| S1 前台：变更 / 文件 / 信息 | 约 128 个/分，CPU 约 2.5% | 0.7–2.0 个/分，CPU 0.8–1.2% |
| S2 一个 droid 在工作 | 130 个/分，CPU 3.7% | 2.8 个/分，CPU 5.2%（显示的面板可能不同，未确认是退步） |
| S3 droid + agy + devin，前台 | 143 个/分，状态栏 90 个/分，CPU 5.5% | 7.3 个/分，状态栏 35 个/分，CPU 5.4% |
| S4 = S3，窗口隐藏 | 107 个/分，状态栏 107 个/分，CPU 1.7% | 7.3 个/分，状态栏约 40 个/分，CPU 1.1% |
| 状态栏每刷新一次 | 2 个进程，51 ms CPU，74 ms | 1 个进程，24 ms CPU，30 ms |

修复后已达标的部分：

- 空闲时 Steer 不起定时进程。
- 面板只在文件变化时刷新，隐藏时什么都不做。
- 状态栏不调用 hc，内容没变就不写盘。
- droid 的 `gh pr` 和 `pmset` 轮询已拦下；旧版本启动的会话要重启才生效。
- 每个 Agent 的退出守望进程累计 CPU 约 0.02 s，零唤醒。

## 预算（验收标准）

- **B0**：没有 Agent 在工作、窗口在后台。Steer 定时子进程为 0，CPU ≤0.5%。**已达标**（0 个，0.24%）。
- **B1**：窗口在前台、抽屉打开。没有定时触发的 git；git 只由当前显示面板所在仓库的文件事件触发；文件不变时每分钟 0 个；CPU ≤1.2%。**已达标**（见第二轮优化 1、2）。
- **B2**：状态栏每刷新一次 ≤1 个进程、≤10 ms CPU、≤25 ms 墙钟，不调用 hc，内容不变时 0 次写盘。**已达标**（见第二轮优化 3）。
- **B3**：每个工作中的 Agent，Steer 额外开销 ≤ 它自己的刷新次数 + 每轮 ≤2 次 git，CPU 每个 Agent ≤+0.5%。**已达标**（前台与后台均达标，见第二轮优化 4）。

## 第二轮优化与实测结果（2026-11-29，提交 `9d96b9c` / `64e20f0` / `18bc96c`，CI `46266720548`）

| 指标 | 优化前 | 优化后（CI `46266720548` 实测） | 预算 | 状态 |
|---|---|---|---|---|
| **B1-1** 新建被忽略目录写 30 个文件（20s） | 21 次 `git status`（22s） | **1 次 `git check-ignore`，0 次 `git status`**，CPU **0.39%** | 首次判定后 0 次 `git status` | **达标** |
| **B1-2** 前台打开变更面板空闲 70s | 每分钟每终端 1 次 `git rev-parse`，CPU 0.8–1.2% | **0 个子进程**，CPU **0.46%** | 0 个/分，CPU ≤ 1.2% | **达标** |
| **B2** 状态栏单次耗时（40 次） | 24 ms CPU / 30 ms 墙钟（高压 51/74 ms） | 直接调 `steer-status`：**2.8 ms CPU / 4.5 ms 墙钟**；经 CLI `sh -c`：**7.0 ms CPU / 10.3 ms 墙钟** | ≤ 10 ms CPU，≤ 25 ms 墙钟 | **达标** |
| **B3** 工作中的 `droid` 前台（25s） | `main` 5.2% CPU（较空闲 +4.2%） | `main` **0.87% CPU**（较空闲 0.46% **+0.41%**，0 次 `git`）；`herdr` 基线 **0.75% CPU**（差值 +0.12%） | ≤ +0.5% / Agent | **达标** |
| **#5** 冷启动内存（`footprint`） | RSS 差约 +15 MB（来源未拆分） | 冷启动 `main` **62 MB** vs `herdr` **57 MB**（`Malloc Small` 含可回收 28.5 vs 28.9 MB，净增 **+5 MB**） | 查明归因 | **已查明** |

## 优化明细

1. **新建的被忽略目录不再反复触发 git**（B1-1，已解决）
   - 改动：`defaults/steer-kit/kit.js`（同步至全部 10 个 `steer-*` mod）新增 `checkNewIgnoredDirs()`，按仓库维护有上限缓存（`.gitignore` / `.git/info/exclude` 变更时失效），遇到未见目录前缀时用一次 `git -c core.quotePath=false --no-optional-locks check-ignore -- ...` 判定并写入忽略列表；新增 GPUI 渲染测试 `steer_changes_caches_newly_created_ignored_dirs`。
   - 实测：在 `ho-test` 新建被忽略目录连续写 30 个文件（20 秒），仅执行 1 次 `git check-ignore`，0 次 `git status`，CPU 0.39%。
2. **消除上游 60 秒 `git rev-parse` 定时轮询**（B1-2，已解决）
   - 改动：`src/window.rs` 新增纯 Rust `folder_info_local()`（直接解析 `.git` / worktree `HEAD`，0 次 `git` 进程）与 `GitHeadWatch`（`notify::RecommendedWatcher` 非递归监听各本地仓库 `.git` 目录的 `HEAD` 变更）；受监听的本地仓库不再触发 60 秒 `FOLDER_FALLBACK`（仅远程/不可监听目录保留兜底），窗口激活时纯本地刷新。
   - 实测：前台保持变更面板打开空闲 70 秒，`SteerDev` 子进程总计 **0 个**，CPU 均值 **0.46%**。
3. **拆分轻量 `steer-status` 二进制**（B2，已解决）
   - 改动：新增 `crates/steer-status`（仅依赖已有 `serde_json` + `libc`，纯 Rust 邮箱脱敏，不链接 AppKit/Metal，产物 **676 KB**，对比主程序 61.8 MB）；状态栏与 `note_native` 逻辑单点复用，打包进 `Steer.app/Contents/MacOS/steer-status`，Claude / agy / droid 状态栏命令直接指向它（去掉 `$STEER_HOME/bin/steer` sh 包装）。
   - 实测（40 次）：直接执行 4.5 ms 墙钟 / 2.8 ms CPU；经 CLI `sh -c` 执行 10.3 ms 墙钟 / 7.0 ms CPU（旧 `sh -c shim -> SteerDev` 基线 22.6 ms / 16.9 ms）。
4. **降低前台工作 Agent 终端重绘 CPU**（B3，已解决）
   - 根因：`/var/tmp/steer-perf/after/sample_S2fg.txt` 显示 `Window::draw_roots` 中 **82%**（276/336 采样）消耗在 `src/terminal.rs` 的 `paint_grid`——TUI 每次 `DIRTY_FULL` 重绘都会触发 `if ... || frame.all { painted.clear(); }` 清空全部 40 行缓存并重新走 CoreText 排版，而 GPUI 侧栏/抽屉的 `Scene::replay` 仅占 ~9%。
   - 改动：`paint_grid` 改为按行内容相等（`Rc::ptr_eq(r, row) || **r == **row`，优先检查 `y`、`y+1` 再查其余槽位）复用已有 `PaintedRow`，仅真正变化的行才重新排版。
   - 实测（25 秒工作中的 `droid`）：`main` 布局 CPU 从 5.2% 降至 **0.87%**（峰值 4.4%，0 次 `git`，仅 1 次 `afplay` 提示音）；同条件原版 `herdr` 布局基线为 **0.75%**（峰值 4.3%），两者仅差 0.12%。
5. **空闲内存对比与归因**（#5，已查明）
   - 用 `footprint` 对比同二进制冷启动：`main` 布局 **62 MB**（`Malloc Small` 28 MB dirty + 480 KB reclaimable、`IOSurface` 16 MB、`Malloc Large` 4 MB、`IOAccelerator` 4 MB）vs `herdr` 布局 **57 MB**（`Malloc Small` 23 MB dirty + 5.9 MB reclaimable、`IOSurface` 16 MB），Steer 全部常驻 mod 净增仅 **+5 MB**。
   - 长时间使用后 `footprint` 涨到 ~132 MB 主要是 GPUI/Metal 的 `IOSurface`（49 MB）与 `Owned unmapped (graphics)`（19 MB）随渲染面增长，与 Steer JS mod 或 kit 缓存无泄漏关系（`checkedDirsCache` 与 `ignored` 也均设有上限）。
6. **其他观察**
   - 一个 Agent 播放动画时，20 秒内创建了约 150 个短命的 CVDisplayLink 线程，影响不大。
   - 提示音 `afplay` 每分钟约 3 次，每次约 0.1 s CPU。

## 不是 Steer 的开销

这些是各 CLI 或用户全局工具自己的，Steer 没有改动：

- agy 带着用户全局安装的 adeck-lite hooks，每分钟约 110 个 sh。
- LCU 的 Antigravity 适配器每次运行 node 约 0.44 s CPU。
- Devin 每执行一条 shell 命令，顺带跑 4 次 `git rev-parse`。没有开关，跟着工作量走，不是后台轮询，决定不处理。
