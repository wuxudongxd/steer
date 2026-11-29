---
# Steer 设计令牌 v0（2026-11-28）
# 格式参照 DTCG 2025.10：$type / $value / $description；别名用 {path}。
# 深浅两套共用同一组语义名，只换取值。界面代码只能引用这里的语义名，禁止写裸色值和裸像素。
$schema: https://www.designtokens.org/schemas/2025.10/format.json
meta:
  name: Steer
  version: 0.4.0
  look: raycast
  appearance: [light, dark]   # 默认跟随系统
  inputs:                     # 主题生成器的 3 个输入（见「颜色 · 生成方式」）
    base: { $type: color, $value: "#101114", $description: 深色基底；浅色版由同一色相推导 }
    accent: { $type: color, $value: "#ff6363", $description: 珊瑚红，只做点缀 }
    contrast: { $type: number, $value: 1.0, $description: 1.0 = 默认；调高时所有文字与分割线加深 }

color:
  # —— 与 gpui-base ColorToken 对齐的 18 个角色 ——
  background:            { $type: color, $value: { dark: "#07080a", light: "#e9e9ec" }, $description: 窗口底色（侧栏、图标栏直接坐在上面） }
  foreground:            { $type: color, $value: { dark: "#ededef", light: "#16161a" }, $description: 主要文字 }
  surface:               { $type: color, $value: { dark: "#101114", light: "#ffffff" }, $description: 浮起的卡片：终端区、右侧抽屉 }
  surface_foreground:    { $type: color, $value: "{color.foreground}" }
  primary:               { $type: color, $value: { dark: "#ededef", light: "#16161a" }, $description: 主按钮底色（Raycast：黑底白字 / 白底黑字） }
  primary_foreground:    { $type: color, $value: { dark: "#07080a", light: "#ffffff" } }
  secondary:             { $type: color, $value: { dark: "#17181c", light: "#ffffff" }, $description: 次按钮、卡片内的元素 }
  secondary_foreground:  { $type: color, $value: "{color.foreground}" }
  muted:                 { $type: color, $value: { dark: "rgba(255,255,255,0.05)", light: "rgba(0,0,0,0.04)" }, $description: 输入框、分段控件的底 }
  muted_foreground:      { $type: color, $value: { dark: "#808088", light: "#67676f" }, $description: 次要文字（时间、分组名、提示）；对窗口底 ≥ 4.5:1 }
  accent:                { $type: color, $value: { dark: "#ff6363", light: "#bf2f36" }, $description: 强调色，只用于角标、选中指示等点缀 }
  accent_foreground:     { $type: color, $value: "#ffffff" }
  destructive:           { $type: color, $value: { dark: "#ff7a7a", light: "#c8353a" } }
  destructive_foreground: { $type: color, $value: "#ffffff" }
  border:                { $type: color, $value: { dark: "rgba(255,255,255,0.08)", light: "rgba(0,0,0,0.10)" }, $description: 1px 清晰细线（浅色压住白卡边缘、不靠模糊阴影） }
  input:                 { $type: color, $value: { dark: "rgba(255,255,255,0.14)", light: "rgba(0,0,0,0.16)" }, $description: 控件描边、强分割 }
  ring:                  { $type: color, $value: { dark: "#8fb8ff", light: "#2160c4" }, $description: 键盘焦点环 }
  selection:             { $type: color, $value: { dark: "rgba(143,184,255,0.25)", light: "rgba(33,96,196,0.18)" } }

  # —— Steer 扩展 ——
  secondary_text:        { $type: color, $value: { dark: "#9c9ca3", light: "#5a5a63" }, $description: 第二级文字（三级文字角色：foreground / secondary_text / muted_foreground） }
  raised:                { $type: color, $value: { dark: "#202127", light: "#f2f2f4" }, $description: 浮层（secondary 底）里的按钮、代码块底；比浮层高一级，深色里不与浮层同色 }
  hover:                 { $type: color, $value: { dark: "rgba(255,255,255,0.05)", light: "rgba(0,0,0,0.04)" } }
  active:                { $type: color, $value: { dark: "rgba(255,255,255,0.08)", light: "rgba(0,0,0,0.065)" }, $description: 选中行、选中的图标按钮 }
  link:                  { $type: color, $value: { dark: "#8fb8ff", light: "#2160c4" }, $description: 终端与界面里的路径、链接；不用强调色 }
  status:
    working:             { $type: color, $value: { dark: "#6fa8ff", light: "#2160c4" }, $description: 运行中 ● }
    blocked:             { $type: color, $value: { dark: "#ffb35c", light: "#945800" }, $description: 待确认 ◆ }
    done:                { $type: color, $value: { dark: "#59d499", light: "#116f47" }, $description: 完成 ✓ }
    idle:                { $type: color, $value: "{color.muted_foreground}", $description: 空闲 ○ }
  diff:
    add:                 { $type: color, $value: { dark: "#59d499", light: "#116f47" } }
    add_bg:              { $type: color, $value: { dark: "rgba(89,212,153,0.10)", light: "rgba(17,111,71,0.08)" } }
    del:                 { $type: color, $value: { dark: "#ff7a7a", light: "#c8353a" } }
    del_bg:              { $type: color, $value: { dark: "rgba(255,122,122,0.10)", light: "rgba(200,53,58,0.08)" } }
  search_hit:            { $type: color, $value: { dark: "rgba(255,179,92,0.28)", light: "rgba(255,179,92,0.35)" }, $description: 搜索命中高亮 }
  badge:
    bg:                  { $type: color, $value: { dark: "rgba(255,99,99,0.14)", light: "#bf2f36" } }
    fg:                  { $type: color, $value: { dark: "#ff6363", light: "#ffffff" } }

spacing:   # 4px 栅格，与 gpui-base 七档一致
  xxs: { $type: dimension, $value: 2px }
  xs:  { $type: dimension, $value: 4px }
  sm:  { $type: dimension, $value: 8px }
  md:  { $type: dimension, $value: 12px }
  lg:  { $type: dimension, $value: 16px }
  xl:  { $type: dimension, $value: 24px }
  xxl: { $type: dimension, $value: 32px }

radius:
  none: { $type: dimension, $value: 0px }
  sm:   { $type: dimension, $value: 4px,  $description: 标签、角标、行内代码 }
  md:   { $type: dimension, $value: 8px,  $description: 按钮、输入框、列表行 }
  lg:   { $type: dimension, $value: 12px, $description: 浮起的卡片（终端区、抽屉、文件卡） }
  full: { $type: dimension, $value: 9999px }

typography:
  sans: { $type: fontFamily, $value: ["-apple-system", "Inter", "PingFang SC", "sans-serif"] }
  mono: { $type: fontFamily, $value: ["JetBrains Mono", "SF Mono", "Menlo", "monospace"] }
  xs:      { $type: typography, $value: { fontSize: 11px, lineHeight: 16px, fontWeight: 400 }, $description: 角标、提交哈希；仅限数字与代码 }
  sm:      { $type: typography, $value: { fontSize: 12px, lineHeight: 18px, fontWeight: 400 }, $description: 次要信息下限 }
  md:      { $type: typography, $value: { fontSize: 13px, lineHeight: 20px, fontWeight: 400 }, $description: 界面正文 }
  lg:      { $type: typography, $value: { fontSize: 14px, lineHeight: 22px, fontWeight: 600 }, $description: 面板标题 }
  mono_md: { $type: typography, $value: { fontSize: 12.5px, lineHeight: 20px, fontWeight: 400 }, $description: 终端、Diff、路径 }

size:
  row:          { $type: dimension, $value: 36px, $description: 会话行、列表行 }
  control:      { $type: dimension, $value: 30px, $description: 搜索框、分段控件 }
  button:       { $type: dimension, $value: 28px }
  header:       { $type: dimension, $value: 44px, $description: 顶栏、抽屉标题栏 }
  sidebar:      { $type: dimension, $value: 232px }
  drawer:       { $type: dimension, $value: 360px }
  rail:         { $type: dimension, $value: 40px }
  rail_button:  { $type: dimension, $value: 30px }
  window_gap:   { $type: dimension, $value: 8px, $description: 浮起卡片与窗口边缘、卡片之间的间隙 }
  icon:         { $type: dimension, $value: 16px, $description: 图标栏；行内图标 13–14px }

elevation:
  card:
    dark:  { $type: shadow, $value: "0 0 0 1px {color.border}, 0 8px 24px rgba(0,0,0,0.35)" }
    light: { $type: shadow, $value: "0 0 0 1px {color.border}, 0 4px 16px rgba(0,0,0,0.06)" }

motion:
  ease_out: { $type: cubicBezier, $value: [0.23, 1, 0.32, 1] }
  fast:     { $type: duration, $value: 120ms, $description: 悬停、按压的颜色变化 }
  panel:    { $type: duration, $value: 200ms, $description: 抽屉展开、浮层出现 }
  exit:     { $type: duration, $value: 140ms, $description: 退出比进入短 }
---

# Steer 设计规范

> 写界面之前先读完本文件。令牌在上方 YAML 里；正文说明为什么这样定、怎么用。
> 本文件只约束视觉与交互；功能取舍以 `artboard/steer-workbench-ia` 的已定轮次为准。

## 1. 概述

Steer 是给自己用的 Agent 开发工作台：中间是真终端，里面跑 Antigravity、Claude Code、Codex、Factory droid、Devin 这些 CLI Agent；外壳负责找会话、看状态、审改动。

三条原则：

1. **终端是主角，外壳要安静。** 主窗口大部分面积属于终端。外壳只用中性灰、1px 细线和一种强调色；任何外壳元素都不该比终端里的内容更抢眼。
2. **看得见状态，不必记快捷键。** 所有操作都能用鼠标一步完成；快捷键只是加速，不是唯一入口。
3. **只用 CLI 自己给的数据。** 不为显示信息额外请求任何服务；CLI 没给的就不显示。

质感参照 Raycast：近黑 / 浅灰的窗口底上，终端区和右侧抽屉是浮起的卡片，靠极淡描边和柔和阴影分层。

## 2. 颜色

### 2.1 角色

- **三级文字**：`foreground`（主要）、`secondary_text`（第二级）、`muted_foreground`（时间、分组名、提示）。不要再造第四种灰。
- **一种强调色**：`accent` 珊瑚红只用于角标、少量选中指示。不用于路径、链接、正文、大面积背景。路径和链接用 `link`。
- **主按钮**：`primary` 是「黑底白字（亮色）/ 白底黑字（深色）」，不是强调色。每个视图最多一个主按钮。
- **表面层级**：`background`（窗口）→ `surface`（浮起卡片）→ `secondary`（卡片内的卡片；对话框、窗口、菜单这些浮层也用它）→ `raised`（浮层里的按钮、代码块）。深色靠表面明度和描边分层，不靠加重阴影。

### 2.2 状态色

| 状态 | 令牌 | 形状 | 用在哪 |
|---|---|---|---|
| 运行中 | `status.working` | ● 实心圆 | 会话行、状态栏 |
| 待确认 | `status.blocked` | ◆ 菱形 | 会话行、收件箱、「待确认」文字 |
| 完成 | `status.done` | ✓ 对勾 | 会话行 |
| 空闲 | `status.idle` | ○ 空心圆 | 会话行 |

- 状态必须 **颜色 + 形状** 双编码，色弱也能分辨。
- 状态色与强调色色相差 ≥ 15°。
- 选中行若底色接近某状态色，状态点改用前景色，不能消失。

### 2.3 对比度（已校验，见附录）

- 正文与次要文字对其所在底色 ≥ 4.5:1；图标与 1px 有意义的边界 ≥ 3:1。
- 亮色版的状态色、强调色、链接都已加深到 ≥ 4.3:1（窗口底）/ ≥ 5.2:1（卡片底）。
- 角标：深色用淡底红字，亮色用实心红底白字（淡底红字在浅灰上只有 4.1:1）。

### 2.4 生成方式

主题由三个输入推导：`meta.inputs.base`、`accent`、`contrast`。生成器在感知均匀的色彩空间（OKLCH）里，从基色推出窗口、卡片、三级文字、细线；从强调色推出角标和状态色的相对位置；`contrast` 统一调节文字与细线深浅。v0 的取值是手工按 Raycast 样张定的，生成器实现后要能复现这些值；个别令牌允许手工覆盖，但覆盖必须写在本文件里。

## 3. 排版

- 字体：西文和数字用系统字体 / Inter，中文用 PingFang SC；终端、Diff、路径、哈希用等宽字体。
- 字阶只用五档：`xs` 11 / `sm` 12 / `md` 13 / `lg` 14 / `mono_md` 12.5。字重只用 400 和 600。
- **业务信息不小于 12px**；11px 只给角标数字和提交哈希。
- 中文不加负字距；中英文、数字之间留半角空格（「上下文 34%」「3 个文件」）。
- 变化的数字（时间、计数、百分比、行数）用等宽数字，同一屏格式统一。
- 标签、按钮、标题末尾不加句号；不用全大写、不用斜体强调。

## 4. 布局

```
┌ background ───────────────────────────────────────────────────────────┐
│ 侧栏 248            │ 终端卡片（surface, radius.lg）     │ 抽屉 360  │图标│
│ ● ● ●           +   │ 顶栏 44：分支 · 任务名 · t4       │ 标题栏 44 │栏  │
│ [搜索会话]          │                                   │           │40  │
│ [收件箱 2|工作区]   │   CLI 自己的界面与输入行          │  面板内容 │    │
│ 项目分组 / 会话行   │                                   │           │    │
│                     │ CLI 状态栏（统一样式）            │  底部操作 │    │
│ ⚙                   │                                   │           │ ▣  │
└───────────────────────────────────────────────────────────────────────┘
```

- 卡片与窗口边缘、卡片之间的间隙都是 `size.window_gap`（8px）。
- **顶栏只放面包屑**：分支 · 任务名 · 终端编号；子会话前加父会话编号（`t4 › worktree/ui-kit-badge · 实现 Badge 组件 t8`）。不放项目名（侧栏分组已显示），不放按钮。
- **侧栏**从上到下：红绿灯与「+」→ 会话搜索 → 收件箱 / 工作区切换 → 会话树 → 底部只有设置。侧栏不显示额度。
- **右侧图标栏**只有三个面板：变更、文件、会话信息；底部是收起抽屉。
- **设置**占满整个窗口：左栏换成「返回会话 + 搜索设置 + 分类」，右侧卡片是分组表单（标题 + 一行说明 + 设置项卡片）。
- 间距只取 `spacing` 七档；组间距至少是组内的 2 倍；同一列表的行高、内边距一致。

## 5. 形状与层级

- 圆角三档：`sm` 4（标签、角标）、`md` 8（按钮、输入、行）、`lg` 12（浮起卡片）。嵌套时外圆角 = 内圆角 + 内边距，内圆角不小于 4。
- 阴影只给真正浮起的弹窗与菜单（`elevation.card`）；主工作区的平面卡片（终端区、右侧抽屉）靠表面明度差与清晰 1px `border` 分层，不加外扩模糊阴影，避免在 8px 缝隙里发糊叠加；行、按钮、输入框不加阴影。
- 分割用 1px `border`；强分割（控件描边）用 `input`。

## 6. 动效

按 **使用频率** 决定，不是哪里都动：

| 频率 | 例子 | 规则 |
|---|---|---|
| 每天上百次 | 切会话、键盘操作、搜索过滤、图标栏切面板 | **不做动画**，即时切换 |
| 每天几十次 | 悬停、按压 | 只做颜色/底色变化，`motion.fast` 120ms |
| 偶尔 | 抽屉收起展开、浮层、启动卡片 | `motion.panel` 200ms + `ease_out`；退出 `motion.exit` 140ms |
| 罕见 | 首次引导 | 可以更丰富，但不超过 400ms |

- 只动透明度和位移；不动宽高、不做循环动画（运行中状态点也不呼吸、不闪）。
- 浮层从触发点展开；按压缩放 0.97。
- 提供应用内「减少动态效果」开关，打开后所有动画变为即时。

## 7. 组件

所有组件在 `steer-kit` 里实现，基于 gpui-base 的行为原语；界面代码只用 steer-kit 组件，不手写一次性样式。

### 7.1 通用组件

按钮（主 / 次 / 图标）、输入框、搜索框、分段控件、标签页、列表行、卡片、浮层、菜单、提示、空状态、命令面板。

### 7.2 Agent 专用组件

| 组件 | 要点 |
|---|---|
| 状态徽章 | 四态，颜色 + 形状；尺寸 10px |
| Agent 标识 | 18px 方框单字母：A Antigravity · C Claude Code · X Codex · D droid · V Devin |
| 会话行 | 状态 · 标识 · 标题 · 右侧元信息；高 `size.row`；命中内容时变两行，片段在行内。元信息优先级：「待确认」>「已完成」> 终端编号（运行中显示 `t4`）> 相对时间（已结束） |
| 终端编号 | herdr 终端地址（`t4`、`t6`…），等宽小号、`muted_foreground`；出现在面包屑末尾、运行中的会话行、协作记录与命令预览，便于对照 `hc` 命令与 `<hc from>` 消息 |
| 归档会话行 | 前置「恢复」图标 + 右侧「恢复」小按钮；文字用 `secondary_text` |
| 会话搜索 | 侧栏顶部；同时搜收件箱和工作区；搜索时分段控件换成「搜索结果 · N 个会话」；标题命中高亮，内容命中显示以命中词为中心的片段，从标点或词边界截断 |
| 收件箱卡片 | 只收「待确认」与「已完成」的会话；待确认的卡片直接写出 Agent 在问什么 |
| 批准条 | 允许一次 / 始终允许 / 拒绝；显示作用范围 |
| Diff 块 | 文件头（路径 + 增删数）、行号、增删底色；选中行「退回修改」，把批注发给当前会话 |
| 提交列表 | 提交说明 · 短哈希 · 作者 · 相对时间 · 增删数；最新一条实心圆点（中性色） |
| 文件树 | 固定宽度的改动标记位（M / A），子项缩进对齐父项名称；预览保留代码空白 |
| 会话信息卡 | 键值行；分组：Agent 与模型 / 子 Agent 汇总 / 协作记录 / 分支与目录；交接过的会话在 Agent 组下加「历史」，逐段列出 Agent · 时间段 · 轮数 |
| 子 Agent 汇总卡 | 「子 Agent N」+ 运行中 / 待确认 / 已汇报 计数 + 一行当前协作规则 |
| 子会话视图 | 点子 Agent 行进入：面包屑带父会话编号；会话信息显示父会话（可点回）、任务、汇报方式、权限、分支；底栏「关闭」+ 主操作「中断当前轮」 |
| 变更范围 | 变更面板标签页下一排分支选择：当前会话分支 + 各可写子 Agent 的 worktree（带终端编号）；切换后文件列表、「未提交 N」与底栏一起换；进入子会话时自动选中它的分支 |
| 终端状态栏样式 | `● 状态 │ 模型 · 努力程度 │ Context N% │ 5h N% · 7d N%`；分支已在面包屑显示，状态栏不重复；字段名统一用短英文（Context、5h、7d），不与中文混写；由各 CLI 自己渲染，宽度不够依次省略：额度 → 上下文 → 努力程度 |
| 启动卡片 | 选 Agent 预设 + 「新建独立 Worktree 隔离运行」 |
| 图标栏 + 抽屉 | 40px 图标栏、360px 抽屉；当前面板按钮用 `active` 底；面板主操作固定在底栏，内容区滚动 |
| 子 Agent 行 | 挂在父会话下，左侧 1px 连接线；右侧状态文字（「待确认」「已汇报」）或终端编号 |
| 协作记录 | 会话信息里的时间线：时间 · 状态 ·「委派 / 汇报 / 待确认」一句话，带子 Agent 终端编号，附产出文件链接 |
| 委派卡片 | 低频兜底，入口在会话信息底栏「…」菜单。角色模板 · Agent · 任务 · 权限（只读 / 可写）· 目录（当前 / 新建 worktree）· 机器；「完成或受阻时向 t4 汇报」默认勾选；选「可写 + 当前 worktree」时显示冲突警告（`status.blocked` 色单行），建议新建 worktree；底部显示「执行命令」 |
| 交接卡片 | 标题「交接给另一个 Agent」，副标题显示当前 Agent 与额度；接手 Agent · 接手前先读（完整历史：来源 · 轮数 · token 估算 / 当前改动 / 协作记录）· 窗口是否装得下的一行判断 · 读完之后「先复述，等你确认再继续」· 补充说明 · 一行说明「仍是 t4 这个会话…原会话保留，可交回」；底部显示「执行命令」 |
| 交接记录 | 终端顶部一行 `hover` 色分隔：「22:58 由 Antigravity 交接给 Claude Code · 原会话已保留」；协作记录同时加一条 |
| 协作规则卡片 | 允许调用的 Agent（多选）· 同时运行上限（步进器）· 默认权限 · 可写须新建 worktree · 汇报 · 进收件箱；底部预览注入给主 Agent 的原文 |
| 设置项 | 一行：标题（+ 一行说明）左，控件右。控件只用开关、分段控件、下拉、步进器、路径框、多选标签六种 |
| 标签 | 等宽小号文字、`hover` 底、`radius.sm`；末尾虚线「+ 标签」 |
| 机器标记 | 项目分组名后 `server` 图标 + 机器名，`muted_foreground` |

### 7.3 herdr 协作能力的呈现

| herdr 能力 | 界面 |
|---|---|
| 父子终端树 | 会话树里的子 Agent 行 |
| `hc run` 委派 | 主要由主 Agent 按协作规则自己调用；人工委派卡片是低频兜底，入口在「…」菜单 |
| 角色模板（`~/.config/herdr-core/templates/*.md`） | 委派卡片的「角色」；设置页图形化管理；首次启动内置 reviewer / simplifier / implementer |
| `hc send` 汇报、`<hc from=…>` 通知 | 协作记录；「待确认」进收件箱 |
| `hc read` / `hc send` / `hc put` | 交接：导出会话存档里的完整历史，在原终端位置启动接手方并下发阅读与复述指令 |
| `draft_wait` 输入保护 | 无界面，herdr 自动处理（你正在输入时，子 Agent 的消息不会插进输入框） |
| `events.subscribe` | 无独立界面，驱动所有状态、收件箱与协作记录，不轮询 |
| `hc label` 标签 | 会话信息里的标签行；侧栏搜索可按标签筛选；Agent 也可自行打标签 |
| `doc.get` / `doc.set` | 不单独呈现：Steer 用它持久化协作记录与交接索引（重启不丢、跨机器可见）。`hc` 命令行没有对应命令，Agent 无法直接写，因此不做成共享任务板 |
| `machine.*` | 分组上的机器标记；委派卡片的「机器」 |

- 所有「委派 / 交接」都在卡片底部显示将执行的命令，让人知道背后发生了什么，也方便以后自己在终端里用。
- 启动主会话时注入协作规则（设置 → 协作规则；单个会话可在「…」菜单另设），内容包括：先运行 `hc --skill`；可调用哪些 Agent、同时最多几个；子 Agent 默认只读，可写时先 `git worktree add` 新建 worktree；完成或受阻时 `hc send` 汇报。Claude Code / droid 用 `--append-system-prompt`，只对当次会话生效，不改全局配置。

### 7.5 工作流：Agent 调度，人负责确认与纠偏

1. 人启动一个顶层任务（选 Agent、是否新建 worktree）。
2. 主 Agent 按注入的协作规则自己用 `hc run --bg` 并行调用子 Agent（例如 Claude Code 调多个 Codex 分别写测试、实现组件），子 Agent 挂在父会话下。
3. 子 Agent 完成或受阻时向父会话汇报；需要人决定的进收件箱，标为「待确认」。
4. 人只在这些地方介入：回答「待确认」；进入子会话中断当前轮或关闭跑偏的子 Agent；按分支审阅改动、退回修改、暂存并提交；额度不足或模型受阻时交接；调整协作规则。
5. 合并交给外部工具；界面不提示这一点。

### 7.6 交接与会话存档

- **交接 = 同一会话换 Agent**：会话行、终端编号、分支、目录、子 Agent 都不变，只换 Agent 标识；原 Agent 的会话保留，额度恢复后可交回。
- **接手方先读完整历史，不只读摘要**：导出会话存档到 `.steer/sessions/<终端>/history.md`；接手方读完后复述目标、已定决定、用户纠正、已完成和未完成事项，**等人确认后才继续**。历史超出接手方窗口时，默认分段读完并记笔记，并在交接卡片上提示。
- **会话存档**：Steer 在本机另存一份完整对话（默认 `~/.local/share/steer/sessions`），按 Agent 分段，每段记录 CLI、原生会话 ID、时间段和轮数；每轮结束从各 CLI 的本地记录增量导入，统一格式。来源（已核实可读，均未加密）：

| CLI | 本地记录 | 备注 |
|---|---|---|
| Claude Code | `~/.claude/projects/*.jsonl` | |
| Codex | `~/.codex/sessions/**/rollout-*.jsonl` | |
| droid | `~/.factory/sessions/**/*.jsonl` | |
| Devin | `~/.local/share/devin/cli/sessions.db` | SQLite，消息为 JSON |
| Antigravity | `~/.gemini/antigravity-cli/conversations/*.db` | SQLite + protobuf，格式未公开；读取失败时用 herdr 终端输出兜底 |

- **记忆系统扩展点（一期不实现）**：存档格式统一、带来源与原生会话 ID，并在每轮结束、交接完成时发出事件；以后接 Nowledge Mem 这类记忆系统，只需读存档、订阅事件，不改核心逻辑。设置 → 会话存档里先保留一行灰显入口。

### 7.7 设置

分类：通用（主题、界面字号、启动恢复、通知——默认只为「待确认」发）· Agent（默认 Agent；自动发现的 CLI 列表：路径、版本、状态栏接入方式；单个 CLI 的默认模型、默认努力程度、额外参数；Antigravity 启动路径锁定为 PinGate 脚本）· 协作规则 · 交接 · 项目与 worktree（项目列表与机器、worktree 位置、默认基于、清理、外部编辑器与合并工具）· 终端（字体、字号、行高、回滚、光标、选中即复制、Option 作 Meta）· 会话存档（位置、保留时长、导入来源状态、记忆系统预留）。不提供快捷键设置，快捷键用默认值。

### 7.4 四种状态

每个视图都要画出并实现四态：**正常、加载中、出错、空**。空状态写清楚是什么空、给一个主操作（例如「还没有会话 · 新建任务」）。

## 8. 文案

- 简体中文，直接说事实；不写欢迎语、不用感叹号、不用「赋能」「无缝」之类的词。
- **界面上不出现说明性文字**（例如「合并请在外部编辑器完成」）。需要解释的，放进帮助或空状态。
- 提示文字只写动作对象：「搜索会话」「搜索文件名或内容」。
- 数字带单位和参照：「上下文 34%」「领先 2 个提交」「3 个未暂存」「86 轮」。
- 用规范术语，不用口语或生造词：

| 用 | 不用 |
|---|---|
| 委派 | 派给、分派 |
| 交接 | 转手、甩给 |
| 退回修改 | 打回 |
| 恢复（会话） | 唤醒、复活 |
| 待确认 | 等你、卡住 |
| 已完成 / 已汇报 | 待查看、已回报 |
| 可写 / 只读 | 可改文件 |
| 当前 / 新建 worktree | 同一 / 新 worktree |
| 关闭（会话） | 结束、杀掉 |
| 接手 / 复述 | 接管、总结一下 |

- 示例数据用真实项目与真实任务（steer、pingate、CF-Server-Monitor 等），任务名写成「对象 + 动作 / 目标」，不超过侧栏一行宽度。

## 9. 数据与隐私

- 状态栏、额度、上下文、模型都只来自各 CLI 自己的状态栏接口或本地文件；**不额外请求任何服务，不轮询**。
- CLI 没提供的数据就不显示（例如 devin 没有状态栏接口，保留其原生样式）。
- 不显示、不记录账号邮箱等身份字段。
- 会话存档只读各 CLI 的本地文件，存在本机；不上传，不调用任何模型。
- 努力程度、额度的来源：Antigravity `model.effort`、droid `reasoning_effort`、Claude Code `effort.level` 与 `rate_limits.five_hour / seven_day`；Codex 待核实，未核实前不显示。

## 10. 该做 / 不该做

**该做**
- 只用本文件的语义令牌和 steer-kit 组件
- 状态用颜色 + 形状
- 每个视图四态齐全
- 改完界面后完整截图（深浅两套、受影响的每个状态）再提交

**不该做**
- 裸色值（`#xxxxxx`）、裸像素、一次性的圆角和间距
- 用强调色写路径、链接或正文
- 顶栏放按钮；侧栏放额度；界面上写说明文字
- 循环动画、给高频操作加动画
- 为了显示信息去请求外部服务
- 交接只给摘要、让接手方直接开工
- 把子 Agent 的委派做成主操作（应由主 Agent 调度）

## 11. 检查

提交界面改动前：

1. 扫描界面代码：不得出现裸色值、非令牌像素值（脚本待实现，见 `steer-kit` 计划）。
2. 对比度：新增颜色组合必须重新计算（附录方法）。
3. 截图：`.artideck/tools/shot.sh <页面> <输出> '<参数>'`，深浅两套 + 受影响状态全部截图并逐张查看。
4. 对照本文件第 10 节逐条过一遍。

## 附录 A · 对比度校验记录（WCAG 2.x 公式）

| 组合 | 深色 | 亮色 |
|---|---|---|
| foreground / background | 17.1 | 14.9 |
| secondary_text / background | 7.3 | 5.6 |
| muted_foreground / background | 5.1 | 4.6 |
| muted_foreground / surface | 4.5 | 5.6 |
| link / background | 10.0 | 4.9 |
| status.blocked / background | 11.3 | 4.7 |
| status.done / background | 10.8 | 5.1 |
| accent / background | 6.9 | 4.7 |
| badge.fg / badge.bg | 5.9 | 5.7 |

## 附录 B · 与 gpui-base 的映射

gpui-base 的 18 个 `ColorToken` 与本文件 `color` 下前 18 个同名角色一一对应，经 `set_theme` 写入；`spacing` 七档与 gpui-base 默认值一致；`radius` 与 `typography` 按本文件覆盖。Steer 扩展令牌（`status`、`diff`、`link` 等）由 steer-kit 自己读取。

## 变更记录

- v0.4.0（2026-11-29）：新增工作流（主 Agent 按协作规则调度子 Agent，人负责确认与纠偏）、子会话视图、子 Agent 汇总卡、变更范围按分支切换、协作规则卡片；交接改为同一会话换 Agent，接手方先读完整历史并复述、等确认；新增会话存档与记忆系统扩展点；新增设置（七类，不含快捷键）；顶栏去掉项目名；状态栏改为英文字段名并加努力程度、去掉分支；去掉输入保护提示；手动委派降为「…」菜单里的兜底操作。

- v0.3.0（2026-11-29）：加入终端编号显示规则与术语表；状态文字统一为待确认 / 已完成 / 已汇报；委派卡片增加「可写 + 当前 worktree」冲突提示；移除共享任务板（hc 命令行无文档命令，Agent 无法写入），共享文档改作内部存储。
- v0.2.0（2026-11-28）：右侧面板定为变更 / 文件 / 会话信息；新增会话搜索；新增 herdr 协作组件（子 Agent 行、协作记录、共享任务板、派给、交接、暂存回报提示、标签、机器标记）。
- v0.1.0（2026-11-28）：首版。取值来自画板第 6 轮选定的 Raycast 样张；亮色版次要文字、状态色、强调色、链接为满足对比度而加深；角标深浅分设。
