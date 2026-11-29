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

- **B0**：没有 Agent 在工作、窗口在后台。Steer 定时子进程为 0，CPU ≤0.5%。已达标。
- **B1**：窗口在前台、抽屉打开。没有定时触发的 git；git 只由当前显示面板所在仓库的文件事件触发；文件不变时每分钟 0 个；CPU ≤1.2%。未达标，见待优化 1、2。
- **B2**：状态栏每刷新一次 ≤1 个进程、≤10 ms CPU、≤25 ms 墙钟，不调用 hc，内容不变时 0 次写盘。CPU 和墙钟未达标，见待优化 3。
- **B3**：每个工作中的 Agent，Steer 额外开销 ≤ 它自己的刷新次数 + 每轮 ≤2 次 git，CPU 每个 Agent ≤+0.5%。窗口隐藏时达标，前台时未达标，见待优化 4。

## 待优化

1. **新建的被忽略目录照样触发 git**（B1）
   - 现象：Agent 在监听开始后才新建 `target/`、`node_modules/` 并往里写文件，约每秒一次 `git status`（22 秒 21 次）。
   - 原因：`defaults/steer-kit/kit.js` 的 `ignoredDirs()` 只在监听开始时跑一次 `git ls-files --others --ignored --exclude-standard --directory`；之后新建的目录不在名单里，缓存只在 `.gitignore` 或 `.git/info/exclude` 变化时失效。`touch .gitignore` 之后，git 调用降为 0。
   - 建议：一批事件里出现名单外的新顶层目录时，用一次 `git check-ignore` 判断，并按仓库缓存结果。真实修改文件仍只刷新一次。
2. **前台时每 60 秒一次 git，来自上游 herdr**（B1）
   - 现象：每个终端目录每 60 秒跑一次 `git rev-parse --show-toplevel --abbrev-ref HEAD`。
   - 来源：`src/window.rs` 的 `FOLDER_FALLBACK`、`recheck()`、`folder_info()`（上游提交 7d88fbd）。
   - 建议：改为监听 `.git/HEAD` 和 refs（worktree 要解析 gitdir 与 common dir）。只在变化、切换目录或窗口激活时重查；只有远程这类无法监听的目录保留低频兜底。
3. **状态栏下限卡在主程序启动**（B2）
   - 现象：主程序光是 `--version` 就要 13.4 ms CPU，因为它链接了 AppKit、Metal、CloudKit、CoreData 等框架。最小的 Rust 程序只要 3.7 ms。`$STEER_HOME/bin/steer` 这层 sh 包装再加约 5 ms，CLI 自己的 `sh -c` 又加约 5 ms。
   - 建议：新建一个不带图形框架的小 crate（只依赖 serde_json），产出 `steer-status`，打包进 `Steer.app/Contents/MacOS/`。
     - Claude、agy、droid 的状态栏命令直接写它的绝对路径和参数，去掉 sh 包装。
     - 状态栏逻辑（`line`、`model`、`quota`、`context_used`、状态文件、`status.json` 写入、`note_native`）挪进这个 crate，主程序也依赖它，逻辑和测试只留一份。
     - `scrub_emails` 的规则保持不变。
     - 预计每次约 10 ms CPU。
4. **前台显示工作中的 Agent 时 CPU 偏高**（B3）
   - 现象：显示一个正在工作的 droid，CPU 多出约 4.2%；三个 Agent 时平均每个多 1.46%。
   - profile：主线程约 4% 在 gpui 的 `Window::draw`。终端每出一帧，整个窗口的元素树都重绘一遍；热点里没有 mod 或 JS 代码。
   - 待确认：原版 herdr 布局（同一个程序）是否同样如此，先测基线再决定改法。
   - 可能的改法：侧栏和抽屉做成缓存视图，或缩小 `cx.notify` 的影响范围，或给终端触发的重绘限帧。
5. **空闲内存多出约 15 MB**
   - 现象：S0 的 RSS 从 49–55 MB 涨到 63–74 MB。
   - 待查：用 `vmmap --summary` / `footprint` 比较原版布局和 Steer 布局，看是 mod 的 JS 堆、字体图集还是 kit 新加的缓存（忽略目录、`ls-files`、每个 mod 的监听）。
6. **其他观察**
   - 一个 Agent 播放动画时，20 秒内创建了约 150 个短命的 CVDisplayLink 线程，影响不大。
   - 提示音 `afplay` 每分钟约 3 次，每次约 0.1 s CPU。

## 不是 Steer 的开销

这些是各 CLI 或用户全局工具自己的，Steer 没有改动：

- agy 带着用户全局安装的 adeck-lite hooks，每分钟约 110 个 sh。
- LCU 的 Antigravity 适配器每次运行 node 约 0.44 s CPU。
- Devin 每执行一条 shell 命令，顺带跑 4 次 `git rev-parse`。没有开关，跟着工作量走，不是后台轮询，决定不处理。
