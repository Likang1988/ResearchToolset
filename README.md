# 科研工具集 ResearchToolset

科研项目全生命周期管理桌面应用，基于 **Rust + Native Shell (NSH)** 构建——Direct2D 原生渲染界面，**无 WebView、无 JS 运行时**，单进程纯 Rust。覆盖课题申报、预算编制、进度管控、成果归档等核心场景。

## 功能特性

| 模块 | 核心能力 |
|------|---------|
| **主页** | 项目经费概览卡片（总额/支出/执行率进度条）+ 任务进度面板，点卡片带项目直达对应模块 |
| **项目清单** | 8 列表格 CRUD、列头排序、勾选/全选、右键菜单（复制整行/编辑）、JSON 导入导出（财务编号冲突确认覆盖）、级联删除（预算/支出/甘特/文档/成果）+ 附件清理 |
| **项目经费** | 三级预算树（总预算/年度/10 科目）+ 执行率进度条（80%/100% 变色）、NSH Plot 环图（类别/时间分布）、科目点击看跨年度支出明细、支出表 CRUD + 凭证附件、Excel 批量导入（模板/拖入或选定即自动预览/批插）、预算导出、重建支出统计 |
| **项目进度** | 原生 Canvas 甘特：任务表+时间轴对齐绘制（周/月刻度、依赖折线、里程碑菱形、今日线、进度实心条）、任务 Modal 表单（依赖多选）、整单事务保存（临时 id 映射回填）、XLSX/JSON/CSV 导出（拖拽排期见 TODO） |
| **项目文档** | 7 列表格、项目/关键词/类型筛选、附件上传/查看/定位/下载/替换/删除（缺失实时核验标红）、Excel 导出、批量删除 |
| **项目成果** | 9 列表格（名称/类型/状态/作者/提交/发表/期刊/备注/附件）、筛选 + 日期范围、附件管理、Excel 导出 |
| **学术活动** | 9 列表格、关键词/类型/状态/日期范围筛选（默认数据边界，空库兜底 2020-01-01~今天）、附件按类型目录归档、Excel 导出 |
| **预算编制** | 三级可编辑树（计划→10 标准类别→条目）行内编辑、单价×数量实时联动、父级递归汇总（金额只在装配时现算，杜绝三处数字打架）、整表单事务保存、明细/汇总/分年度导出（1~10 年比例/平均、元/万元） |
| **小工具** | 间接经费二分法计算器（费率阶梯 20%/15%/13%，含阶梯核算校验行）+ 树形列表工具（增同级/子级/批量子级/行内改名/折叠/导入 JSON/导出 xlsx·csv·json） |
| **设置** | 外观三态（浅色/深色/跟随系统，运行时热切+持久化）、数据库查看/切换/恢复默认（自动补表迁移）、一键重建支出统计、软件简介、使用帮助、操作日志（facets 筛选 + 100 条上限 JSON 字段级 diff）、日志清理（180 天） |

## 技术栈

- **Native Shell (longbridge/nsh) 0.9.0** — 全平台原生 UI 框架；Windows 后端 Direct2D + DirectWrite，界面即 Rust 组件（signal/computed 细粒度响应），无 WebView
- **nsh-core / nsh-base** — 布局（Taffy）、Plot 图表、dialog/select/date-picker/alert_dialog、文件对话框等无皮基础件
- **rusqlite 0.37**（bundled）/ **calamine 0.36** / **rust_xlsxwriter 0.97** / **chrono** / **thiserror 2** — 数据层（均在 core）
- 业务逻辑独立 crate `research-toolset-core`（UI 无关），壳直连调用，**无 IPC**

## 项目结构

```
ResearchToolset/
├── core/                     # 核心库（UI 无关；SQLite + 12 业务服务 + Excel + 附件 + 日志）
│   ├── src/db|excel|services/ …
│   └── examples/             # 迁移校验、数据导出示例
├── native/                   # NSH 壳（本项目 UI）
│   ├── nsh.json              # NSH 工程清单（root=App，纯 Rust 模板）
│   ├── NOTES-API.md          # NSH Rust API 速查/陷阱集（并行开发沉淀）
│   ├── build.rs              # 把 assets/app.ico 编成 .res 打进 exe（RT_ICON+RT_GROUP_ICON，零外部工具）
│   ├── assets/app.ico        # 程序图标（旧 src-tauri/icons/icon.ico）
│   └── src/
│       ├── main.rs           # 入口（run_app：1320×860、AUMID、运行时图标）
│       ├── lib.rs            # 根组件：窗口标题/尺寸 + 侧栏导航 + 页面装配 + 错误横幅 + 启动主题/起始页钩子
│       ├── state.rs          # DbState 单例（便携/源码双路径+last_db.txt）+ AppCtx 信号协议
│       ├── ui.rs             # 共享积木（卡片/页头/**全站唯一按钮皮**/下拉弹层皮/徽章/表单行/空状态）
│       ├── assets_home.rs    # 主页横幅图（旧 public/header.png 缩至 1850 宽转 data: URI 构建期嵌入，生成脚本 .dsh-tmp/mk_header.py）
│       └── pages/            # 10 页（home/projects/fund/progress/documents/outcomes/activity/budgeting/tools/settings）
├── database/                 # 开发环境数据库（迁移自动执行；nsh_theme.txt 持久化外观）
├── tests/                    # core 集成测试基准（fixtures/*.db、golden/schema.sql）
└── README.md
```

历史：`main` 分支为 Tauri 2 + React 版；本分支（`refactor/native-shell`）为原生重构版，`src/`、`src-tauri/`、`public/`、前端工程文件已随重构移除。

## 环境要求

- Rust ≥ 1.85（edition 2024；实测 1.100.1）
- Windows：Windows 10 1809+ / Windows 11，MSVC 工具链（VS Build Tools C++ 工作负载）
- 可选：`nsh` CLI（`irm https://nsh.dev/install.ps1 | iex`），用于 `nsh run` / `nsh package`

## 快速开始

```bash
# 开发（等价 cargo run；nsh run 带日志/热重启）
nsh run native

# 直接跑
cargo run --manifest-path native/Cargo.toml

# 发布构建（二进制 + database/ 数据目录同规便携分发）
cargo build --release --manifest-path native/Cargo.toml

# NSH 打包（exe + 图标 + Inno Setup 安装器，需本机装 Inno Setup 6）
nsh package native --target windows
```

首编约 60 个依赖 crate（约 2–5 分钟）。冒烟钩子：环境变量 `RT_START_PAGE=home|projects|fund|…` 指定启动页。

## 数据与路径规则

- 开发：源码根 `database/database.db`；发布：exe 旁 `database/database.db`（绿色便携，数据跟人走）
- 启动恢复上次数据库（`database/last_db.txt`），设置页可切换任意路径库（自动补表+迁移）
- 测试基准库：`tests/golden/schema.sql`、`tests/fixtures/*.db`（core 引用）

## 打包便携版（免安装）

```powershell
# 1) 发布构建（strip / LTO 实测无收益，见 native/Cargo.toml 上方注释；用出厂默认 profile）
cargo build --release --manifest-path native/Cargo.toml

# 2) 组目录：exe 改名 + 带一份库 + 说明（脚本在仓库根 pack-portable.py，产物进 dist/）
python pack-portable.py
```

产物 = `dist/portable/ResearchToolset/`（含 `ResearchToolset.exe` + `database/database.db` + `便携版说明.txt`）与 `dist/ResearchToolset-v<版本>-portable-win-x64.zip`。实测 v0.2.0：exe 45,288,448 B、zip 17,099,725 B（DEFLATE 9）。批次 D（表格统一）后重打包 = exe 45,276,672 B、zip 17,098,082 B（−11.8 KB，下面体积对比表的量级不变）；批次 E（批量导入拖放 + 选定即自动解析）后 = exe 45,314,048 B、zip 17,103,822 B；同批落点改挂弹窗卡片后 = exe 45,316,096 B、zip 17,105,627 B；升 nsh 0.9.0 后 = exe **46,340,608 B**、zip **17,470,070 B**（框架本体涨 1.0 MB / zip 涨 365 KB）；批次 F（凭证＋号一击 + 拖放落点）后 = exe **46,362,112 B**、zip **17,472,039 B**；批次 G（图标边框与状态色 + 菜单条目结案）后 = exe **46,382,080 B**、zip **17,475,961 B**；批次 J（J-P0..P4 公共件下沉 + `ui::attach_dispatch` 四页分发归一）后 = exe **46,239,744 B**、zip **17,451,008 B**（−142,336 B / −139 KB，与 P2 拆掉的四页分发骨架量级吻合）；批次 K（工具条与下拉盒收口：七份私有 `sel_trigger` 上提 + 标题副题公共件）后 = exe **46,122,496 B**、zip **17,425,746 B**（−117,248 B / −114 KB）；批次 L（撤页名 + 下拉加宽 360 + 项目记忆）后 = exe **46,137,344 B**、zip **17,441,611 B**（+14,848 B = `ui_state.txt` 读写与落点决策）。对比表里 NSH 侧体积按此重述，与 Tauri 版的量级结论不变。

- **exe 改名安全**：数据路径按 `current_exe()/database/database.db` 现算（`state.rs`），与文件名无关；`nsh.json` 不进包，程序不读它（构建期已由 `build.rs` 把图标写进 PE 资源）。
- **不要**带 `database/last_db.txt`、`database/nsh_theme.txt`、`database/ui_state.txt`：那是本机状态，带上会把用户指向别人的库、别人的主题、别人上次停的项目（批次 L 起 `ui_state.txt` = 各页工具条「选择项目：」的记忆，删掉即回到「首次进页」默认）。
- 无代码签名 → 首次运行会有 SmartScreen「Windows 已保护你的电脑」，说明文件里写了怎么办；要消提示需自购 OV 证书或改走 `nsh package --target windows --format msix --sign`。
- `nsh build --release` 对纯 Rust 工程**只出 `.nsh/out/app.json`**（无 bundle，runner 直接挂 root），不产 exe——便携版必须走 `cargo build --release`。

## 核心库独立使用

```bash
cd core
cargo test
cargo run --example dump_project2_budget   # 导出示例项目预算
```

## 与旧 Tauri 版对比：体积与运行开销（2026-12-04 实测）

对照物 = `main` 分支里的旧便携包 `portable/ResearchToolset/ResearchToolset.exe`（Tauri 2 + WebView2 + React 构建产物），新物 = 本分支 `cargo build --release` 的 NSH 壳。同一台机器（Win11、175% 缩放、窗口 2551×2052）、同一份业务数据、各自读自己目录旁的 `database/database.db`；启动耗时用 `PrintWindow(PW_RENDERFULLCONTENT)` 探针（判据 = 客户区 400×300 网格里出现 ≥40 种相异颜色，避开壁纸与未绘制帧的假阳性），内存/CPU 按**进程树合计**（旧版会把 6 个 `msedgewebview2.exe` 一并计入）。

| 指标 | NSH 壳（本分支 v0.2.0） | 旧 Tauri 便携版 |
|---|---|---|
| exe 体积 | **43.2 MiB**（45,288,448 B） | 22.0 MiB（23,054,336 B） |
| zip 后 | **16.3 MiB**（连数据库与说明一起压） | 10.3 MiB（只压 exe） |
| 外部运行时 | **无**（Direct2D/DirectWrite 是系统组件） | WebView2 Runtime：本机单版本 **1.1 GiB**（919 个文件）；Win10 精简版/LTSC 还得先装 |
| 窗口出现 | 253–322 ms | 62–78 ms |
| **首屏有内容** | **315–346 ms** | 624–676 ms |
| 启动到首帧 CPU | 281–359 ms | 141–219 ms |
| 进程数（静置 10 s） | **1** | 7（主进程 + 6 个 webview） |
| 进程树工作集 | **92.5–94.2 MB** | 457.9–463.4 MB |
| 进程树私有提交 | **98.4–99.9 MB** | 410.7–427.7 MB |
| 线程 / 句柄（树） | 106 / 757 | 448–455 / 4,299–4,350 |
| 静置 10 s 累计 CPU | **0.34–0.41 s** | 1.68–2.21 s |
| 静置 15 s 增量 CPU | 0 ms | 0 ms |
| 切三页（清单→经费→文档）后再静置 10 s | 92–99.8 MB（CPU +0.02~0.23 s） | 467.7–473 MB（CPU +0.04~0.16 s） |

读法：**exe 单文件大一倍，运行开销小五倍**。旧版 exe 看着小，是因为它的界面内存几乎全部落在 webview 子进程里（主进程只占 48 MB，树合计 460 MB），而且它依赖系统里那套 1.1 GiB 的 WebView2；新版 exe 大出来的部分 = nsh 框架本体 + bundled SQLite + 主页横幅（`assets_home.rs` 一个文件就 1.2 MB data-URI），换来的是首屏快约一倍、常驻内存约 1/5、进程 7→1、启动 CPU 约 1/5。

两条瘦身实测为负结果，别再做：`[profile.release] strip="symbols" + lto="thin"` → 45,288,448 → **45,701,120 B（反涨）**；砍 `nsh-platform-windows` 的 `emoji-picker/highlight/math/rich-editor/term/websocket` 六个 feature → 44,800,512 B（只省 0.47 MiB）。

## 已知差异与 TODO（相对旧 Tauri 版）

- 工具条只留「选择项目：」+ 项目下拉，并记住上次选中项（批次 L · 2026-12-11，用户拿进度页那一行点名「都按这个来，不要副标题了，只写“选择项目：”；下拉框加宽一些，下拉选项字号要与选中状态时字号一致；默认选中第一项（有全部选项的除外），记住上一次关闭前选中项，下次启动直接进入该项」）。**这一轮整体推翻批次 K 的「标题最左」裁定**——现场理由：壳层顶部本就有一条页面大标题（= 侧栏项名），页内再枚 16px 粗体 = 同一句话讲两遍（经费页「项目经费」+「经费预算」、文档页「项目文档」+「文档管理」+「项目文档 -」三连）。四件事：
  1. **撤页名**：`ui::page_title()` 公共件从皮层删除，经费 / 文档 / 成果 / 学术活动 / 预算编制 五页工具条的粗体页名一并撤下（小工具页那枚「间接经费计算器 / 树形列表工具」= 子工具真名，与页头不重复，**保留**）；四页副题一律「选择项目：」（原「项目文档 -」「项目成果 -」随旧排版退场）。
  2. **加宽 + 字号对齐**：`TOOLBAR_SELECT_W` 280 → **360**（12px 字约容 26 汉字，实测 20 字长名「4768 基于深度强化学习的智能机器人自主决策机制研究」整条不再截）；弹层条目 `sel_item` 字号 13 → `FS_FIELD`(12) = 与框内当前值同字号，并撤 `ITEM_CLASS` 的 `selected:font-medium`（选中行加粗正是「选项比选中态大一号」的来源）。
  3. **默认落点**：`state::startup_project(key, ids, can_be_none, default_first)` 一个纯函数表达全部口径 —— 有「全部…」档的页（文档 / 成果）无记忆时**仍停全部**（用户括注的除外项），没有的页（进度）与有「未选」档但按口径该抢首项的经费页 → **下拉第一项**。
  4. **记忆**：每次真切一项都写 `database/ui_state.txt`（`key=value` 行式，与 `last_db.txt` / `nsh_theme.txt` 同族的本机状态；键 `project.fund` / `project.progress` / `project.documents` / `project.outcomes`；「全部 / 未选」**也记**（空值），否则下次启动会被抢回首项）。跨页跳转（`goto_project` 进经费页）同样记账。库里没有该 id（被删 / 换库）→ 落回默认，不炸。便携包**不带**此文件（`.gitignore` 三条本机状态一并补齐）。
  测试 7 → **10 条**：`ui_state_tests`（编解码稳定 + 三类页面默认 + 记忆优先 + 脏值兜底 8 组断言）、`toolbar_skin_tests::toolbars_share_label_width_and_no_page_title`（页名塞回来就红）、`popup_items_match_field_font_size`（条目字号回 13 或选中行回粗就红）。**验证**：`.dsh-tmp\verify-remember.ps1` 端到端四段全绿（清记忆首进 → 文件出 `project.fund=1`；手写末项 → 四页重启直进该项；写空值 → 经费停「请选择项目…」文档停「全部文档」；写脏 id → 落回默认）；`.dsh-tmp\shot-open-select.ps1` 真鼠标（SendInput）点开下拉实拍弹层与触发框同字号同字重（`.dsh-tmp\shot-open-fund2.png`）；六页工具条裁切对比 = `.dsh-tmp\shot-m-all.png`。⚠️ 弹层是**另一个顶层窗口**，`PrintWindow` 拍不到（实测焦点描边亮了、画面没弹层）→ 这一步必须 `Graphics.CopyFromScreen`。release 重打包 = exe **46,137,344 B**（+14,848 = 记忆机制）、zip **17,441,611 B**。

- 工具条与下拉盒全站收口（批次 K · 2026-12-11，用户带四张截图点名「这些页面的副标题+下拉选框的样式不一致，统一起来」）：**⚠️ 本条的「页面标题永远最左」版式已被同日批次 L 整体推翻（页名撤下、下拉加宽到 360、弹层字号改 12）；本条保留的是当时的清点现场，以及「统一优先」那一半——私有触发器皮已全部上提，不再回退。** 现场清点 = 工具条标题 16|18 两档、副题 12px 正文色|13.5px 次级色|13.5px 正文色三种、下拉盒 **7 份私有实现**（`fund` / `outcomes` / `progress` / `activity` / `documents`×2 / `projects` / `settings`），差别落在 内衬 `px_2`|`px_3`、高 28|30|32、边框 `theme().border`|`theme().input`、有无 hover、有无 truncate、定宽用 `w`|`min_w`、有无 `flex_shrink_0`。取值以**学术活动页**为基准（沿用 2026-12-03 按钮那轮「都按学术活动页的来」）：标题 16/SEMIBOLD/正文色、副题 13/`ink_secondary()`、盒 = `px_3` + radius 4 + 1px `theme().border` + focus 描 accent + `field_bg()` 底 + **hover 换 `hover_bg()`（原只有文档页有，全站补上）** + 当前值一律 `truncate`；四条带项目下拉的工具条统一 **280×28**（原 240|280|300 宽 × 28|30|32 高混用；长项目名截断，进度页 240 宽本来就在截断，不算新行为）。**顺序一并统一：页面标题永远最左**，其后才是副题与下拉（原文档/成果页是「副题 + 下拉 + 标题」，标题被挤到中间）；副题文案随旧排版退掉破折号、统一全角冒号（「项目文档 -」→「项目文档：」，与进度页「选择项目：」同形）。`date_field`（日历触发框）也吃同一副 `field_box` 皮（此前 `px_2` + `theme().input`，与同排的下拉差一档）；页内 7 份私有 `sel_trigger` 全部收成转调壳，`activity::sub_label` 同样转调。**有意保留**：进度页工具条 = 按钮栏，旧页没有页面标题，不硬加。测试 4 → **7 条**（`toolbar_skin_tests` 三条源码级钉：页内不得长回私有触发器皮 / 四页工具条必须吃 `TOOLBAR_SELECT_W` / 标题副题必须走公共件——行为测试要真渲染才看得见，而「又抄了一份」这件事本身就写在文件里）。**验证**：`.dsh-tmp\shots-pages.ps1` 按 `RT_START_PAGE` 逐页拉起 + `MoveWindow` 钉同一张 2200×1500 画布实拍，改动前（`git stash`）后各一遍 = `shot-b-*` / `shot-k-*` 四对（含未点名的活动/清单/设置三页回归核对）；release 重打包 exe 46,239,744 → **46,122,496 B**（−117 KB = 七份私有皮的机器码）。⚠️ 截图脚本必须先 `SetProcessDPIAware()`：PS5.1 默认 unaware → `GetClientRect` 给的是 ÷1.75 虚拟化尺寸，位图按它分配就把右下半张窗裁掉了。

- 凭证图标加了边框与状态色（批次 G · 2026-12-10，用户点名）：＋ / 📎 不再是一颗裸字符，常显 1px 边框 + 四档状态 —— 无附件 = 中性边框、有附件 = accent 边 + 6% 蓝底、文件缺失 = 红边、文件正拖到上面 = accent 边 + 12% 蓝底（比常态重一档，看得出「现在松手就行」）。旧 `.voucher-btn` 只有字号 14 + 手型，无边框无底色 = 有意偏差；边框走 border-box ⇒ 24×24 不变、列宽行高零位移。实拍 `.dsh-tmp\o-del-menu.png`。
- 凭证 📎 菜单（以及所有页级菜单）**点任何一项都不起作用**——已结案（2026-12-10）：真因不在命中测试、不在背板、不在几何 —— 探针（临时 `eprintln!`）证明**条目收得到按下**；真因是**菜单条目所在的子树会在这一回合里被 `close()` 拆掉**，而 NSH 不轮询「发条目的 owner 本回合被 dispose」时 `spawn` 出来的任务 ⇒ 动作全丢，现象恒为「菜单关掉、什么都没发生」。与 close 在动作前还是在动作后**无关**（四种排法全试过）。修法用框架正经原语 `nsh_core::element::after_render`（**detached owner**，在本次更新的视图全部做出/拆掉之后、批发出之前跑一次；对照 `after_answer` 明确「owner 先被拆就不跑」= 正是本例的反面），包在共用件 `ui::menu_row` 的 `on_press` 外面 ⇒ **一处修好 7 个页级菜单**（凭证五动作、导出 Excel / 导出附件、清单页右键、文档/活动/成果行内附件菜单、小工具树右键），且 close-then-act 的旧序照抄不变。实拍：「删除」出确认框（未点确认，无数据变动）、「替换」出系统选择框（标题「选择凭证文件」、无扩展名过滤 = 与旧版 `open()` 一致）。教训入档：**任何「点完即拆自己」的浮层（菜单/气泡/内联弹层）里都不许同步 `spawn`**。

- 凭证附件「＋」收成一击（批次 F · 2026-12-10，用户点名）：旧 `ExpenseManagementPage.tsx` 无论有无附件都是**先弹菜单**（空行菜单里只有「上传附件」一项 = 白多点一下）；现在 **＋ 点击 = 直接开系统文件选择框**，并且**＋ 本身就是拖放落点**（旧版无拖放）：文件悬在按钮上时描 accent 边 + 6% 蓝底，松手即 `save_attachment` 落库、该行翻成 📎。📎（有附件）**仍走旧菜单**（查看/下载/替换/路径/─/删除，同序同皮）——菜单在那儿是多功能的，不是多余一层。三条入口（选择框 / 替换 / 拖放）共用新拆的 `Ctl::voucher_attach`（= 原 upload 臂原样搬出，业务逻辑一字未改，仍是 core 的 `attachments::save_attachment`）。拖放不收扩展名白名单（`ui::first_dropped_any`，与旧版选择器 `open()` 无过滤一致，多一个 `is_file()` 护栏 = 拖目录/不存在的路径不会被吞）。偏差：落点只有 24×24 那枚按钮（NSH 命中以 Modal 为界，见批次 E 那节），不做整行/整列热区。**验证**：＋ 点击直接出对话框已实拍（`.dsh-tmp\g-vf.png`，菜单不再出现）；拖放与「选中→落库」这两步仍待人手（本会话三次驱动 Win11 跨进程对话框都失败：`SetWindowText`+`WM_COMMAND/IDOK` 不提交、Alt+N 抢焦点后键入不进文件名框，见 NOTES）。测试 3 → 4 条（`first_dropped_any_ignores_extension_not_existence`）。

- nsh 0.8.0 → **0.9.0 升级（2026-12-10，文件对话框全族失效的结案）**：0.8.0 里 `nsh-platform-windows::file_requests` 把可能无效的 owner 句柄硬塞给 `IFileOpenDialog::Show(Some(hwnd))`，对话框开不出来、失败码又落进「用户取消」分支（`ERROR_CANCELLED → Ok(None)`）⇒ **既不弹框也不报错、日志一片安静**。本壳受影响的是整族文件请求：批量导入「选择」、凭证 上传/替换/查看/下载/路径、导出 Excel 另存为、文档/活动/成果页附件上传。0.9.0 的改法 = `presenting::window_for(surface).map_or(0,…)` + `(!owner.is_invalid()).then_some(owner)`（无可见窗口就传 None），实测点「选择」系统文件框正常弹出（标题「选择支出导入文件」、筛选 `Excel (*.xls…)`、宿主 = 本壳 exe、不再自杀）。升级代价只有 1 处 API 改名（`set_clipboard` → `set_clipboard_text`，清单页右键复制），其余 12 个 feature 与全部用面兼容，告警数不变；`cargo` 依赖树连带 nsh-base/engine/gpu/i18n/js/macros/updater 一起翻到 0.9.0。

- 批量导入支持「拖文件进窗口」+「选定即自动解析预览」（批次 E · 2026-12-10，用户点名加的增强）：旧 `BatchImportDialog.tsx` 只有 `open()` 选择器、且选完必须再点一次「解析预览」；现在两条入口（选择器 / 拖放）合流走 `import_adopt` → 立刻解析。拖放 = NSH 原生 `onFileDragEnter` / `onFileDragLeave` / `onFileDrop`（载荷 `FileDragEvent` / `FileDropEvent` 在 `nsh_core::prelude`；Win32 侧 OLE `IDropTarget` + `CF_HDROP`，**子树里有监听才 `RegisterDragDrop`**，随弹窗挂载/注销，`nsh.json` 无需声明）。监听挂**弹窗卡片**（新壳 `ui::dialog_shell_files`；NSH 的拖放命中**以 Modal 为界**——`input::file_drop_target` 从最内层视图往上找监听，撞见 `ViewKind::Modal` 即返回 None，所以原生弹窗开着时挂页根/窗口的监听永远选不到，实测就是🚫）⇒ 弹窗的标题栏、体、页脚任意位置松手都算落点，弹窗以外（遮罩）照旧🚫。拖入时「选择文件」那一行描 accent 边 + `accent@.06` 底、提示行翻成「松开鼠标即可载入该文件并自动解析预览」。uris 由 `Url::from_file_path` 造（`file:///D:/x/%E4%B8%AD%E6%96%87.xlsx`），`ui::file_uri_to_path` 负责还原（百分号按 UTF-8 解码 / 盘符前那个多出来的 `/` / `file://localhost/` / UNC / 少一个斜杠的 `file://D:/…`），`ui::first_dropped_file` 按 xlsx·xls·csv 白名单挑第一个**确为文件**的路径，一个都不合服走行内「无法导入：…」。偏差（逐条）：① NSH 无虚线边框能力 → 落点高亮用**实线** accent；② 「选择文件」那一行现包进 radius 4 的边框盒（旧版是一行裸控件），为的是让落点看得见；③ 选择器出错旧版静默无反应，本壳改行内「打开文件选择器失败：…」；④ 确认导入仍要人工点（旧语义不动）。**验证状态**：URI 解码 + 白名单 = 3 条单元测试绿（`cargo test --lib`，中文带空格文件名 / UNC / 少斜杠来源都钉住）；「落路径 → 自动解析 → 预览表 + 共解析 N 条」端到端实拍绿（3 行 xlsx，反斜杠路径回填显示，`确认导入` 由灰转蓝）；校验失败态也实拍（红字「导入文件校验失败：第 4 行存在无效的费用类别…」+ 按钮回「解析预览」）。**两件待人工复核**：真 Explorer 拖放（第一版监听挂页根 → 用户实测⛔拖不进，已按「NSH 拖放命中以 Modal 为界」改挂弹窗卡片，待再拖一次确认；本会话的合成 OLE 拖拽起不动，`DoDragDrop` 卡在模态循环里）与系统文件选择器是否弹出（自动化里既没弹也没报错，详见 NOTES-API.md 批次 E）。
- 表格全站统一成「支出管理表」形态（批次 D：外观 + 列宽拖拽）：唯一实现 = `ui::Cols`（列宽信号 + 表头右缘 6px 把手 + 让位列 + `title` 提示），常量照旧 JS `COL_MIN_W=40` / `COL_MAX_W=600` / 把手 `width:6` / `hover`+拖中 `accent@.4` / `cursor:col-resize`，**列宽不持久化**（旧版也不）。覆盖 7 张表：经费页支出表与预算树、清单、文档、成果、活动、设置页日志表；预算编制树 `.bt-tree` 与甘特左表 `.tl-tree` 是另一族真值，**有意未并入**。按「统一优先」授权的偏差（逐条）：① 旧页多条弹性列（成果/活动 4 条、预算树 3 条）→ **只留 1 条让位列**＝该页主文本列，其余弹性列转可拖定宽（取旧 `min-width` 档 140/130/140/160）；② 文本格一律带全值 tooltip（旧只有支出表写 `<td title>`）；③ 表头一律居中（设置页日志表头原为左对齐）；④ 勾选/单选格表头与行格统一左贴（文档页行首框原居中）；⑤ 日志表首次进 `head_row` 皮、行分隔线统一 `row_line()`；⑥ 让位列的实现从 CSS `1fr` 换成「实测容器宽 → px 轨道」，因为 NSH 的 `1fr` 不受最小宽约束（成果/活动页定宽之和 930~940 时让位列被压到 ~70、拖动可压到 0，行级 `min_w` 又被 `.w_full()` 压过无效），现按旧 fixed 表格真值实现「放不下时定宽按比例回缩、谁都不归零」。拖动语义 = 旧版：拖某列时其余列让位、拖过一下吞掉紧随的排序点击。
- 表格家族边角回归 + 右键菜单收口（批次 C4）：经费页预算树父行底色改回旧三档（选中 `--row-selected-bg` > 总预算 `--total-row-bg` > 父行 `--header-bg`，此前两档是自创灰）、父行数值格补 `font-weight:600`、树标签格字号 13→12、执行率进度条轨道改 `--track-bg`、百分比字色改 `--text-secondary`、折叠箭头 hover 底 = 旧 `rgba(26,115,232,.1)`（**另一支蓝** #1a73e8）；清单页右键「复制」菜单转调 `ui::menu_backdrop`/`menu_at(Context)`/`menu_row`（旧 `.context-menu`：120 / 4 / 8 / 6·12 / 12），顺带修掉那页背板 `.inset(0)` 在 `overlay()` 里撑不开导致「点外面关不掉」的老问题。有意偏差：箭头 hover 的字色变蓝在 NSH 做不到（hover 样式改不了子文本）。
- 筛选条全站收口（批次 C3）：唯一实现 = `ui::filter_bar()`（旧 `.expense-filter` 全站只有一套：`--bg` 底 / `gap:6px` / `padding:8px 12px` / 1px `--border` / radius 8 / 可换行）+ `ui::page_bg()`（旧 `--bg` #f5f5f5/#1f2123）+ `ui::FILTER_FIELD_H = 28`。修掉此前 6 页 6 样：底色 4 种（清单白、成果/活动/设置各一档自创灰、经费无底）、内衬与 gap 两种、圆角有硬编码，**文档页连容器都没抄**（旧页有 `.expense-filter`）；条内控件高度统一 28（旧条内 input/select 没写 height ≈ 自然高 28；表单里的框仍 30 = 旧 `.form-group input` 档，两档并存才对），此前只有活动页用对的 `Kind::Filter`（旧 `.expense-filter button{padding:4px 10px;background:var(--bg)}`）现覆盖到清单/成果/经费/设置/文档五页条内按钮。（批次 D 收尾时才发现经费页 `sub_filter` 与设置页日志筛选条仍是**同值手写**，现已一并转调 `ui::filter_bar()`。）
- 勾选框 / 单选全站收口（批次 C2）：`ui::check_box` / `check_box_mix`（半选）/ `radio` 一支（16×16、radius 4、1px `--border`、未选 `field_bg()`、选中 `accent()`）。旧版这两样是**浏览器原生控件**（fluent.css 无任何 checkbox/radio 规则）→ 没有旧皮可抄，只能定一支统一；此前 5 页手绘分歧 = 18/16 两尺寸、r3/r4 两圆角、未选底三种、勾字号 11/12、进度页干脆不画勾。半选已具备但**未接线**（旧版 4 处「全选」部分选中时显示未选，照旧）。甘特左表 checkbox 与设置页 `radio()` 组件是另一族真值，未动。
- 表格皮全站收口（批次 C1）：唯一实现 = `ui::table_frame` / `head_row` / `head_cell` / `head_box` / `cell` / `cell_box` / `empty_row`（旧 fluent.css 里**没有**元素级 `table/th/td` 规则，数值取自 `.table-frame` / `.data-table thead th` / `tbody td`）。修正四处抄漏：表头**字重 500**（活动/经费/成果此前没写）、表头**列间 1px 竖线**（清单/文档此前没有）、表头底色回到 `--header-bg` #EEE（此前 9 页用 NSH neutral 的 `theme().muted` #F7F7F7，浅一档）、数据格字号统一 **12**（此前 12/13/13.5 三档混用）；行高按旧 `height:32px` 的**下限**语义改为 `min_h(32)`（死高会截两行中文）；清单页选中行底色按旧 `.selected-row` 改为 `--selected` 10% 蓝（原用 #cfe3f5 实色档，那是预算树/预算编制的另一档）。删掉两个无依据自造件 `ui::badge` / `ui::cell_text`（都 0 调用点，旧 CSS 无 `.badge/.tag/.pill`）。两条有意偏差：旧排序表头是 `:hover` 变蓝，NSH 改不了子文本色 → 改为当前排序列常亮；旧表头 `position:sticky` 无框架等价 → 全站「表头不进滚动区」。
- 表单回车提交全站补齐（批次 B6）：旧版有 6 个表单体是 `<form onSubmit={handleSubmit}>`（清单/文档/活动/成果 4 个新增编辑框 + 经费页的预算框、支出框），其中单行 `<input>`（含 `type="number"`）里回车 = 点「保存」；现在这 6 个框逐一对上。两处**有意不接**：`<textarea>`（旧版回车是换行，现各页多行框同旧版不提交）与日期框（旧 `<input type="date">` 回车也提交，本版换成了日历弹层 `ui::date_field`，没有回车语义）；进度页任务表单旧版本就不是 `<form>`，同样不接。各页局部 `field()`/`text_box()` 的返回类型因此由 `AnyElement` 收成 `Input`（只为能在调用点串 `.on_submit`，渲染零变化：文档新增框与改动前逐像素相同，差异 0.111% 全在触发按钮的 hover 态）。
- 弹窗与菜单外壳全站收口（批次 B）：唯一实现 = `ui::dialog_shell` / `dialog_shell_fixed` / `close_x` / `footer_pair` / `menu_at` / `menu_row` / `menu_divider` / `menu_backdrop`（数值逐条照旧 `.dialog-overlay`、`.dialog-container`、`.context-menu`、`.voucher-menu`、`.tl-menu`）。外壳无边框、`radius 8`、`shadow`、`max-w/max-h 90%`、体 `padding 20 / 可滚`、足 `padding 12·20` + 右贴 gap 8；底色 = `ui::field_bg()`（旧 `--surface`，此前 4 页用 `theme().card` 的灰底属偏离）。清单页 7 处手抄弹窗全部转调；文档页「附件动作窗」与成果/活动/经费三页的行内附件菜单改为**页级定位菜单**（旧 `.voucher-menu` 本就是从按钮处 `position:fixed` 弹出，之前抄成了表格里的 `absolute`，会被卡片裁切）；进度页任务表单也进三段式壳。修正三处旧实现的假数值：清单页确认框 600→420、表单框 600→500、表单两列 12→16，确认框正文字号回到旧继承值 12px。
- 交互反馈全站对齐（批次 A）：强调色统一 `ui::accent()`=#0078D4/#4CC2FF（NSH 出厂皮是 shadcn neutral，`theme().primary`≈近黑，此前被当旧页 `--accent` 用 → 勾选/选中发黑）、hover 统一 `ui::hover_bg()`、选中行 `ui::row_selected()`、禁用 `ui::DISABLED_OPACITY`、按下 `ui::PRESS_OPACITY`；输入框/下拉/日期框都有焦点蓝描边与手型，字号取旧 `--font-size`=12，金额列等宽；文档页三枚按钮改按旧语义置灰。
- 控件底色全站统一 = 旧 `--surface`（浅白 / 深 `#2c2e31`，`ui::field_bg()`）：输入框、多行框、下拉与日期触发框、以及 `Kind::Normal`/`Kind::File` 按钮同色；只读框走 `ui::field_bg_readonly()`（旧 `input.disabled-input` 的 `#eee`）。此前实测到 `theme().input` = 中灰 #A3A3A3（经费/成果/进度三页 `field()` 曾拿它当底）、文档页两处下拉触发框无底（透明）、`theme().card` = #F5F5F5（按钮灰底），是「灰/白/透明」三种观感的来源。有意保留透明的只有表内行内编辑格（预算编制、工具页树改名、甘特），它们与旧 `.bt-input`/`.tl-input` 一致：透明底 + hover/focus 才上色。
- 控件圆角全站统一 = **4**（`ui::FIELD_RADIUS`，旧页 `button`/`input`/`.project-selector` 都是 4px）：输入框、下拉触发框、日期框、弹窗与右键菜单里的按钮同弧度；面板类容器（卡片 / 弹窗外壳 / 表格外框 / 菜单外壳 / 筛选条容器）仍是 `theme().radius`=8（旧 CSS 亦然）。偏差一条：旧 `.expense-filter` 内的 select/input 写的是 8，现按本轮指示与全站控件取平。
- 日期输入已用 `nsh_base` 原生 `DatePicker`（日历弹层，`YYYY-MM-DD`）替换旧 `<input type="date">`，覆盖 6 页 15 处筛选/表单框（见 `ui::date_field`）；旧页文本框上的鼠标滚轮逐段步进未复刻（弹层选日即可，属旧页增强交互）。甘特内联日期格仍为文本框（旧页也是文本框+自绘日历小控件）。
- 甘特：拖拽排期/改工期、行上下移、升级降级均已复刻；仅**折叠状态持久化**（旧页存 localStorage）未做，缩放级别同理——每次载入按数据重选。
- 附件动作为居中奖窗（NSH 无贴行浮层锚定，等价 popover→modal 取舍）；下载附件重名走覆盖（旧页同行为）。
- 设置页显示程序版本（旧版没有）：「软件简介」卡片首节 + 卡片列底部常驻页脚各一处，文案「科研工具集 v0.2.0 · 原生壳（NSH · Direct2D，无 WebView）」。版本号唯一真源 = `native/Cargo.toml` 的 `version`（`env!("CARGO_PKG_VERSION")` 构建期取值，与 `nsh.json` 的 `version` 保持同值），发版只改这一处。
- 侧栏两处按用户要求调整：折叠/展开按钮**位置不变**（仍在「设置」之下，与旧页同序）但修好了对齐（折叠态内容居中，此前 chevron 顶在左边与图标列错开）；选中项左侧的 3px 强调条**两态同位**（旧页展开态 `left:-6px` 贴侧栏左缘、看着像跑到按钮外面，属有意偏离）。
- 进度页分界竖条按用户要求去掉旧页顶端的三枚箭头（靠左/居中/靠右）与条上 grip 点，只留可拖的 5px 条（悬停 `col-resize` 光标）；三档宽度仍在按钮栏「右侧最大化 / 平均显示 / 左侧最大化」。拖动改为「按下记锚点 + 按增量位移」，松手即结束。
- 单元格键盘 Tab 焦点链未做（旧页依赖浏览器原生 Tab；NSH 需自建焦点管理，鼠标路径不受影响）。
- 旧便携包 `portable/ResearchToolset.exe`（Tauri 版）已移除，需要请回 `main` 分支取。

## 作者

- Likang1988

## 许可证

核心库 `research-toolset-core` 采用 **GPL-3.0**（NSH 框架为 Apache-2.0，兼容链接）。
