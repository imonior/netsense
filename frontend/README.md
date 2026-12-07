# frontend

NetSense 的界面资源（纯静态 HTML/CSS/JS，无构建步骤，由 `tauri.conf.json` 的
`frontendDist = ../frontend` 直接引用）。

## 文件与承载窗口

| 文件 | 承载窗口（label） | 作用 |
|------|------------------|------|
| `popup.html` | `popup` | **状态栏弹窗面板**（主入口，托盘唯一的交互面）：当前网络信息（含在用网卡明细）+ 其他在用网卡 + VPN/虚拟网卡（标题＝归属软件名、行尾标已连接/未连接；明细按接口/地址/网关/路由排，网关只在下一跳是真地址时出现并带「(默认出口)」注记，含装了但没连的条目）+ Profile 快速切换（带实时状态徽标）+ 在线升级 |
| `editor.html` | `main` | **配置编辑器**：三层 —— 顶部「当前状态」条（生效方案 / 命中它的条件 / 当前网络 / 生效的动作，四格与下面四列一一对应）+ 中部四列（Profile 列表含兜底 · 条件 · 3A 网络 · 3B 动作）+ 底部动作键。THEN 与 ELSE **同时呈现**（THEN 在上、ELSE 在下），校验按钮在「3A 网络」列标题里；兜底那一行是单个区块（没有 ELSE）：网络与 3B 都可配，动作只在零命中期间执行 |
| `settings.html` | `settings` | **软件设置**：界面语言（默认跟随系统的界面语言）· 界面配色（跟随系统 / 浅色 / 深色）· 开机启动（读系统实况）· 升级代理（直连 / 跟随系统 / 手填一个地址）· 检查更新与就地升级（和面板同一套判定，同三条命令）· 自动化配置与日志的位置（打开文件夹）· 脚本白名单 · 日志保留天数 · 备份（导出一份 / 从列表恢复） · 提权通道/平台/版本（macOS 且通道已装时可在这里撤销免密） |
| `logs.html` | `logs` | **日志窗口**：按天的日志文件下拉（新→旧）· 只读尾部若干行 · 级别上色 · 子串过滤 · 「跟随」定时刷新（窗口隐藏时不刷） |
| `applied.html` | `applied` | **「配置已应用」结果弹窗**（独立第五扇窗，常驻置顶、不抢焦点）：标题按成败三态 · 分组清单（系统 / IPv4 / IPv6 / DNS）+ 动作组（3B1 逐条结果、3B2 常驻状态）· 底部失败原因或降级附注 + 时间戳。内容由 `netsense://applied` 驱动，另有两个补洞入口（显示时定向重发、加载完主动 `get_last_applied`）。**脱离应用用浏览器打开这份文件时**（没有 Tauri 桥，事件永远不会来）它渲染一份与后端载荷同构的示例，底部标一行「示例数据」，不至于被读成「弹窗没做出来」 |
| `theme.css` | —（五座窗口共用） | **唯一的颜色真相来源**：`--t-*` 一套 token 写两遍 —— 深色在 `:root`，浅色在 `html[data-theme="light"]`，加上一条 `color-scheme`；五座窗口的内联样式只引用它，不再各自写字面值 |
| `serve.sh` | — | 开发期静态服务器（`http://localhost:1420`），对应 `beforeDevCommand` |

编辑器的界面结构是**有意的**，改动前先读 `DEVELOPMENT.md` §5–§8：Rules 之间 OR、Rule 内
**已启用** Conditions 之间 AND、禁用条件永不算命中、`""` 与「字段缺失」含义不同
（DNS 因此是三态下拉而不是一个输入框：「保持不变」= 删掉 `dns` 键，「自动获取」= 空串，
两端都按这个口径解释，见 §6）。**「系统自动获取」只在这条分支向 DHCP 要地址时才是一个真状态**：
静态地址没有任何东西会递 nameserver 过来，下发下去得到的是「一个都拿不到」，所以这一项在该分支的
「配置类型」选了 `Manual (静态绑定)` 时置灰，`Config::validate()` 用同一句理由拒绝这条组合。
把这些语义「简化」掉是本项目最容易复发的一类倒退。

另有五条是版面，但同样是有意的取舍：
- **顶部四格与下面四列是同一份事实的两个视图**（`EngineView` 出发的 `renderStrip()` 与
  各列的徽标必须同口径）。所以「生效的那一行发绿」这件事，徽标和行描边要一起跟着广播走 ——
  只更新其中一个就会分裂：用户看到的行说 A 在生效，状态条说 B。
- **「命中」与「生效」是两个问题，行描边只回答后者**：第 2 列的三态徽标（以及第 1 列里
  `not_matched` 那几行被预览升级出来的 `MATCH`）走 `preview_match`，它按**表单当前内容**（未保存的草稿
  也算）用引擎**已采到**的那份快照重算，所以填完最后一个字符就变色，不用等引擎那一轮
  （采样节律 + `change_delay_secs` 去抖，最坏 8 秒以上）。行的绿框与 `ACTIVE`/`CONFLICT`/`ERROR`/`DISABLED`
  仍然只由引擎说 —— 一份填对了的表单既不代表它落过盘，更不代表它被执行过。这两处故意不同源，
  动预览的时候别顺手把绿框也接上去。
- **条件值来自系统实况**：SSID 绑定的是**输入框**，候选挂在它右端那颗箭头下面（`get_networks`：
  系统里保存过的无线网络）—— 一个组合框，不是行里的两块。浮层不写字段，它选中什么就抄进
  输入框什么，然后收起；展开与否记在 class 上，因为表单随时会被整块重画。隐藏网络与
  「还没连过第二次」的环境要能提前配好，所以输入才是主控件；反过来，若值绑在候选上，
  「候选控件自己的状态」就有机会被当成配置值存出去。
  Windows 这一列交出来的是**空中那个名字**，与面板「当前网络」那一格同源：那里还有一层系统存的
  profile 名，SSID 撞名时它会多出「 2」，而那是这台机器上的档案名，不是网络的名字 —— 三台机器
  对着的必须是同一个网络，否则在 mac 上写好的条件搬过去永远不会命中。**改过一次口径，代价写在
  这里**：从前在 Windows 上按带「 2」的名字存进条件的，现在不再命中，要去下拉重新选一次。
  接口是只能选的下拉（`get_adapters`：本机装着的网卡，**含现在没插线、没连上的口**；
  VPN/虚拟网卡不进候选，因为条件比对的集合里根本没有它们）。下拉里另有一条「任意网卡」，
  存的是通配值 `*`（任何一张在用的普通网卡都算命中）。读得到的值才给「用作条件」按钮 ——
  把读不到的值写进条件，等于凭空造一条永远不成立的条件。同一个口径也管动作的目标：
  「设为默认打印机」的候选来自 `get_printers`（显示「说明 · 位置」，当前默认那台带标注），
  且只能从清单里选 —— 队列名打错，就等于给一台不存在的打印机下发配置；机器上还没有
  那台共享打印机时，先连上对应网络再回来配。
  「启动程序」有些相反：**手输是主路**（绿色免安装的单文件程序不在任何菜单里），
  候选（`get_installed_apps`：macOS 的 /Applications、Windows 的开始菜单、Linux 的 XDG 目录；
  按名字列，选中的是路径）挂在同一个组合框里，旁边再给一颗「浏览…」打开系统文件选择器
  （`pick_app`；取消什么都不写，选择器起不来把原因原文说出来）。三个入口写的是同一个字段。
- **THEN 与 ELSE 在同一列里上下并列**（没有页签）：两支同时可见，改一支不会牵动另一支，
  也让人看见「ELSE 那支还配了常驻动作」这类互相打架的配置。
- **3B 两张列表的顺序就是执行的顺序**（3B1 逐条跑，前一条结束才轮到下一条；3B2 只决定 worker
  谁先起）。改顺序只有一个入口：卡头上的 ↑ / ↓，动的就是同一个数组。跨支、跨类的移动在控件层面
  就做不到 —— ↑/↓ 的 `data-pre` 与 `data-kind` 把它限定在同一支的同一张列表里，不需要额外的拒绝逻辑。
- **状态条第 3 格（当前网络）有两份来源，各自按自己的代价更新**：地址、掩码、网关、DNS 来自
  `status` —— 它就在每一条 `netsense://status` 里，引擎每轮都带一份新采样过来，所以
  这一格天然新鲜，不需要为它再问后端一次；接口标签和这张网卡自己的 MAC 只能问 `get_interfaces`
  （一次子进程），而它们只随「连着的是哪张口、关联到哪个 AP」变化，于是判据用 `EngineView` 的
  身份指纹：指纹不动就不取。反过来，每条广播都取一次会把编辑器拖进引擎的节律里 —— 一轮下发
  连发两条事件，界面就跟着每秒拉一次子进程，而这正是「刷新很慢」的来源之一。

配色也同理：五座窗口共用 `theme.css` 那一套 `--t-*` token，**里面没有一个字面颜色** ——
面、字、状态点、徽标、浮层各有一档，深色写在 `:root`，浅色写在 `html[data-theme="light"]`，
两套各自声明自己的 `color-scheme`（不声明那一句，原生下拉弹层、滚动条、复选框会往深色的窗口里
嵌一块浅色底，或者反过来，Windows 上最明显）。`editor.html` 的 token **名字**（`--bg-panel`、
`--btn-primary` 这一批）与另外三扇不同，只是在内联 `:root` 里别名到 `--t-*`；markup 与
`scripts/editor-smoke.mjs` 都按名字引用，所以改名不如改值。

浅色不是深色的反相：徽标、状态行、路径块这类「底色 + 底上的字」成对出现的东西，在亮底上要换
另一档（深底是压暗的色相配亮字，亮底是淡底配深字），所以每一处成对取值都取 `--t-tint-*` 与
`--t-tint-*-fg` 那一对，不单独挑颜色。文字与它所在的那块底至少差 4.5:1，两套按同一句话核对过
（占位符除外 —— 它是提示不是内容）。

这一句现在是检查而不是注释：`scripts/validate.py` 的第 [12] 组把那些成对的 token 逐项实算比值
（深、浅两档各算一次，取两者里更低的那个），不达标就红。写下这一段之前它只是注释，所以深色档里
有五处掉到 3.7~4.4 而没人发现。四类东西它查不到，别把这一组当视觉验收：半透明的底（toast、选中、
遮罩要先和背后的底合成才知道是什么值）、hover 与选中这些运行时状态、图标本身，以及全部真实几何 ——
无边框的托盘面板（`decorations: false`）在 macOS 上就是一块直角方窗，CSS 里的圆角管不到窗口的边。

尺度跟配色一样收在这份文件里，圆角五档（`--t-r-xs` 细部 / `--t-r-sm` 控件 / `--t-r-md` 容器 /
`--t-r-lg` 整块面板 / `--t-r-pill` 只有一粒字高度的徽标与 toast）；阴影四档 ——
`--t-shadow-xs/sm/md/lg` 在深、浅两档各自取同色相，`--t-shadow` 与 `--t-shadow-pop` 只是旧 markup 的别名。
字阶同理：窄窗（托盘 / 设置 / 结果弹窗）用 12px 正文，宽窗（编辑器 1180px、日志 900px）显式取
13px 的 `--text-wide-*`；`--leading-*` 与 `--numeric-tabular` 把行高和等宽数字也变成角色。
四扇窗口从前各写各的：实测
有 7 种圆角值（2/4/5/6/8/10/999），同一个角色在不同窗口圆得不一样，看着就是没对齐；而候选清单
那道阴影从前硬写成黑色，切到浅色档就变成一块灰边。`editor.html` 剩下的 `--radius-sm` /
`--radius-md` 只是别名到 `--t-r-sm` / `--t-r-md`（markup 与冒烟测试按名字引用它们），第 [12] 组
同时守着这条：窗口内联的 `:root` 只准别名，不准自己定义颜色。

改档由后端定：`theme` 存在 `settings.json` 里的是**那一档选择**（`system` / `light` / `dark`），
而窗口渲染的是**算出来的那一个值** —— 「跟随系统」时由 PAL 现问操作系统（见 `platform.rs` 的
`ui_prefers_dark`）。五座窗口于是只有两种拿法：随状态广播里的 `theme` 换（面板），或者自己
`get_theme` 问一次（软件设置、日志窗口）。编辑器两种都用：广播负责**换档**，`get_theme` 负责
**首屏那一帧** —— 表单不能等状态快照，而窗口是按 CSS 默认档（深色）建起来的，等快照回来再换色
就是让浅色档的用户先看一眼深色再被闪一下。

## 与后端的通信

- 调用：`window.__TAURI__.core.invoke(cmd, args)`（依赖 `app.withGlobalTauri = true`）。
- 文案：`get_strings` 一次性拉取当前语言的全部 key（5 语 × 759 key，见 `src-tauri/src/i18n/`），
  前端用 `t(key, vars)` 查表；语言只在**软件设置窗口**里改（`set_language`），面板与编辑器收到
  `netsense://status` 后比较 `language`，变了才重取词表。
  **模板里不内嵌任何文案对象。**
- 首屏文案走 `data-i18n` / `data-i18n-placeholder` / `data-i18n-title` 三个属性：窗口加载完先取词表，
  再按属性把 textContent / `placeholder` / `title` 覆盖一遍（五座窗口都是 `visible = false` 创建的，
  所以这一遍发生在首次绘制之前，看不到语言跳一下）。属性没覆盖到的静态标记，就按标记里那句英文显示 ——
  **那句英文必须与 `en.json` 逐字相同**，否则同一个界面会在同一个画面上混出两种语言。
  `get_language` 只用来给 `<html lang>` 定值，不参与取词。面板、软件设置、日志窗口各问一次；
  编辑器问得**更早**：它读的那一份 `get_status` 里本来就带着同一个 `language`
  （同一句 `i18n::current().code()`），之后每一次语言广播又会送一个过来 —— 但那一趟要等系统
  子进程，而首屏不等它，所以它先单独问一次 `get_language`，快照与广播回来时再把它对一次。
- 编辑器首屏只等**一批三份便宜的**取数：`get_config` + `get_language` + `get_theme`
  （`Promise.all`，背后都不拉子进程：配色那一档读的是平台层里带 TTL 的缓存）。表单、语言、
  配色在这一批里全部落地，第一帧就是能编辑的界面；`get_config` 还顺带带回配置代际号
  `config_rev`，编辑器留着它与广播比对（见「广播何时会重建表单」）。
- 另外六份外部数据（`get_networks` + `get_interfaces` + `get_adapters` + `get_printers` +
  `get_installed_apps` + `get_status`）在同一时刻并发发出，但**首屏不等它们**：它们各要拉起一次系统子进程，串起来的
  代价是它们**之和**（Windows 上实测能走到几秒的空白窗口），而它们喂的是状态条、徽标与下拉候选，
  不是表单本身。它们回来后再画一次；这一瞬用户已经动过表单时只走广播那条轻刷新（`refreshLive`），
  不把焦点从他正在填的那一格拿走。只有 `get_status` 的失败会让编辑器停在报错上：
  「当前网络」那几项地址和引擎视图全在它身上。
- 命令返回：返回**大对象快照**的四条命令（`get_status` / `get_engine_status` / `get_interfaces`
  / `get_config`）给出 JSON 字符串，前端自己 `JSON.parse`；其余命令返回结构化值。这条分界
  与「是否采样网络」无关：`get_engine_status` 与 `get_config` 不采样也返回字符串，
  `get_networks` 读的是系统里的已保存网络，却返回数组。要判断某条命令的形状，看 `ipc.rs`
  的返回类型，别看命名。

### 事件（后端 → 前端）

| 事件 | payload | 何时 |
|------|---------|------|
| `netsense://status` | `status_payload`（见下） | 每次评估结束、配置落盘/热重载、语言切换、动作完成；编辑器还比对载荷里的 `config_rev`，据此决定要不要整趟重读（见「广播何时会重建表单」） |
| `netsense://evaluation` | `EngineView` | 引擎刚做完一轮评估（编辑器据此刷新徽标），3B1 每交回**一条**动作结果，以及 3B2 worker 每报出一次**状态变化**（连续两次相同结果不会重发） |
| `netsense://conflict` | `{ profiles: [name] }` | **每个冲突事件只发一次**（引擎按 Profile 的 **id 集合**签名去重，换了名字也不重发；payload 里给的是展示名），前端弹窗 |
| `netsense://action` | `{ kind, ok, message }` | `kind` 为 `apply` / `dhcp` / `probe`（这三条来自手动入口 —— 命令本身只是把请求排进队列）、`monitor`（健康度监测自动回落 DHCP，没有人点过任何按钮）或 `network`（**每一次对系统的网络写入**：`apply_3a` 下发的地址/DNS/路由、`set_dhcp` 的回落与 DNS 交回自动）。`kind = network` 的 `message` 说清「改了哪几项」，与日志里那一行是**同一句话**；什么也没改时不发此事件。**逐条动作的进度不在这里**，在 `evaluation` 的 `last_run` |
| `netsense://applied` | `{ profile, fallback, ssid, iface, success, restored, nochange, groups, note? }` | **自动化应用了一个配置的结果弹窗**（只报最终结果）：首评、网络指纹变化、配置内容变化这三种来路之一，且 3A 有结果。`profile = null` + `fallback = true` 表示零命中兜底。`groups` 是**分组清单**（系统 / IPv4 / IPv6 / DNS —— 先说身份再说改了什么），每行 `{ label, value, ok, detail }`：`ok = true|false` 是该项成败，`ok = null` 是系统身份行（没有成败可言）；`detail` 只在失败行上出现（快照恢复成功时写「已回滚，未生效」，恢复失败时**留空** —— 那时写入状态未知，不谎报）。`success` 是整体成败，`restored` 只在失败路径上有意义（快照恢复本身成没成功），`nochange = true` 表示这一轮一分写入都没有（系统本就合规 / THEN 缺省），`note` 是降级附注（成功）或失败原因（失败）。轮询中没有任何规则触发改变时后端**不发**此事件（`decide_plan` 直接返回 `None`）。收到它的是**独立置顶的结果窗口**（label = `applied`，不是面板），常驻置顶且不抢焦点；后端把载荷存一份在 `AppState::last_applied`，显示时定向重发一次，页面加载完也会自己来取（`get_last_applied`）—— 两条路都通向同一份内容，不依赖页面加载时序 |
| `netsense://update_progress` | `{ phase, percent }` | 在线升级：`download` / `refresh` / `install` |

**广播何时会重建表单。** 编辑器只在**会换掉整片字段**的变化后重建表单：切换选中项、增删条目、
保存成功，以及改动 `mode` / `v6mode` / 动作类型这几类下拉和 DNS 三态开关（THEN/ELSE 两支同时在场，
在它们之间来回看并不触发重绘）；广播只换状态条、徽标与第 1 列的行描边，
从不碰表单 DOM —— 否则用户正在输入的框会被自己填的内容刷掉。唯一的例外是**配置代际号**：
五座窗口都是开机就建、显示/隐藏不重建页面，编辑器的表单只在首屏与自己的保存后重读；期间
配置在别处被换掉了（手改文件触发的热重载、导入备份），广播里的 `config_rev` 就比它手上
那份（`get_config` 同趟带回的同名键）新 —— 此时只要用户没有未保存的改动（`dirty`），
就整趟重读、按新内容重建，这正是他要的；有未保存改动就让画面旧着，不覆盖他的草稿。
重读在途时到达的广播不叠趟，由这一趟收尾时按代际号补读，理由见 `editor.html` 里
`loadAll` 的注释。

### `status_payload`（`get_status` 与 `netsense://status` 同一形状）

```jsonc
{
  "status":  { "connected": true, "ssid": "...", "ipv4": "...", "dns": "...", "rssi": -50, ... },
  "engine":  {                                   // EngineView：界面状态的唯一来源
    "state": { "state": "active", "id": "office" }  // | {"state":"conflict","ids":[..]} | {"state":"no_active_profile"}
    "active": "office",                          // 冲突/零命中时省略
    "conflict": ["HomeWiFi", "Office_5G"],       // 展示名
    "snapshot": { "ssid": "...", "gateway_mac": "...", "bssid": "...",
                  "primary_interface": "en0", "interfaces": [...], "tunnels": [...] },
    "profiles": [ { "id": "...", "name": "...", "enabled": true, "matched": true,
                    "status": "active|not_matched|conflict|disabled|error|suspended",
                    "error": "…",                 // 仅 error 时
                    "rules": [ { "id":"r1", "status":"match|no_match|inactive",
                                 "conditions":[{"id":"c1","kind":"wifi_ssid","value":"…","status":"match|no_match|inactive"}] } ] } ],
    "last_run": {                                 // 最近一次「走到 3B」的执行；没走到过就省略
      "profile_id": "office", "profile": "Office_5G", "branch": "then|else",
                                                  // 兜底那次的 profile_id 是 "__fallback__"（branch 仍是 then）
      "at": 1770000000, "three_a": "applied|skipped",
      "running": true,                           // true = 还有动作在后台跑
      "status": null,                            // null | empty | success | partial | failed
      "total": 2,                                // 提交时就定下的分母，运行中靠它报「1/2」
      "outcomes": [ { "id": "a1", "label": "…", "ok": true,
                      "error": "…" } ] },            // error 只在失败时出现，成功的那条没有这个键；
                                                     // 数组顺序就是执行顺序，界面上的「第几条」数下标
    "workers": [                                  // 3B2 此刻在维持什么；没有 worker 时是空数组，不会省略
      { "id": "p1", "profile_id": "office",        // 归属：动作 id 只在各自表单内唯一，列表是平的
        "label": "wireguard:wg0",
        "state": "pending|satisfied|repaired|faulted|overdue",
        "interval": 15, "repairs": 2, "at": 1770000000,
        "error": "…" } ],                         // 同样：缺席 = 没有错误
    "warnings": [ "…else 分支配了 persistent 动作，这一支不会被维持…" ]
  },
  "profiles": [ { "id": "...", "name": "...", "enabled": true } ],  // 只是目录，状态看 engine
  "language": "en", "priv": "direct|prompt|outdated", "config_path": "...",
                                       // outdated 只有 macOS 会报：免密通道装着，但不是这一版
  "theme": "light|dark",               // 配色**当下该渲染**的那一套（`light` / `dark`），
                                       // 不是 `settings.json` 里存的档位（那一档可能是
                                       // `system`）：五座窗口拿它直接写 `<html data-theme>`，
                                       // 不必各自再问一次系统；「跟随系统」被操作系统自己
                                       // 换档时，这个值最迟一个缓存周期（60s）跟着变
  "config_rev": 7                       // 配置代际号：`state.config` 每被成功替换一次 +1。
                                        // 与 `get_config` 里的同名键配对 —— 对不上且编辑器
                                        // 没有未保存改动时，编辑器整趟重读（见「广播何时会重建表单」）
}
```

`CONFLICT`（条件层）与 `ERROR`（执行层）是两种不同颜色的状态，不要合并显示。
`ERROR` **只**来自 3A（网络下发/回读没过，或健康度监测回落 DHCP）；3B1 跑成 `partial` / `failed`
不改 `profiles[].status`，Profile 依然是 `active` —— 网络配置确实落地了，动作失败只是要在
`last_run` 里说清楚的一条信息。所以 `last_run.status` 与 `DisplayStatus` 是两个维度，别拿一个去算另一个。

`SUSPENDED`（`profiles[].status == "suspended"`）是第三种展示态：面板上的「DHCP」按钮成功之后，
引擎进入暂停 —— 网卡在 DHCP 手上，条件仍可能命中，但引擎不再自动评估、下发或跑兜底，直到网络
下一次变化（采样照旧，指纹一变就解除）。它既不是 `active`（网卡此刻不在任何配置手上）也不是
`error`（没有任何下发失败），界面把它显示成 PAUSED 而不是红叉；判定快照 `state` 在暂停期间保持
原样，暂停只体现在 `profiles[].status` 上。
`workers[]` 同理：一条 `faulted` 的常驻动作说的是「有个东西没维持住」，不是「环境错了」，
所以它只染徽标、不动状态。`pending`（worker 起了、第一次核对还没回）由后端报，前端不替它补；
表单里有这条动作、`workers[]` 里却没有 = 引擎此刻没在维持它，这时徽标留空。
`workers[]` 是**全部 Profile 平铺在一起**的一张表：动作 id 只在各自表单内唯一，所以每条都带
`profile_id`，界面先按归属过滤（Active 的 THEN，或零命中的兜底组 `__fallback__`）再染徽标 ——
不按归属过滤，两个 Profile 里同名的动作会互相串台。

### 后端命令一览（`src-tauri/src/ipc.rs`，76 条）

| 命令 | 入参 | 说明 |
|------|------|------|
| `frontend_ready` | `win` | 就绪心跳：窗口 init 跑完后前端调一次，后端原样写一条日志（`frontend ready: <win>`）。白屏这类 WebView 层故障在文件日志里是隐形的，下次再用「各窗口 ready 齐不齐」一步分辨 JS 没跑还是画不出来。 |
| `get_status` | — | 上面的 `status_payload`（JSON 字符串） |
| `get_engine_status` | — | 只取 `EngineView`（JSON 字符串），**不**重新采样，补齐广播漏掉的窗口 |
| `preview_match` | `payload: Profile[]`（JSON 字符串，**表单当前内容**，含未保存的草稿） | 用引擎**已采到**的那份快照把这批 Profile 跑一遍 `conditions::eval_profile`，回 `ProfileEvaluation[]`（JSON 字符串），让第 2 列的三态徽标即时跟上，不必等引擎那一轮（采样节律 + `change_delay_secs` 去抖，最坏 8 秒以上）。**不**在这里再采一次样：一次采样要拉若干子进程，那样「即时预览」反而成了最慢的一条。引擎还没跑完第一轮时答不了（快照是全空的默认值，算出来的「都不匹配」只是没测过）→ 返回 `[]`，界面继续用引擎广播的那份徽标。**只回答「条件命中」**：`active`/`conflict`/`error`/`disabled` 与行的绿框仍然只由引擎说 |
| `get_interfaces` | — | 全部在用网卡（有线/无线/VPN）+「装了但没连」的 VPN 条目（`up:false`、不带地址），**首位＝Rust 判定的主网卡**（`automation::primary_nic`），平台层 TTL 缓存（JSON 字符串）。面板的「其他在用网卡」与「VPN/虚拟网卡」两段都来自这里。两段的口径不一样是刻意的：**连着没有**每一张都写（那是系统直接给的），**程序名**只在证据落到这张卡上时才写，认不出就不写、由面板退回通用的「VPN」标签 —— 少一格信息可以，给这台设备安一个具体到某家软件的假答案不行，那个名字接下来会被 3B2 的「维持连接」拿去当对象 |
| `get_adapters` | — | 本机**装着**的网卡 `[{name,label,kind,up}]`（第 2 列「接口」条件值的候选）：含现在没插线、没连上的物理口，好让用户提前给另一个口配好网络；没有地址类字段，也不做 TTL 缓存（刚插上扩展坞之后那次刷新就该看到新口） |
| `get_config` | — | 全量自动化配置 JSON（schema 1），编辑器回填用。里面**没有**界面语言 —— 那是软件配置。另带一个不在 schema 里的 `config_rev`（编辑器读进来就摘掉）：与状态广播里的同名键配对，配置在别处被换掉时编辑器靠它决定重读（见「广播何时会重建表单」） |
| `save_profile` | `payload: Profile`（JSON 字符串） | 按 `id` 新增或替换一个 Profile；**整份配置**校验通过才落盘 |
| `save_global` | `payload: {fallback, allowed_scripts}` | 保存 Profile 之外的全局项（零命中兜底 + 脚本白名单）。兜底**不是** Profile：它没有条件，不参与匹配与冲突；但网络与 3B 动作（`one_shot` / `persistent`）和 THEN 分支同形，引擎会真跑、真起 worker。**整份替换**这两个字段，所以两侧都必须带齐 —— 白名单的编辑面在软件设置窗口，编辑器保存兜底时必须把读到的 `allowed_scripts` 原样传回去（兜底的动作同理：编辑器带着整份动作清单保存），反之亦然，否则一次保存就清空另一项 |
| `delete_profile` | `id` | 删除并按 id 找不到时报错 |
| `apply_profile` | `id` | 请求「立即应用」。**不绕过条件**：引擎重评该 Profile 自己的 Rules/Conditions，禁用中直接拒、冲突中拒绝并回 `netsense://action`。提交成功后**钉住**这次应用（命中的 THEN / 不命中的 ELSE），自动评估与兜底停摆，直到「恢复自动探测」或探测解除；探测复用同一链路但不钉住 |
| `force_dhcp` | — | 把当前网络（主网卡）切回 DHCP **并进入手动接管**：引擎停止自动评估、下发、健康监测与兜底；网络变化**不**解除，只能由「恢复自动探测」/ 探测 / 手动应用这三类显式动作解除（手动应用会把接管换成钉住，不会恢复自动评估）。面板顶部常驻提醒 + 恢复按钮。异步，结果走 `netsense://action` |
| `get_public_ip` | — | 现探现回当前出口公网 IP 与归属地（架构 Egress / Public IP 层，独立于任何网卡）：走**软件设置里存着的那一个出口**（与更新下载同一套代理判定），返回 JSON 字符串 `{"ip":..,"location":..,"country_code":..,"is_mainland":..}`，取不到回 `null`。归属地可选 —— 四个 geo 端点（ipip.net / ip.sb / ipapi.co / ipwho.is）顺序回退，全被挡时才退到只回 IP 的 ipify。`is_mainland` 供设置页「仅大陆摆出预置镜像」，判据是 ISO 国家码 `CN` 优先、中文前缀兜底。面板那一行只摆 IP（面板窄），设置页两者都摆。端点在 `ipc.rs` 的 `IP_ENDPOINTS` |
| `probe_public_ip` | `mode`, `url`, `lang?` | 探测一个**还没存下来的**候选出口：`direct` / `system` / `manual` + 地址，判定与 `set_update_proxy` 共用 `netproxy::choice_from_ui` 一句 —— 探测走的必须是保存后将会走的那条路，否则这行数字本身就是错的。`lang` 是界面语言，用来把归属地与界面同语言的服务商排到前面（中文优先 ipip.net，其余优先西方端点）。返回同 `get_public_ip` 的 JSON；出口认不出或探不到时报错（`sett.proxy_rejected` / `sett.ip_unreachable`） |
| `probe_network` | — | 重新采样并立即评估当前网络：唯一命中就走「立即应用」那条链路（网络 + 3B），多命中只报冲突，零命中走 reconcile（含兜底）。不受手动接管约束，且**解除**接管（用户重新把判定权交还给引擎） |
| `resume_automation` | — | 面板「恢复自动探测」：解除手动接管（DHCP 或手动应用后钉住的 Profile）并强制立刻评估一轮。本来就没接管时回 `notify.resume_idle`（异步，走 `netsense://action` toast） |
| `set_profile_enabled` | `id`, `enabled` | 快速切换区的「停用 / 启用」：只改一条 Profile 的 `enabled`，整份校验后落盘并 `Wake` 重新判定。停用的那条不再命中，零命中时兜底照常接管。不走 `save_profile`（面板手里只有视图、没有完整 Profile） |
| `get_networks` | — | 系统已保存的无线网络列表（第 2 列 SSID 条件值的候选，仍可手输列表外的名字）。交的是**空中那个名字**，与面板「当前网络」那一格同源，判据见上面那段 |
| `get_printers` | — | 本机打印机清单 `[{name, info, is_default}]`（第 4 列「设为默认打印机」的候选，只能从清单选：`name` 是下发用的队列名，`info` 是给人看的「说明 · 位置」，可能缺失）。枚举不到就是空表：没装打印系统的机器是正常状态 |
| `get_editor_enumerations` | — | 编辑器开屏一次性枚举：已保存网络 / 在用网卡 / 本机网卡 / 打印机，合成一条 IPC（替代编辑器原本发的 `get_networks` / `get_interfaces` / `get_adapters` / `get_printers` 四条），省四趟往返；四条子进程采样在后端内部并发（`std::thread::scope`），不比前端 `Promise.all` 慢 —— 也就是说**省的是往返，不是子进程**（冷启动在时间上重叠，耗时仍是 `max(各条)` 而非 `sum`）。真正的提速来自另一处：`main.rs` 启动即后台预热这三项枚举（见 `platform::warm_enum_caches`），开屏通常直接命中 120 秒缓存。`list_adapters` 另有一份 2 秒 TTL 缓存（`cached_adapters`），只挡**同一轮内被问两遍**（刷新与开屏撞在一起），刻意做短，挡不住下一次开屏。**不含**已装程序（`get_installed_apps` 仍后台补拉）。返回 `{networks, interfaces, adapters, printers}` 的 JSON 字符串 |
| `get_installed_apps` | — | 本机登记了启动项的程序 `[{name, path}]`（第 4 列「启动程序」动作的候选）：macOS 是 /Applications 一带的 `.app`，Windows 是**开始菜单两个根 + 当前用户桌面 + 公共桌面**里的 `.lnk`（`Start-Process` 直接受理它），Linux 是 XDG 目录里 `Type=Application` 的 `.desktop`。Windows 侧显示名取快捷方式自己的名字（即开始菜单 / 桌面上看到的那一个），目标是 `.exe` / `.bat` / `.cmd` —— 与 `pick_app` 的文件筛选器同一范围，手选得到的手输范围下拉也给得出；Microsoft Store 应用（AppX）**不**在列，它没有 `.lnk`、也没有可直接启动的路径，列进去只会多出一条点了没反应的候选。`path` 是平台自己受理的形状（`open -a` / `Start-Process` / exec），界面按 `name` 列出、选中的是它。枚举不到就是空表：候选只是捷径，手输与「浏览…」始终在 |
| `pick_app` | — | 打开系统文件选择器挑一个可启动目标，返回选中路径。**取消回 `null`**（什么都不该发生）；选择器起不来才是错误，且错误原文就是给用户看的话 —— 两者分开报，才能把「用户反悔」与「这台机器没有可用的选择器」（Linux 上 zenity / kdialog 都没有时回 `pal.no_file_dialog`）分清楚 |
| `pick_script` | — | 编辑器脚本路径那行的「浏览…」：系统文件选择器挑一个脚本文件，路径抄进输入框。取消回 `null`；这里**只填路径**，能不能跑仍由 `AllowedScripts` 白名单在执行时判定 |
| `is_script_trusted` | `path` | 只读判定：选完脚本立刻问这条路径现在能不能跑。复用引擎执行时的 `resolve_script` + `is_script_allowed`（canonical 路径、按路径分量前缀），前端另写一份会分叉；不授信就弹确认窗，而不是等动作执行时才被引擎拒绝 |
| `trust_script` | `path` | 用户确认后把这一条路径单独登记进 `config.allowed_scripts`。先看文件真实存在且是普通文件，再 canonical 化后登记（引擎按 canonical 比对，存拼写形式会留下永远命不中的规则）；整体替换配置时 `fallback` / `tunnel_names` 原样带上，否则编辑器随后「保存全局项」会抹掉刚加的这条。返回登记用的 canonical 路径供输入框回填 |
| `pick_script_folder` | — | 设置里「默认脚本文件夹」的「选择文件夹」：系统目录选择器。取消回 `null` |
| `get_script_folder` | — | 新建脚本的默认存储文件夹（绝对路径）。缺省 = 自动化配置旁的 `<配置目录>/scripts` |
| `set_script_folder` | `path` | 设默认脚本文件夹；`""` = 恢复缺省。只收绝对路径，落盘进 `settings.json`，返回生效后的真值 |
| `open_script_folder` | — | 设置里「默认脚本文件夹」的「打开文件夹」：后端按 `script_dir` / 缺省 `<config>/scripts` 现算路径，目录不存在则先建，再用系统文件管理器打开 —— 显示的路径和打开的目录共用同一个解析函数 |
| `save_script` | `name`, `content` | 在默认脚本文件夹新建脚本，**写盘成功后**才把绝对路径登记进 `config.allowed_scripts`：于是刚建的脚本立刻可执行，而写失败不会留下指向空文件的白名单项。`name` 只收纯文件名（无分隔符 / `..`），目录一律由后端定 —— 堵住一次「新建」变成任意路径写入。Unix 上补可执行位 |
| `set_language` | `code` | 切换 UI 语言并写进**软件配置**；`code` 为 `system` 时是「跟随系统」—— 字段从 `settings.json` 里删掉，本次生效的语言现问操作系统。不碰 `config.json`，因此不触发热重载，只广播一次 `netsense://status` |
| `set_theme` | `code` | 切换界面配色并写进**软件配置**：`system` / `light` / `dark` 三档之一，存的就是用户选的这一档，返回值才是当下生效的那一套（`light`/`dark`）。认不出的 `code` 一律拒绝（`sett.theme_rejected`）而不是退回默认档 —— 界面发出一个后端不认的值说明前端有 bug，静默收下只会把它藏起来。与语言同一条判据：不碰 `config.json`，不触发热重载，只广播一次 `netsense://status`（载荷里的 `theme` 是算出来的那一套），并记一条 `notify.theme_set` |
| `get_theme` | — | 界面**此刻**该用哪套配色（`light` / `dark`）。给的是算出来的那一套，不是 `settings.json` 里存的那一档：`system` 要说清现在是什么颜色必须问操作系统（`platform::ui_prefers_dark`，答案缓存 60s），而这一句问话属于后端 —— 决定做一次，五座窗口才是同一份答案。软件设置与日志窗口用它；编辑器在首屏那一批里问一次
（表单不能等状态快照），此后跟着状态广播里的 `theme` 换档；面板只跟着广播走，不单独问 |
| `get_app_settings` | — | 软件设置窗口的一次性快照（JSON 字符串）：语言（以及它是不是「跟随系统」在起作用）、配色那一档（存的是选择，不是算出来的那一个值 —— 这条命令每次窗口获得焦点都会被调，不在这里问操作系统）、开机启动的**系统实况**（问不出来时 `autostart:false` + `autostart_error`）、三份路径与受信脚本目录、备份目录、日志保留天数及上下限、提权通道、平台、版本 |
| `get_app_version` | — | 当前安装的版本号（`CARGO_PKG_VERSION`，编译期写进二进制）。单独成命令是为了托盘面板标题上的版本号**不依赖** `get_app_settings` —— 后者要读许多路径（配置 / 日志 / 备份 / 脚本目录），任一平台相关文件操作失败都会被前端 `.catch` 吞掉；版本号是该「永远能说出口」的那句话，所以走一条最轻、几乎不会失败的路径 |
| `set_autostart` | `enable` | 开 / 关「登录时启动」，返回系统里**实际**的状态（写 plist / `.desktop` / 注册表，真相不在本进程里） |
| `set_log_retention` | `days` | 设日志保留天数（越界按 1–365 夹紧），落盘 + 立刻按新窗口清一次，返回夹紧后的值 |
| `set_log_level` | `level` | 设日志级别（`error` / `warn` / `info` / `debug`）并**当场生效**：除了写进 `settings.json`，还立刻翻动内存里的级别闸门（`log::set_min_level`），不用重启 —— 用户在设置里调到 Debug，下一条采样就落盘。认不出的值按 `info`（默认档）收而不是拒绝：设置里那颗下拉只会发出这四个值，收到别的说明前端有 bug，静默按默认档放行比报错更不影响使用；返回归一后的值 |
| `set_silent_execution` | `enable` | 开 / 关「静默执行」：把偏好写进**软件配置**，开启时并尽量建立免密通道（Windows 常驻 helper / macOS sudoers / Linux sudo），之后应用网络配置不再逐次弹 UAC / 授权框。通道建不起来时偏好照存、`priv` 回落成 `prompt`，下一次应用仍走原生授权（不会静默失败）；返回当前通道状态。关闭只改偏好、不撤销已建通道（撤销走 `uninstall_priv_channel`） |
| `set_show_applied_popup` | `enable` | 开 / 关「应用后弹窗提醒」：把偏好写进**软件配置**。开启时自动与手动两条应用路径都弹出 `netsense://applied` 结果弹窗（逐项列出本次实际写入的设置）；关闭后只走 toast。它只改偏好、不触及任何网络下发，因此出错时只需把勾选框退回磁盘那一档 |
| `uninstall_priv_channel` | — | 撤销 macOS 的免密通道：在一次授权之内删掉白名单包装脚本与 `/etc/sudoers.d/netsense`，并把 `notify.priv_removed` 记进日志。安装通道有两条路：设置里的「静默执行」开关（`set_silent_execution`，主动装一次）与下一次应用配置时顺手装好（`platform::macos` 的 bootstrap 分支，装是下发的副产品）。非 macOS 平台回一条 `pal.priv_unsupported`；界面上那颗按钮在 `platform == "macos"` 且 `priv` 为 `"direct"` 或 `"outdated"` 时出现（旧版通道也留着那条 sudoers 规则，删得掉；等一次应用它会先被换成本版） |
| `open_config_folder` | — | 在系统文件管理器里打开 `config.json` 所在目录（路径由后端现算，界面不自己拼） |
| `open_app_settings_folder` | — | 打开 `settings.json` 所在目录。**不**复用上一条：自动化配置可以来自可执行文件同级，那时两条路径不是一个目录 |
| `proxy_speed_test` | `urls` | 逐个代理地址真的发一次升级检查请求（就是 `check_update` 那个 URL），返回 JSON 字符串数组 `[{url,ms}]`；`ms` 是 curl 的 `time_total` 换算成毫秒，连不通或地址认不出来时为 `null`。之所以非要发真请求：本机端口握手成功并不等于它真能把你代理出去 |
| `mirror_speed_test` | `prefixes` | 逐个下载镜像候选测一次「取校验值」的真实请求，返回 `[{prefix,ms}]`；空串 = 直连 GitHub。探的是 `releases/latest/download/SHA256SUMS` —— 更新时经镜像取的正是这一类 URL，而 api.github.com 不在镜像覆盖范围内（那一批加速镜像只代理 github.com），拿 API 域名测镜像测到的其实是镜像方自己的反代站点。出口用**存着的那个代理设置**（镜像换地址、代理换出口，两个正交，测出来要同时算上两者）；候选并行探测，最慢的一个决定总时长 |
| `update_path_speed_test` | `paths` | 把「选哪条升级通路」统一成一条命令：每项自带 `proxy_mode` + `proxy_url` + `mirror`（前缀式），并行对 `releases/latest/download/SHA256SUMS` 发真请求计时，返回 `[{proxy_mode,proxy_url,mirror,ms}]`；`ms` 为 `null` 表示这条路不通。它合并了原来分开的「代理测速」与「镜像测速」两条调用 —— 出口（代理）与地址（镜像）是正交的两维，必须合在一起测才有意义：单测代理会漏掉镜像那一维，单测镜像会漏掉代理那一维 |
| `hide_update_mirror` | `prefix` | 删掉一个预置镜像（`appconfig::MIRROR_PRESETS` 之一）：记进软件配置的 `mirror_hidden`，而不是把自选列表整个存下来（预设跟着版本走，存一份清单就多一个会说谎的来源）。**正戴着它的那一个会同时退回直连**。返回新状态 `{presets,mirror,hidden_count}`，界面按它重建下拉 —— 否则会显示成「选着一个已经被删掉的镜像」 |
| `restore_update_mirror_presets` | — | 恢复全部被删的预置镜像，不动当前选中的那个。返回同 `hide_update_mirror` 的新状态 |
| `set_public_ip_lookup` | `enable` | 设是否允许查询出口公网 IP（默认开）。关掉后前端不再发 `probe_public_ip` / `get_public_ip`，公网 IP 不外泄，代理面板那一行显示「查询已关闭」。它只控制这次展示性查询，不改变升级请求走哪条路、也不改变任何下发内容 |
| `get_proxy_state` | — | 升级请求出口的现状，JSON 字符串 `{mode,url,system_proxy}`：`mode` 是磁盘上那三态之一，`system_proxy` 只在 mode 为 system 时**现问**操作系统（macOS 一条 `scutil --proxy`，Linux 几条 `gsettings`），问不到就是 `null`。这条命令只在设置窗口打开与保存之后各调一次 —— 不进 `get_app_settings`，那个每次窗口获得焦点都会被调，popup.html 也调它 |
| `set_update_proxy` | `mode`, `url` | 设升级请求走哪条出口：`direct` / `system` / `manual` + 一个 `scheme://host[:port]` 形状的地址。认不出的 mode 或地址一律拒绝（`sett.proxy_rejected`）而不是退回默认值 —— 这一句改的是这台机器的对外流量走哪条路。落盘 + 更新内存里的 `settings`，返回并记一条 `notify.proxy_set`；**不**惊动引擎，这份设置不参与条件求值与下发 |
| `set_update_mirror` | `prefix` | 设安装包从哪儿下：空串 = 直连 GitHub，其余 = 前缀式镜像（`https://host/` + 原 URL，见 `appconfig::UpdateMirror`）。与 `set_update_proxy` 正交 —— 一个换出口、一个换**地址**，可同时生效。它不改「谁说了这个安装包是什么」：SHA256SUMS 与 `.sig` 也经镜像取回，但签名锚在**内置 root 公钥**上（两层信任链，见 `update::verify_trust_chain`）—— 镜像最坏只能让下载变慢或下坏，不能让一个假的安装包通过校验。形状不合法的前缀在保存时退回直连（`AppConfig::clamped`），返回值是**落盘后的真值**（直连为 `""`），界面按它回显 |
| `set_dns_fallback` | `enable`, `servers` | 设「DNS 兜底」：某支网络配置要求「DNS 自动获取」，而回读发现系统里一个 nameserver 都没有时，改下 `servers` 这几台（见 `network::apply_3a`）。默认关闭，**不预置任何公共解析器** —— 服务器由用户自己填：往企业内网塞一台公共 DNS 会打断内网域名解析，而把查询静默导向用户没指定的第三方解析器，本就不该由本应用替他决定。认不出的地址在 `AppConfig::clamped` 里被剔除，而「开着却没有一台合法服务器」会收成关着；返回值是**落盘后的真值**（`{enabled,servers}`），界面按它回显，否则会显示成「填了个错的却已保存」 |
| `export_backup` | — | 导出一份备份：把自动化配置、软件配置、受信脚本目录里的脚本打成一个 JSON 文件写进 `<配置目录>/backups/`，返回文件名。脚本报错只回文本 —— 那里是 `run_script` 的 allow-list，一次静默失败会让用户以为备份是全的 |
| `get_backups` | — | 现存备份清单（JSON 字符串，新→旧）：`[{name,bytes,modified}]`。只列形状认得出的名字，手放进去的文件不会出现在恢复选项里 |
| `import_backup` | `name` | 恢复这份备份。先解析 + `validate()` 再动盘，落盘前把当前文件另存一份进同一个目录；成功文本走 `notify.backup_restored`。恢复后的 `settings.json` 会重设语言与日志保留，并回推 `netsense://status` |
| `open_backups_folder` | — | 在系统文件管理器里打开备份目录（需要时先建出来） |
| `get_strings` | — | 当前语言全部文案（一次拉全，避免逐 key 往返） |
| `get_language` | — | 当前语言的代码，只用于给 `<html lang>` 定值；取词表一律走 `get_strings` |
| `open_editor` / `close_editor` | — | 显示 / 隐藏编辑器（隐藏 = 收回菜单栏常驻） |
| `open_settings` / `close_settings` | — | 显示 / 隐藏软件设置窗口（面板的「设置」走前者） |
| `open_log_viewer` / `close_log_viewer` | — | 显示 / 隐藏日志窗口（面板的「日志」走前者） |
| `close_applied` | — | 隐藏「配置已应用」结果弹窗窗口（label = applied）：只收回窗口、不退出应用；该窗口 `visible:false` 创建，由后端 `emit_applied` 在应用成功（且设置开启弹窗）时拉起，关闭按钮走这条命令 |
| `get_last_applied` | — | 取最近一次「配置已应用」的结果载荷（`null` = 还没有过任何一轮应用）。结果弹窗窗口用它补上事件广播的时序洞：页面加载可能晚于引擎首轮 pass 的广播，那一发收不到，故加载完主动来取一次 |
| `open_logs` | — | 用系统默认程序打开**当前实际使用**的日志目录 |
| `get_log_files` | — | `{ log_dir, files[], max_lines }`：目录里的日志文件清单（新→旧）+ 单次行数上限。目录一并返回，因为日志目录不可写时后端会退到临时目录，界面自己拼的那个路径可能是错的 |
| `read_log` | `name`, `lines?` | 读某个日志文件的**尾部**若干行（`{ name, text, lines, truncated }`）。只接受文件名，名字形状在 Rust 侧重新校验，所以这里递不出目录外的路径 |
| `open_url` | `url` | 打开 URL（Release 页 / 下载链接） |
| `check_update` | — | 查 GitHub 最新版、挑本平台安装包、判断 Homebrew 渠道，并给出「这次能不能就地装」的判定（`installable` / `install_note`） |
| `run_update` | `target`（`check_update` 给出的下载信息，JSON 字符串） | 下载 + 校验 + 安装；进度走 `netsense://update_progress` |
| `relaunch_app` | — | 装好新包后重启软件（macOS）：后端把「杀旧实例 + 等它退出 + `open -n` 新包」交给一个独立进程组的 helper，本命令立即返回、随后本进程被杀掉；其他平台无操作（前端保留「请手动重启」提示兜底） |
| `quit_app` | — | 停监视、退出 |

## 验证方式

`cargo test` 里有一条 `config::tests::action_tags_the_editor_emits_are_the_tags_serde_accepts`
专门盯前端与 serde 的标签字符串（例如 `keep_vpn_connected` 的 snake_case 不是 `keep_vpn`）：
这类错法的表现是「保存报错 / 整份配置加载失败」，而不是某个字段没生效，排查成本很高。

想在不启动 Tauri 的情况下验渲染与序列化，这套 harness 已经入库：`scripts/editor-smoke.mjs` 用 Node 起
`vm` 上下文加载 `<script>`，stub 一个最小 DOM + `window.__TAURI__`（`get_config` 喂
`config.example.json`、`get_status` 喂一份冲突态 `EngineView`），驱动点击/输入后断言那些只有跑起来
才看得见的绑定规则（dns 的三态、禁用动作不进清单、拖卡头与 ↑/↓ 改的只是数组顺序且不许跨支跨类、
常驻动作的字段要原样回到 payload 里、
worker 徽标只在 Active 方案的 THEN 分支或兜底出现且按 `profile_id` 归属过滤、广播不重建用户正在输入的表单）。
`--write-fixtures` 再把它这一次真正发出的 `save_profile` / `save_global` 载荷写成一个文件，
交给 `config::tests::payloads_the_editor_actually_sends_are_the_ones_serde_accepts`，
沿 `ipc.rs` 的 upsert + validate 路径跑一遍 —— 从前端到 serde 的完整链路，不需要任何平台权限。
CI 两处都跑：`validate` job 只跑断言（几秒，免得四条 build leg 各自编译完依赖才发现问题），
每个 build leg 先生成载荷、再 `cargo test`。

## 配置的加载口径

顶层 `schema` 必须是 `1`：字段缺失、或者不是这个数，都不加载 —— 报错里直接写明该改哪里。
不做自动迁移：一份解释不出来的配置，它对「多个 Profile 同时命中」的解释可能和这一版相反，
凭猜出来的语义往网卡上写静态 IP 比停下来危险。编辑器因此从不自己拼 `schema`：它每次只提交**一条**
载荷 —— 一个 Profile（`save_profile`），或 `{ fallback, allowed_scripts }`（`save_global`）—— 由
`ipc.rs` 把它 upsert 进内存里那份已加载的配置，落盘时再统一由 `Config::save` 盖上 `schema`。
整份配置从不从前端往返。

软件配置（`settings.json`）走完全不同的口径，因为它没有「 schema 」这类概念可言：文件不存在就是全部
默认值，格式写坏也只是记一条日志后用默认值起界面 —— 一份读不出来的 `settings.json` 不该让人打不开
NetSense。两个字段之外不放东西的判据，以及「开机启动为什么不进这个文件」，见 `DEVELOPMENT.md` §10.4。
