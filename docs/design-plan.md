# 薪流（TickFlow）桌面实时工资工具 — 产品与技术设计方案

> **版本**：v1.1（设计已定稿）  
> **应用名称**：薪流 / `TickFlow`（包标识 `com.tickflow.app`，进程名 `tickflow.exe`）  
> **定位**：个人自用 + 架构清晰可扩展（面向未来开源/免费分发）的 Windows 桌面实时薪酬与考勤伴侣  
> **技术底座**：Tauri v2（Rust + TypeScript / React）+ 本地 SQLite  

---

## 1. 产品定位与核心原则

### 1.1 解决什么问题
市面上的“实时工资”浏览器扩展大多只是静态的“死工资除法器”——月薪除以固定工时，一遇到法定节假日调休、加班倍率、请假扣薪、出差补贴、绩效奖金提成或次月发薪账期就会失真。

本工具以**真实的考勤与薪酬账本引擎**作为内核，桌面悬浮窗跳动的数字只是最外层表现，背后严格跟随“今天实际上了什么班、处于什么状态、本周期有哪些变动收入、哪些往期工资尚未到账”动态演变。

### 1.2 四条不可逾越的隐私与体验红线
1. **严格纯离线、默认零主动联网**：所有薪酬、考勤、账本数据仅保存在本地 SQLite 中，不设账号体系、不后台上报任何统计或遥测数据。
2. **零侵入系统权限**：绝不截屏、不读取剪贴板、不记录键盘或鼠标输入内容、不扫描用户磁盘上的其他文件；仅读写自身数据目录与用户主动选择的备份/导出/图标文件。
3. **最小化系统状态感知**：仅检测“当前前台窗口是否全屏”用于自动隐藏悬浮窗，不记录、不保存、不上传窗口标题或内容。
4. **轻量常驻不打扰**：基于 Tauri v2 + Rust 构建，目标安装包 < 10MB、日常挂机内存占用低、CPU 极低占用，并内置完整的多层级低调防社死机制。

---

## 2. 核心计薪与账期引擎设计

### 2.1 关键名词与数值口径（对齐悬浮窗指标）

| 界面指标 | 精确定义与计算口径 |
| :--- | :--- |
| **今日已赚** | `今日底薪已计提部分 + 今日加班费已计提部分 - 今日扣薪请假折算 + 今日入账日结补贴`（精确到分展示，内部以分为单位高精度运算） |
| **每秒速率** | 当前有效计薪状态下的瞬时每秒收益（`当前小时薪 ÷ 3600`）。午休/未上班/已下班/无薪假时显示 `暂停中` 或 `+0.00 分/秒`；加班时自动乘以加班倍率 |
| **本期** | 当前计薪周期（如本月 1 日至月底，或自定义起止日如上月 26 日至本月 25 日）内，截至当前时刻累计已赚总额（已出勤底薪 + 加班费 + 本期已录入绩效/奖金/提成/补贴 - 请假扣款） |
| **待收** | **`未结清的往期计薪周期净额` + `本期累计已赚金额`**。适用于国内常见的“次月 10 日 / 15 日发上月工资”场景；到达发薪日后进入待核销态，用户收到实发工资后手动点击「确认已到账」完成核销，待收随即扣除上期金额 |
| **发薪日** | 距离下一个未结清发薪日的自然日倒计时（支持配置遇周末/法定节假日提前发薪的规则）；到达发薪日且尚未手动核销时显示柔和的 `待核销` 提示（不弹大窗防社死） |
| **今日摸鱼已赚** | 处于「带薪摸鱼/休息」状态期间累计产生的金额；该金额**包含**在“今日已赚”内，同时独立统计展示，提供情绪价值 |

### 2.2 生效日期版本化（Effective-Dated Salary Profile）
为了避免未来涨薪、调整作息或变更发薪日把历史月份账目全部算乱，薪酬配置采用**按生效日期版本化**：
- 每份薪资方案带 `effective_from`（如 `2026-01-01`），修改薪资时可选择「覆盖当前方案」或「从某日起作为新版本生效」。
- 计算任意一天的日薪、作息或加班规则时，引擎自动匹配 `effective_from <= target_date` 的最新版本。

### 2.3 日薪折算与变动项公式（MVP 范围）

1. **底薪与税费口径**：
   - 支持直接填写「预计每月到手底薪」（推荐，最直观）或填写「税前底薪 + 固定月度五险一金/个税扣减额」自动折算基准月薪 $M$。
2. **日常底薪平摊（确保满勤 = 月薪）**：
   - 设当前计薪周期内**应计薪工作日总数**为 $D_{\text{work}}$（正常工作日 + 调休补班日 + 带薪法定节假日，默认按当月实际应出勤/带薪工作日计，支持用户开关“法定节假日是否算作底薪分摊日”）。
   - 每日基准底薪：
     $$S_{\text{day}} = \frac{M}{D_{\text{work}}}$$
   - 正常出勤小时薪（设每日标准工时为 $H_{\text{std}}$，默认 8.0 小时）：
     $$S_{\text{hour,base}} = \frac{S_{\text{day}}}{H_{\text{std}}}$$
3. **加班与请假折算基数（可独立配置）**：
   - 允许用户选择折算基数模式：
     - **法定 `21.75` 天模式**（国内劳动法常用）：$S_{\text{day,law}} = M / 21.75$，$S_{\text{hour,law}} = S_{\text{day,law}} / H_{\text{std}}$
     - **跟随当月工作日模式**：直接使用 $S_{\text{day}}$ 与 $S_{\text{hour,base}}$
   - **加班支持 4 种结算类型 + 常用加班模板**：
     - 工作日加班（默认 `1.5x`）
     - 休息日加班（默认 `2.0x`）
     - 法定节假日加班（默认 `3.0x`）
     - 自定义固定加班时薪 / 仅记入**调休时长池**（不直接增加货币金额，累计可调休小时数）
     - **常用加班模板（适配偶发固定时段加班，如每月随机 2～3 天 19:00–23:00）**：支持预设多条加班时段模板（名称、起止时间、默认倍率/调休模式、是否自动封顶结束），打通三种用法：
       1. *提前一键预约*：当天白天即可标记“今晚套用「晚间加班 19:00–23:00」”，到下班点先正常下班休息，19:00 自动进入加班跳钱，23:00 自动停止计费；
       2. *中途开启吸附 + 自动封顶*：晚间手动点悬浮窗加班按钮时，若处于模板时间段附近（如 19:15 才想起打开），提供极轻量气泡一键对齐从 19:00 起算并在 23:00 自动封顶停止（防忘记关机通宵误算）；
       3. *事后 1 秒补录*：在考勤日历点击往期任意一天，直接点模板快捷标签一键补齐整段加班记录并重算本期/待收。
   - **请假支持 4 种类型**：
     - 带薪假（年假 / 调休 / 婚产假等）：扣薪比例 `0%`（若为调休则扣减调休池余额）
     - 事假：按小时或半天/全天扣薪，默认扣薪比例 `100%`
     - 病假：自定义扣薪比例（如发 `80%`，即扣 `20%`）
     - 自定义无薪/折薪假
4. **奖金、绩效、提成与出差补贴（变动账本）**：
   - 以独立的 `ledger_entries` 账本条目挂靠到指定计薪周期（如“2026-12 绩效奖金”、“12月出差补贴 3 天 × ¥150”、“Q4 提成”）。
   - 支持设置为「实时计入本期/待收」或「指定发薪日单独入账（如年终奖单独发薪日）」。
5. **未来扩展预留（Architecture Hook）**：
   - `salary_profiles.pay_mode` 预留 `monthly | hourly | daily` 字段；
   - `shift_templates` 预留班次模板结构，未来迭代倒班（三班倒/大小周/做一休一）和纯时薪兼职时无需推翻现有表结构。

### 2.4 法定节假日与调休策略
- **内置离线日历**：程序内打包中国国务院公布的近几年法定节假日与调休补班规则 JSON（区分 `WORKDAY` / `WEEKEND` / `HOLIDAY_3X` / `MAKEUP_WORKDAY`）。
- **单日自由覆写**：用户可在主面板考勤日历上右键任意一天，将其覆写为“公司放假（带薪）”“调休补班”“正常工作日”或“3倍法定假日”。
- **零主动联网更新**：新年度调休表发布后，提供「手动导入本地 JSON 文件」以及「用户主动点击后拉取公开节假日源」两种方式，平时严格不发任何网络请求。

---

## 3. 运行状态机与实时跳动机制

### 3.1 半自动状态流转（作息表自动兜底 + 手动随时覆写）

```mermaid
stateDiagram-v2
    [*] --> OffDuty : 非工作时段 / 休息日
    OffDuty --> Working : 到达上班时间 / 手动点「上班」
    OffDuty --> Overtime : 非工作日手动点「加班」
    OffDuty --> OnLeave : 日历标记当日全天请假

    Working --> LunchBreak : 到达午休时间 / 手动点「午休」
    LunchBreak --> Working : 午休结束 / 手动点「恢复工作」

    Working --> Slacking : 手动点「摸鱼/休息」
    Slacking --> Working : 手动点「回到工作」

    Working --> OffDuty : 到达下班时间（默认自动下班） / 手动点「下班签退」
    OffDuty --> Overtime : 到达预约加班模板时段 / 手动点「加班」
    Working --> Overtime : 到达下班时间后手动切「加班」
    Overtime --> OffDuty : 到达模板封顶时间 / 手动点「结束加班」

    Working --> OnLeave : 手动标记临时请假（早退/半天假）
```

### 3.2 各状态计薪行为对照

| 状态 | 主金额是否跳动 | 速率倍率 | 额外统计与说明 |
| :--- | :---: | :---: | :--- |
| **工作中 (`WORKING`)** | 是 | `1.0x` | 正常累计今日已赚与有效工时 |
| **带薪摸鱼 (`SLACKING`)** | 是 | `1.0x` | 主金额照常跳动，同时独立累计“今日摸鱼时长 & 摸鱼收益” |
| **午休 (`LUNCH`)** | 否（暂停） | `0x` | 不扣薪、不跳动，视觉呈现柔和暂停态 |
| **加班 (`OVERTIME`)** | 是（若非转调休） | `1.5x / 2.0x / 3.0x` 或固定时薪 | 若设为“记入调休”，金额暂停但实时累计调休分钟数 |
| **请假 (`LEAVE`)** | 视假别 | 带薪 `1.0x` / 病假折算 / 事假 `0x` | 事假/病假按段扣减当日预计底薪 |
| **已下班 / 休息日 (`OFF_DUTY`)** | 否 | `0x` | 保留展示今日总已赚，点击加班可随时重启计费 |

### 3.3 防漂移与跨天/休眠补算算法
- **绝不依赖前端 `setInterval` 累加金额**（系统休眠、切后台降频都会导致越跑越偏）。
- **单一数据源 + 时间戳推导**：
  - Rust 后端维护当前有效会话起点 `segment_start_ts`、历史已完成段落汇总 `settled_cents` 和当前每秒速率 `rate_cents_per_sec`。
  - 实时金额严格等于：`settled_cents + (now_utc - segment_start_ts) * rate_cents_per_sec`（同时对常规底薪段落按该段上限封顶，避免超时自动流转前溢出）。
  - 前端每 1 秒（或 60fps 轻量插值）用 `requestAnimationFrame` / 100ms 刷新显示，电脑休眠唤醒后瞬间精准追平真实金额。
- **跨午夜加班处理**：若晚上 22:00 开始加班一直持续到次日 01:30，逻辑归属可按“班次起始日”记入前一天考勤，并在 00:00 自动无缝衔接而不重置画面体验。

---

## 4. 界面架构与视觉交互规范

采用 **「双窗口架构 + 悬浮窗三形态」**，平时桌面只保留极简小窗，不占任务栏，复杂操作全放进按需打开的主面板。

### 4.1 桌面悬浮窗（Widget Window）
- **窗口属性**：无边框、透明圆角、支持置顶（Always on Top）、不显示在任务栏（Skip Taskbar）、支持边缘磁吸、支持自定义透明度与“鼠标点击穿透（需按修饰键拖动）”开关。
- **视觉语言**：默认深色磨砂玻璃质感（Dark Glassmorphism），主金额强制启用 CSS `font-variant-numeric: tabular-nums` 等宽数字，防止跳动时字符左右抖动；支持浅色主题与少量低饱和强调色切换。

#### 三种悬浮形态（支持快捷键 / 右键一键切换）
1. **标准卡片态**（对标参考图，默认约 `360 × 136 px`）：
   - **左上**：日历图标（打开主面板考勤日历）、咖啡杯图标（一键切换/查看带薪摸鱼）
   - **右上**：最小化/收起到托盘按钮（`-`）
   - **中左**：状态胶囊（如绿色「工作中」/ 琥珀色「加班中」/ 蓝色「摸鱼中」/ 灰色「午休中」）+ 副标题（如 `工作日 · 今日已赚`）
   - **中右**：高对比超大实时金额（如 `¥24.42`）+ 右下小字速率（如 `每秒 +1.89 分`）
   - **左下汇总胶囊**：`待收 ¥1.9万` | `本期 ¥1.1万` | `发薪日 9 天`（悬停展示精确元角分）
   - **右下快捷状态栏**：菜单（打开主面板）、工作（播放三角）、加班（月亮）、午休（热气饭碗）、下班签退（门+箭头）、计时/摸鱼或伪装切换（时钟/图标）
2. **超窄迷你条态**（约 `220 × 36 px`）：
   - 单行灵动胶囊：状态绿点 + 实时金额 + 快速收起/展开按钮，适合贴在屏幕顶栏或任务栏上方。
3. **迷你音乐播放器伪装态**（与标准卡片或迷你条同尺寸）：
   - 切换后瞬间变为极简音乐播放器界面：虚拟专辑封面、柔和滚动的歌名（如 `Lo-Fi Study Beats - Focus Mix`）、静态/微动进度条、上一首/播放暂停/下一首按钮。
   - **隐秘交互**：播放/暂停键实际仍可映射为“工作/暂停”切换（或仅作纯伪装），悬停/双击特定区域或按快捷键切回真实视图。

### 4.2 独立主面板窗口（Dashboard Window）
点击悬浮窗的日历/菜单图标或托盘菜单时创建/显示，关闭时销毁或隐藏以释放内存。包含 5 个清晰标签页：
1. **概览与今日时间轴**：展示今日各状态时间段（工作/午休/摸鱼/加班）的可视化横条，支持一键微调起止时间或补打卡。
2. **考勤日历**：月视图展示每日类型（工作日/法定3倍/调休/休息）、当日已赚与加班/请假标签；点击任意日期打开侧边抽屉，支持补录加班、请假、出差、覆写当日类型。
3. **收入与账本**：录入奖金、绩效、提成、补贴等变动项；按计薪周期查看「历史工资单」与「手动核销台」（发薪日后核对系统估算值，支持按估算直接核销或录入实际银行卡实发金额对账，点击「确认已到账」扣减待收）；提供简单的月度趋势与摸鱼统计图。
4. **薪酬与作息方案**：管理底薪、计薪周期、发薪日、折算基数（21.75 / 当月工作日）、作息时间段、加班倍率与调休池，支持添加“新版本生效日期”应对涨薪。
5. **低调隐私与系统设置**：集中配置四层防社死开关、老板键、托盘图标伪装、全屏避让、防共享屏幕捕获、主题透明度、开机自启以及数据备份/导出。

### 4.3 首次启动 3 步引导（Onboarding）
为了让工具日后分享给他人时 30 秒就能跑起来：
1. **填薪资与发薪日**：月到手底薪、每月计薪起止日与发薪日；
2. **选常用作息**：预设 `9:00-18:00`（含午休）等常见模板，支持一键微调；
3. **选低调偏好**：勾选是否开启全屏避让、防共享屏幕捕获和开机自启。完成后立即弹出跳动中的悬浮窗。

---

## 5. 低调防社死与 Windows 底层实现方案

本部分全部放在 **Tauri Rust 后端**通过官方 `windows` crate 直接调用标准 Win32 API 实现，零第三方钩子或侵入式驱动。

### 5.1 全屏自动避让
- **机制**：后台轻量轮询（每 `500ms ~ 1000ms` 检查一次，开销近乎为零）：
  1. 调用 `SHQueryUserNotificationState`：若返回 `QUNS_BUSY` / `QUNS_RUNNING_D3D_FULL_SCREEN` / `QUNS_PRESENTATION_MODE`，直接判定为全屏/演示状态。
  2. 补充兜底：获取 `GetForegroundWindow()` 的 `GetWindowRect` 与所在显示器 `MonitorFromWindow` + `GetMonitorInfoW` 的 `rcMonitor` 比对，排除桌面壳层（`Progman` / `WorkerW`）和自身窗口，覆盖无边框全屏游戏及浏览器全屏视频。
- **行为**：检测到全屏时仅进入「自动隐藏态」（不覆盖用户手动收进托盘的锁定态），退出全屏后平滑恢复显示。

### 5.2 四层低调开关与防误触还原

| 层级 | 功能 | Windows / Tauri 实现方式 |
| :--- | :--- | :--- |
| **第一层：一键收托盘** | 全局老板键（如 `Alt + Shift + H`）或点右上角 `-` 秒收进系统托盘 | `tauri-plugin-global-shortcut` 注册系统快捷键，调用 `window.hide()` |
| **防误触还原** | 收进托盘后，**单击托盘或误触一次快捷键不会弹出**；必须 **400ms 内连按两次老板键** 或 **双击托盘图标** 才恢复显示 | Rust 状态机记录 `hidden_by_boss_key: bool` 及 `last_trigger_instant`；托盘仅响应 `TrayIconEvent::DoubleClick`（单击屏蔽或仅弹中性菜单） |
| **第二层：播放器伪装** | 一键将悬浮窗切换为迷你音乐播放器皮肤 | 前端切换渲染模式并同步调整无边框窗口尺寸，支持独立快捷键（如 `Alt + Shift + M`） |
| **第三层：金额隐藏脱敏** | 金额替换为 `¥ ••••` / `工作中 · 已持续 3h 20m`，防止旁人瞄到具体数字 | 状态持久化，支持悬浮窗右键/快捷键/主面板一键切换 |
| **第四层：托盘图标伪装** | 将系统托盘图标和悬停文字替换为其他软件外观（如“音频管理器”“时钟服务”） | 1) 内置多套中性图标；2) 允许选本地 `.png/.ico`；3) 允许选本机 `.exe`，用 Win32 `ExtractIconExW` + `GetIconInfo` 转为 RGBA 字节流，通过 Tauri `tray.set_icon()` 与 `tray.set_tooltip()` 动态替换 |

### 5.3 防共享屏幕 / 防截图捕获（办公利器）
- 调用 Win32 API：`SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`（Windows 10 2004+ 原生支持）。
- 开启后，使用腾讯会议/飞书/Teams 共享整个屏幕或用微信/系统截图时，悬浮窗在对方画面和截图中**完全不可见**，只有本人盯着物理屏幕能看见。
- 同时在设置里提供开关（默认可由用户勾选开启），避免用户想自己给悬浮窗截屏发朋友圈时找不到图。

---

## 6. 技术架构与工程目录规划

### 6.1 技术栈选型
- **桌面容器与后端**：Tauri v2 + Rust（2021 edition）
- **Windows 原生桥接**：`windows` crate（`Win32_UI_Shell`、`Win32_UI_WindowsAndMessaging`、`Win32_Graphics_Gdi`）
- **本地数据库**：`rusqlite`（bundled SQLite，单文件零外部依赖，自带轻量 Schema Migration）
- **前端框架**：React 19 + TypeScript + Vite
- **样式与动效**：Tailwind CSS v4 + Framer Motion（轻量状态过渡）+ Lucide Icons
- **状态管理**：Zustand（与 Tauri IPC 事件同步，多窗口状态自动广播）
- **开机自启 / 快捷键 / 托盘**：`tauri-plugin-autostart`、`tauri-plugin-global-shortcut`、Tauri v2 内置 Tray API

### 6.2 前后端职责边界
- **Rust 后端（单一数据源 & 系统层）**：
  - 全部计薪、日历推演、账期聚合与 SQLite 读写逻辑（确保多窗口数据绝对一致，且方便写纯 Rust 单元测试覆盖所有日期/薪资边界）。
  - 维护运行状态机与时间驱动器，状态切换或每分钟通过 `app.emit("ticker:snapshot", SnapshotPayload)` 同步基准快照给所有窗口。
  - 负责全屏检测、全局老板键防误触、托盘图标提取替换、防录屏捕获、JSON/CSV 导入导出。
- **React 前端（视图层 & 交互层）**：
  - 悬浮窗收到 `SnapshotPayload`（包含 `base_cents`、`rate_per_sec`、`timestamp_ms`、`status`）后，本地轻量定时器按时间差平滑渲染跳动数字，不反向污染业务状态。
  - 负责三种悬浮窗形态、主面板日历/账本表单与图表展示，所有写操作通过 Tauri `invoke(...)` 命令提交 Rust 处理。

### 6.3 规划目录结构

```text
f:/Antigravity/实时工资/
├── docs/
│   └── design-plan.md             # 本设计方案文档
├── src-tauri/                     # Rust 后端
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   └── src/
│       ├── main.rs / lib.rs       # Tauri 入口、窗口与托盘初始化
│       ├── domain/                # 纯业务领域层（高单测覆盖）
│       │   ├── calculator.rs      # 日薪/秒薪/加班/请假/账期核心引擎
│       │   ├── state_machine.rs   # 半自动作息流转与手动覆写逻辑
│       │   └── calendar.rs        # 内置节假日与工作日计算
│       ├── db/                    # SQLite 持久化层
│       │   ├── mod.rs
│       │   ├── migrations.rs      # 版本化建表与升级
│       │   └── repo.rs            # CRUD 与账期查询
│       ├── system/                # Windows 系统集成层
│       │   ├── fullscreen.rs      # 前台全屏检测
│       │   ├── stealth.rs         # 防录屏捕获、老板键防误触、图标提取
│       │   └── tray.rs            # 托盘动态伪装与菜单
│       ├── commands/              # Tauri IPC Command 接口
│       └── assets/
│           └── holidays_cn.json   # 内置离线中国法定节假日表
└── src/                           # React + TypeScript 前端
    ├── windows/
    │   ├── widget/                # 桌面悬浮窗（标准卡片 / 迷你条 / 播放器伪装）
    │   └── dashboard/             # 独立主面板（概览 / 日历 / 账本 / 方案 / 设置）
    ├── components/                # 通用 UI 组件（等宽金额显示器、时间轴等）
    ├── stores/                    # Zustand 状态同步
    └── types/                     # 与 Rust 对齐的 IPC 数据类型
```

---

## 7. SQLite 数据库结构设计（DDL 草案）

所有金额字段统一使用 **整数分（`INTEGER`，单位：分，1 元 = 100 分）** 存储，彻底杜绝浮点数精度误差；高精度速率与小额折算在内存中使用整数/高精度定点数计算后再落盘。

```sql
-- 1. 薪酬与作息方案（支持生效日期版本化）
CREATE TABLE salary_profiles (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    name                TEXT NOT NULL DEFAULT '默认方案',
    effective_from      TEXT NOT NULL,          -- YYYY-MM-DD，生效起始日
    pay_mode            TEXT NOT NULL DEFAULT 'monthly', -- 预留 monthly / hourly / daily
    monthly_base_cents  INTEGER NOT NULL,       -- 月基准到手底薪（分）
    gross_monthly_cents INTEGER,                -- 可选：税前月薪（分）
    fixed_deduct_cents  INTEGER NOT NULL DEFAULT 0, -- 可选：月度固定五险一金/扣款（分）
    cycle_start_day     INTEGER NOT NULL DEFAULT 1, -- 计薪周期起始日（1~28）
    payday_day          INTEGER NOT NULL DEFAULT 15,-- 发薪日（1~31）
    payday_offset_month INTEGER NOT NULL DEFAULT 1, -- 0=当月发，1=次月发上月
    payday_weekend_rule TEXT NOT NULL DEFAULT 'prev_workday', -- exact / prev_workday
    daily_base_mode     TEXT NOT NULL DEFAULT 'actual_workdays', -- actual_workdays / fixed_2175
    ot_leave_base_mode  TEXT NOT NULL DEFAULT 'fixed_2175',      -- fixed_2175 / actual_workdays
    standard_work_mins  INTEGER NOT NULL DEFAULT 480, -- 标准日工时（分钟，默认 8h）
    schedule_json       TEXT NOT NULL,          -- 默认作息段 [{"start":"09:00","end":"12:00","type":"work"}, ...]
    ot_rate_workday     REAL NOT NULL DEFAULT 1.5,
    ot_rate_weekend     REAL NOT NULL DEFAULT 2.0,
    ot_rate_holiday     REAL NOT NULL DEFAULT 3.0,
    ot_fixed_hour_cents INTEGER,                -- 可选：自定义固定加班时薪
    created_at          TEXT NOT NULL
);

-- 2. 节假日与单日类型覆写表
CREATE TABLE calendar_overrides (
    date_str            TEXT PRIMARY KEY,       -- YYYY-MM-DD
    day_type            TEXT NOT NULL,          -- workday / weekend / holiday_3x / makeup_workday / company_paid_off
    note                TEXT,
    source              TEXT NOT NULL DEFAULT 'user' -- builtin / imported / user
);

-- 3. 计薪周期与待收核销表
CREATE TABLE pay_periods (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    period_key          TEXT NOT NULL UNIQUE,   -- 如 '2026-11'
    start_date          TEXT NOT NULL,          -- YYYY-MM-DD
    end_date            TEXT NOT NULL,          -- YYYY-MM-DD
    scheduled_payday    TEXT NOT NULL,          -- 预计发薪日 YYYY-MM-DD
    status              TEXT NOT NULL DEFAULT 'open', -- open / pending_pay / settled
    settled_at          TEXT,                   -- 实际核销到账时间
    settled_cents       INTEGER                 -- 核销时确认的实际到手总额（可选对账）
);

-- 4. 按日考勤主记录
CREATE TABLE attendance_days (
    date_str            TEXT PRIMARY KEY,       -- YYYY-MM-DD
    period_key          TEXT NOT NULL,
    effective_day_type  TEXT NOT NULL,          -- 当日最终生效类型
    is_manual_override  INTEGER NOT NULL DEFAULT 0, -- 是否被用户手动改写过
    leave_type          TEXT,                   -- none / annual / comp_off / personal / sick / custom
    leave_pay_ratio     REAL NOT NULL DEFAULT 1.0, -- 请假期间发薪比例（如病假 0.8，事假 0.0）
    comp_off_delta_mins INTEGER NOT NULL DEFAULT 0, -- 当日调休时长增减（分钟）
    note                TEXT
);

-- 5. 分段工作流水（精确支撑半自动状态机、摸鱼统计与跨天补算）
CREATE TABLE work_sessions (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    date_str            TEXT NOT NULL,          -- 归属考勤日 YYYY-MM-DD
    session_type        TEXT NOT NULL,          -- work / slack / lunch / overtime_paid / overtime_comp / leave
    start_ts            INTEGER NOT NULL,       -- Unix 毫秒时间戳
    end_ts              INTEGER,                -- NULL 表示当前正在进行中
    rate_multiplier     REAL NOT NULL DEFAULT 1.0, -- 计薪倍率（如加班 1.5/2.0/3.0）
    origin              TEXT NOT NULL DEFAULT 'auto', -- auto / manual
    note                TEXT
);

-- 6. 变动收入与扣款账本（奖金、绩效、提成、出差补贴、手工调账）
CREATE TABLE ledger_entries (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    period_key          TEXT NOT NULL,          -- 归属计薪周期
    entry_date          TEXT NOT NULL,          -- 发生/入账日期 YYYY-MM-DD
    category            TEXT NOT NULL,          -- bonus / performance / commission / travel_allowance / deduction / other
    title               TEXT NOT NULL,
    amount_cents        INTEGER NOT NULL,       -- 正数为收入，负数为扣款
    include_in_today    INTEGER NOT NULL DEFAULT 0, -- 是否计入当日“今日已赚”（如日结出差补贴）
    settled_separately  INTEGER NOT NULL DEFAULT 0, -- 是否独立发薪（如年终奖）
    note                TEXT,
    created_at          TEXT NOT NULL
);

-- 7. 常用加班模板表（支持偶发固定时段加班的一键预约 / 吸附补齐 / 事后秒录）
CREATE TABLE overtime_templates (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    name                TEXT NOT NULL,          -- 如 '晚间加班'
    start_hhmm          TEXT NOT NULL,          -- 如 '19:00'
    end_hhmm            TEXT NOT NULL,          -- 如 '23:00'（若小于 start_hhmm 表示跨午夜）
    settlement_mode     TEXT NOT NULL DEFAULT 'paid', -- paid / comp_off / fixed_hourly
    rate_multiplier     REAL,                   -- NULL 表示跟随当日类型默认倍率（1.5/2.0/3.0）
    fixed_hour_cents    INTEGER,                -- 可选：覆盖固定时薪
    auto_stop_at_end    INTEGER NOT NULL DEFAULT 1, -- 到结束时间自动封顶停止
    sort_order          INTEGER NOT NULL DEFAULT 0
);

-- 8. 当日预约加班记录（如提前勾选“今晚套用晚间加班模板”）
CREATE TABLE scheduled_overtimes (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    date_str            TEXT NOT NULL,          -- YYYY-MM-DD
    template_id         INTEGER NOT NULL,
    start_ts            INTEGER NOT NULL,       -- 解析后的具体开始 Unix 毫秒时间戳
    end_ts              INTEGER NOT NULL,       -- 解析后的具体结束 Unix 毫秒时间戳
    status              TEXT NOT NULL DEFAULT 'pending', -- pending / active / completed / cancelled
    FOREIGN KEY (template_id) REFERENCES overtime_templates(id)
);

-- 9. 应用外观与低调防社死设置（键值表）
CREATE TABLE app_settings (
    key                 TEXT PRIMARY KEY,
    value_json          TEXT NOT NULL
);
```

---

## 8. 分阶段开发路线图（Milestone Plan）

按“先做出能天天挂在桌面用起来的可用版本，再补全考勤账本与防社死，最后打磨可开源分发”的节奏切片推进：

### Phase 1：骨架搭建与核心悬浮窗 MVP（先跑起来）
- 初始化 Tauri v2 + Rust + React + TypeScript + Tailwind 项目骨架与 SQLite 迁移。
- 实现核心 `domain/calculator.rs` 与 `domain/state_machine.rs`（支持月薪日薪折算、跨月待收、作息表自动流转、手动切状态、摸鱼统计）并编写核心单元测试。
- 实现**标准卡片悬浮窗**（深色毛玻璃、等宽跳动数字、状态切换栏、今日已赚/每秒速率/待收/本期/发薪日）。
- 实现内置中国法定节假日表与最小化基础配置。

### Phase 2：考勤日历、账本与版本化薪酬（让数字真正“准”）
- 构建按需呼出的**独立主面板窗口**（概览时间轴、考勤日历、收入账本、薪酬方案）。
- 完成单日补打卡、加班（倍率/固定时薪/转调休）、请假扣薪、单日节假日覆写。
- 完成奖金/绩效/提成/出差补贴账本及发薪日「待收核销」闭环。
- 支持调薪生效日期版本管理。

### Phase 3：完整低调防社死与 Windows 系统集成（放心在工位用）
- 实现悬浮窗三形态一键切换：**标准卡片 / 超窄迷你条 / 迷你音乐播放器伪装**，以及**金额脱敏隐藏**。
- 实现 Rust Win32 **前台全屏自动避让**（兼容全屏游戏、浏览器视频与 PPT 演示）。
- 实现**全局老板键 + 防误触还原**（双连击快捷键 / 双击托盘恢复）。
- 实现**托盘图标与名称伪装**（内置中性图标 + 选本地图片 / 从本机 `.exe` 提取图标）。
- 接入 **Win32 防共享屏幕/防截图捕获** (`WDA_EXCLUDEFROMCAPTURE`) 与开机自启。

### Phase 4：打磨、离线备份与开源发布准备
- 实现首次启动 3 步引导向导。
- 实现 JSON 全量备份/恢复（可选备份加密）与 CSV 考勤工资明细导出，以及手动导入/更新节假日 JSON。
- 补充端到端边界测试（跨年、闰年 2 月、跨午夜加班、休眠唤醒补算、多版本调薪回溯）。
- 配置 Tauri NSIS Windows 安装包、图标资源与开源 README / 隐私说明文档。

---

## 9. 已定稿决策汇总

以下关键产品与工程决策均已确认，作为 Phase 1–4 开发的唯一基准：
1. **项目定名**：中文 **薪流**，英文 **`TickFlow`**（包标识 `com.tickflow.app`，二进制名 `tickflow.exe`），兼顾低调度与清晰意象。
2. **默认下班与偶发加班机制**：到达下班时间默认自动切为「已下班」防误算；通过「常用加班模板」（例如预设 `晚间加班 19:00–23:00`）支持白天一键预约今晚加班、晚间手动开启吸附对齐、到点自动封顶结束、以及次日考勤日历 1 秒补录。
3. **发薪日手动核销**：到达发薪日后上期账单进入 `PENDING_PAY`（待核销）状态并仅在悬浮窗做温和提示，用户在主面板确认实发金额并手动点击「确认已到账」后，再从「待收」中核销扣减。
4. **隐私与架构基线**：Tauri v2（Rust 单一数据源 + React 前端）+ 本地 SQLite 严格纯离线运行，完整落地四层防社死与 Win32 防共享屏幕捕获。
