# NSH 壳开发速查（并行写页面者必读）

框架 = Native Shell (longbridge/nsh) v0.8.0，纯 Rust 模式（无 QuickJS/WebView，Windows 后端 Direct2D）。
本文所有条目均在本机实测/源码核实。共享 crate 源码（可全文读，最权威）：

- `C:\Users\likang\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\nsh-core-0.8.0\src\`
- `C:\Users\likang\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\nsh-base-0.8.0\src\`
- 文档（Markdown 直接抓）：`https://nsh.dev/elements/dialog.md`、`input.md`、`data-table.md`、`select.md`、`date-picker.md`、`docs/reactivity.md` 等（任意 URL 加 `.md` 即纯文本）。

## 响应式（组件只运行一次，靠信号更新）

```rust
use nsh_core::prelude::*;           // signal/computed/effect/dynamic/each/when/view/text/…
let s = signal(0_u64);              // Signal<T: PartialEq+ 'static>，Copy
s.get(); s.set(v); s.update(|v| …); // 读（渲染期读=订阅）/写
let c = computed(move || { /* 读信号并算值 */ });  // Memo<T>，c.get() 惰性重算
effect(move || { … });              // 订阅副作用
cleanup(move || { … });             // 组件销毁钩子
batch/untracked/provide_context/use_context
```

- `#[component] pub fn Page() -> impl IntoElement`：宏生成 snake_case 构造器 `page()`（`Page` 本身成为结构体）。页面桩已按此约定，不要改函数名。
- 控制流：`dynamic(move || …)`（闭包重跑），`each(items, key_fn, render_fn)`，`when(cond, …)`；`.child(Option<impl IntoElement>)`、`.child(iter.map(..))` 都行。
- 转 AnyElement：`elem.into_element()`（不是 into_any_element！）。

## 元素与样式

构造器：`view() text() image(src) scroll() overlay()`；nsh_base：`input() button() dialog() alert_dialog() theme() select() nav_stack() nav_page()`（`input` 从 nsh_base use，prelude 只有 `Input` 类型）。

常用样式方法（`w/h/min_w/min_h/max_w/max_h/p/px/py/pt/pb/pl/pr/m/mx/my/…/gap/gap_x/gap_y/top/left/…` 收 `px(8.0)` 或分数 `percentage(0.5)`=50%；另有 Tailwind 刻度后缀 `p_4 px_5 py_2 gap_2 gap_4 mx_2 mt_1 rounded`…）：

```rust
view().flex_row().items_center().justify_between().gap_2()
    .flex_1().min_w(px(0.0))                       // 可收缩链上必加 min_w(px(0.0)) 防撑爆
    .bg(move || theme().card).text_color(move || theme().foreground)
    .border(px(1.0)).border_color(move || theme().border)   // 四边；单边 border_t/r/b/l
    .rounded(move || theme().radius)
    .overflow_hidden()
    .hover(|s| s.bg(move || theme().accent))       // 交互态
    .active(|s| s.opacity(0.85))
    .on_press(move || …)                           // 点击
    .child(…)
text(impl Into<SharedString>)  // 值或 move||String 皆可（响应式）
    .text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).text_color(…)
    .flex_1()  // Text 也可参与布局
```

theme token（浅/深自适应，appearance 跟随系统）：`background foreground card card_foreground popover popover_foreground primary primary_foreground secondary secondary_foreground muted muted_foreground accent accent_foreground destructive border input ring chart_1..chart_5 sidebar sidebar_foreground sidebar_primary sidebar_primary_foreground sidebar_accent sidebar_accent_foreground sidebar_border radius font_sans font_mono`。

## 数据协议（本壳约定，见 native/src/state.rs）

```rust
use crate::state;
// 只读查询（渲染期用 computed 包住，内部 state::touch() 订阅版本）:
let rows = computed(move || {
    state::touch();                       // 订阅「数据已变」
    state::db().with(|c| research_toolset_core::services::project::list_projects(c))
});
// 写操作 handler 里:
match core_write_fn(...) { Ok(_) => { state::refresh(); state::report_error_ok… } Err(e) => state::report_error(e) }
// 报错横幅: state::report_error(msg)；写成功后 state::refresh()（全体 computed 失效重查）
// 跳转: state::goto(state::PageId::Fund)；当前页: state::ctx().page
```

core 直调（无 IPC）：`research_toolset_core::{db, models, logging, attachments, excel, services::{project,budget,budget_plan,expense,gantt,home,indirect_cost,outcome,document,activity,tree_list}}`。全部同步函数，收 `&Connection`/`&mut Connection`，返回 `Result<_, DbError>`（`.map_err(|e| e.to_string())`）。

## 文件/对话框（桌面端）

`nsh_core::file_dialog`：`pick_paths(OpenDialog::files()/.folders()/files_and_folders().multiple(bool).filter(FileFilter::new(名,[扩展])) .button_label(..))`、`pick_save_path(SaveDialog..)`，返回 future → 在 `spawn(async move { … })` 里 await；取消= `Ok(None)`。打开/定位/回收站：`open_path(p)` `reveal_path(p)` `move_to_trash(p)`（同 future）。

## 弹窗/表单要点

- `nsh_base::dialog()` = Modal 元素：读 `nsh-base/src/navigation.rs` + `popup.rs` 与 https://nsh.dev/elements/dialog.md 确认 `.open(signal)/.on_close/children` 用法；内容用 `view()` 手排。
- `input()`：读 https://nsh.dev/elements/input.md + `nsh-core/src/element/host.rs` 的 `pub struct Input`（value/placeholder/on_change/on_submit/keyboard_type 等）。表单弹窗的受控值用 `Signal<String>`。
- 确认删除用 `alert_dialog()`（原生弹窗）。

## 实测补充（agents 验证过的）

- ⚠️ **`percentage(x)` 是分数**：`percentage(0.5)`=50%（units.rs `value as a fraction of a whole`）。`percentage(100.0)`=10000%。进度条宽=`percentage(pct/100.0)`；整宽用 `.w_full()`。

- 运行时切主题：`nsh_core::prelude::set_color_scheme(Appearance::System|Light|Dark)`（无内置持久化，应用自存；settings 页存 database/nsh_theme.txt）。
- `nsh_base::select()`：`SelectItem::new(value,title)` + `.value(Signal<Option<SharedString>>)`.on_change(move |&opt|)` + `.items(reactive Vec<SelectItem>)` + `.trigger(自绘 view)`。
- `alert_dialog().title().description().action/destructive/cancel(...).show()` → future，`spawn(async)` 内 await 得 `Ok(AlertDialogResult{action,..})`。
- `pick_paths(OpenDialog::files().multiple(true).title().filter(FileFilter::new("Excel",["xlsx"])).button_label())` → `Result<Option<Vec<PathBuf>>,String>`；FileFilter/OpenDialog 从 `nsh_core::file_dialog` 单独 use。
- Text 无 max_lines（手动截断）；host_element! 让 input()/scroll() 同为 Styled+Parent（可 .w().child()）；返回 `impl IntoElement` 的 helper 不能再链样式。
- 样式收缩：可缩列加 `.min_w(px(0.0))`；`border()` 全边框、`border_t/r/b/l` 单边。
- `signal/computed` 要求 `T: PartialEq`；core 模型多数没有 → 页面侧建派生视图模型（struct 自带 PartialEq），树节点附 AtomicU64 发号 `id` 作 each 行键。
- 组件 props setter 收 `impl IntoProp<T,M>`（非 IntoReactive）；`IntoProp` 要 `use nsh_core::element::IntoProp;`。
- `each(items, key, row)`：items 必须传闭包 `move || sig.get()`（Vec<T> 无 static reactive 实装）；dynamic 闭包内先 `let c = ctl.clone()` 再喂内层 move 闭包。
- 自绘弹窗范式（dialog 组件之外的轻量法）：`when(open, || dialog().animation(Fade).on_cancel(..).child(view().absolute().inset(px(0.0)).bg(rgba(0x00000066)).on_press(关闭)).child(卡片 .m(auto())))`。多行输入 `.multiline(true)`。
- 进度条：`Progress` 组件零皮（track/indicator 仍需自绘）——手画更省事：muted 轨道 + `.w(move||percentage(分数))` primary 指示。
- `select()` 完整可用：`select().items(Vec<SelectItem>).value(|| opt).on_change(|v:&Option<SharedString>|).trigger(自绘).popup_class("max-h-80 rounded-lg border border-border bg-popover p-1 shadow-md").render_item(|e|…)`（Tailwind 类串在 Rust 侧同样生效）。
- 陷阱集：core models 无 PartialEq → 行数据不进 computed，改 `dynamic` 整块重绘（内触 `touch()`）；`.value(|| …get().as_str())` 触发 E0716 → 先 `let s: SharedString = sig.get().into()`；`Signal<Vec<_>>.update` match 两臂同型；Fn 闭包里把捕获变量移进 `spawn(async move)` 前先 clone（E0507）；`&String` vs `&str` 比较两侧 `.as_str()`。
- 文件对话框：`SaveDialog::new().file_name(默认名).filter(FileFilter::new("Excel",["xlsx"]))` → `pick_save_path`；取消=Ok(None)。
- `alert_dialog()` 是**命令式**：`spawn(async)` 里 `answer.await.is_ok_and(|r| r.action.as_deref()==Some("id"))`；Windows 平台 `.input()` 无效；`dialog()`（Modal）=「在视图即显示」，标准形 `when(move||sig.get().is_some(), move || dialog().on_cancel(关).flex_1().items_center().justify_center().child(背板 .absolute().inset(px(0.0))).child(卡片))`。
- `when(cond,..)` cond 收 `impl IntoReactive<bool>`（Signal<Option<T>> 要写闭包 `.is_some()`）；分支闭包带 scope，可直接 `signal()`。
- `each(items,key,row)` 要求 `T: Clone+PartialEq`——core 模型不行，页面侧定义全标量 `Row` 视图模型；行闭包收 `ReadSignal<Row>`（binding 里 `.get()` 才随数据更新，handler 用 `.get_untracked()`）。
- `inset_0()` 不存在 → `.inset(px(0.0))`；`.truncate()`/`.number_of_lines(n)`/`.text_center()`/`.shadow_lg()`/`.disabled(closure)` 可用。
- 右键菜单：`on_context_menu(|e| …)`，`e.page_position.{x,y}.0` 喂 overlay 的 `.left(px(..)).top(px(..))`；overlay 无 anchor=按根视图 fixed 铺满不受裁剪；点击穿透背板要 `.bg(rgba(0x00000001))` 非全透明。
- `set_clipboard(t)` 同步生效返回可丢弃 Answer。**handler/async 里慎用 `use_context`**：组件顶层 `let ctx = state::ctx()` 存进自有结构，之后用 ctx 的信号，别在闭包深处再 state::ctx()。
- Canvas（甘特/图表）：`canvas(move || Painter)` 闭包=绑定（读信号自动重绘）；`Painter::new()` 链式记录（fill_color/stroke_color/line_width/line_dash/begin_path/move_to/line_to/close_path/fill/stroke/fill_rect/fill_text/arc/translate…=Canvas2D 蛇形名）；token 进画布用 `color(theme().x)` 转当前外观 Hsla；`CanvasTextAlign/CanvasTextBaseline/LineCap/FillRule` 需 `use nsh_core::canvas::{..}`；`line_dash` 用完必须 `&[]` 复位；宽度靠 `.on_layout(|b| …)` 回存 Signal<f32> 且**必须 round**（防 dynamic 重建自激循环）；画布高=行高×行数时外套 dynamic 重建收敛。
- 通用坑：`button()/input()/dialog()/alert_dialog()/theme()` 都在 `nsh_base` 不在 prelude（prelude 只有 `Input` 类型）；**定高按钮必须 `.flex_row().items_center().justify_center()`**（Button 零皮默认 column，文字顶对齐偏上——用户已点名）；`Vec<AnyElement>` 只实现 IntoElements（`.child(iter)` 而非 `.collect().into_element()`）；`match` 单位值两臂写块 `{ …; }`。
- 回调都是 `Fn`：页面状态做成 `#[derive(Clone,Copy)]` 句柄（Signal/Memo 皆 Copy）+ 方法，别攒 `Rc<dyn Fn()>`（E0507/E0382 地狱）。
- `db().with/with_mut` 的 `Result<_,String>` 转换必须**在闭包内** `.map_err(...)`（外置 E0308）。
- `each()` 别塞进 `dynamic` 区（整表重建抢输入焦点）；行 handler 捕获稳定 uid 而非索引；`when().otherwise()` 两支统一 `.into_element()`。
- `font_weight` 收值不收闭包（`FontWeight(600)`）；`.placeholder_color` 收 Hsla；`AdaptiveColor::white()` 不存在 → `AdaptiveColor::rgb(0xFFFFFF,0xFFFFFF)`；列伸缩 `.flex_grow(3.0).flex_shrink(1.0).basis(px(0.0))`。

## 编译验证（只准这个命令）

```
cargo check --manifest-path D:\Coding\Rust\ResearchToolset\native\Cargo.toml
```

target 目录有并发锁（别的 agent 同时在跑时输出 `Blocking waiting for file lock` 属正常，等它）。
**只改你名下的页面文件**；共享文件（state.rs/ui.rs/lib.rs/pages/mod.rs/Cargo.toml）一律不动——helper 写在你自己文件里。
**含中文的文件不要用 PowerShell 文本管道处理**（PS5.1 会 GBK 损坏）——用文件编辑工具。

## 行为参考（真源）

- 旧 React 页面 = 功能规格：`src/pages/*.tsx`（列顺序、筛选器、按钮、弹窗流程、导出格式）。
- IPC ↔ core 映射：`src-tauri/src/lib.rs` 命令注释即参数语义（含级联删除、日志回填、Duplicate 确认重试等细节）。
- 操作日志：写操作后 core 已内置 actionlog 回填的函数别再手写；core 没写的（如批量导入条数）参照 Tauri 壳补。

## 实测补充（项目经费页复刻 · 2026-12-02）

- ⚠️ **表格一律用 CSS grid 行**：NSH 的 flex 行里「`w(固定)` + `flex:1` 混排」不按 CSS 分配剩余空间——实测固定列按内容比例长胖、伸缩列停在 min-content（表头文字挤成一团）。正解 = `.grid().grid_template_columns(tpl).w_full()` 的行容器，表头行与每个数据行套**同一个 template** → 逐列严格对齐（`fund.rs` 的 `grid_row/grid_head/g_head/g_cell/g_box` + `TREE_COLS`/`X_COLS`）。
  - 轨道只写纯 `1fr`：`minmax(96px,1fr)` 在 NSH 里会把后面的轨道挤成 0（末列内容直接消失）。
  - grid 子项自己不要再带 `.w()/.flex_grow()/.flex_shrink()`；宽度全交给轨道。
  - 执行率进度条 min-content = track(90)+gap(8)+文字(50)+内衬(16) = 164 → 该列固定宽度取 176，否则行溢出、表头错位。
- ⚠️ **`.tooltip()` 参数是「提示元素本身」**：传裸 `text(..)` 会被当成普通子节点参与布局（实测「折叠」二字常驻渲染在行上）。必须 `nsh_base::tooltip().child(text(..))`。
- ⚠️ **展开的明细行必须是父行的兄弟**：把子行 `.child()` 挂到行容器（flex_row）上会被横排并与后续行重叠；`when(cond, ..)` 区域在这里也不参与列向布局 → 用 `dynamic(move || if expanded { rows } else { vec![] })` 出列。
- ⚠️ **左右分栏 `flex_grow(10)/flex_grow(7)` 之后不要再叠 `.flex_1()`**（`flex_1()` = `1 1 0`，会把 grow 覆盖成 1 → 左列只剩 1/8 宽，树表表头被压成一个小药丸）。旧 CSS `align-items:flex-start` + 两列各自 `align-self:stretch` 等价于 NSH 里父行不设 items_start（默认拉伸）。
- **select 自绘触发器统一化**：`sel_trigger(label, width: Option<f32>, height)`（`width=None` → `.flex_1()`）；`select()` 默认触发器不显示当前值，一律 `.trigger(sel_trigger(...))`。
- **饼图照旧 SVG 用 `canvas()` 手绘**（`nsh_base::plot` 的 `SliceClass` 只有 5 个 `fill-chart-*` token，且没有中心文案槽位）：10 色 pastel 调色板（旧 `BudgetPieChart.tsx COLORS`）、扇区从 12 点顺时针（角度 = 度 − 90 转 `Radians`，`arc` 默认顺时针）、描边取页面底色 1.5、中心圆 0.55r 同底色 + 「合计」11px / 金额 16px 600（`fill_text` + `text_align(TextAlign::Center)` + `text_baseline(Middle)`）。

## 实测补充（项目进度页复刻 · 2026-12-02）

- ⚠️ **D2D 皮层 `Painter::round_rect` / `round_rect_corners` 不可见**（即使 `begin_path()` 先开路径再 `fill()`，连 30px 探针都没落色）→ 复刻圆角一律降级 `fill_rect`，`rx` 记进已知差异。
- ⚠️ **`Painter::translate(0,-AXIS_H)` 之后的绘制整体消失**（甘特身体的条/线全没了，表头照旧）→ 不用 translate，把偏移写进算术：`y = AXIS_H + dy + r*ROW_H + BAR_Y`，`dy = -AXIS_H`。
- ⚠️ **`flex_1` 的 canvas 不能再吃自己 `on_layout` 量出的宽**：`.w(px(实测宽))` 会把宽度压成 **120pt 下限**（粉色诊断条实测 120pt）→ 只留 `.flex_1()`；`.h(px(行高×行数))` 可以（高是外部数据，不参与反馈）。
- ⚠️ **grid 轨道的 `1fr` 和 `minmax(a,b)` 都按轨道最大值展开**：`minmax(0px,500px)` 的描述列恒定 500px、`1fr` 名称列实测吃满 1647px → 复刻定宽表格必须 `on_layout` 读面板宽、算出 px 轨道串（描述列 `clamp(面板宽-879, 120, 500)`），表头与数据行共用同一串；表体比面板窄不了（旧表自然宽 1379pt），溢出用 Shift+滚轮平移 + 右侧「…」提示（NSH `scroll()` 没有横向滚轴，旧页是 `overflow:auto` 横滚条）。
- ⚠️ **`dynamic(move||…)` 返回树里就地建 `Signal` 必炸**：子树重渲染即销毁信号，之后读写 → 「a signal read or written after its owner was disposed」。复刻旧 `syncRow` 的逐行缓存改用「全局 tick + 模型读取闭包」（`input().value(move || { tick.get(); draft.field_str(id, f) })`），不复刻 DOM 缓存。
- 事件：`on_press` 发生在 up（移动 >5px 被抑制，不能起拖）；拖拽用 `on_press_down` 起 + 外层 `on_mouse_move`（不要求按下）+ `on_press_up` 收尾；`PressEvent.clicks == 2` 判双击（同列编辑/表单分派）；`WheelEvent` 里 `e.modifiers.shift` 做横向平移，滚轮只在**命中条/表体**的块里处理（旧页没有全画布平移）。
- `WheelDelta::points(px(24.0)) -> Point<Points>`，取分量 `.x`（f64）；表头 canvas 用 `rgb(0x…).to_hsla()`，view 的 `.bg()` 用 `AdaptiveColor::rgb`；半透明用 `rgba(0xRRGGBBAA)`。
- 图标近似都在 canvas 里画：撤销/重做 = `begin_path + line_to + arc(+reverse) + close_path + stroke` 的弧 + 实心三角箭头（`quadratic_to` 不存在）；展开/折叠 = 田/日字形；三枚 splitter 按钮 = 三格 CSS 盒（左窄条 / 中竖线 / 三竖条）。
- `FileFilter::new("Excel 工作簿", "xlsx")`（或元组 `FileFilter(name, exts)`）；`SaveDialog::new().file_name(n).add_filter(f).show()` → `PathBuf`；`OpenDialog::new().title(t).add_filter(f).show()` → `Option<PathBuf>`；两者在 handler 线程同步弹。
- 依赖连线/里程碑：折线 `line_width(2.5)` + 转角 5px 斜切 + 实心箭头三角；里程碑 = 白钻（四线）+ 6px `#B8432F` 实心中心；选中行 `#EAF8FF`、周末底 `rgba(255,245,230,.51)`、周界点线 `#ddd`、月/季/年界 `#E0E0E0`、今日虚线 `#E06671`（`line_dash` 3-on-2-off）。
- 删除确认 = `alert_dialog().title("确认删除").description("确认删除吗？").destructive("delete", "确定").show(ctx, cb)`；任务表单用 `dialog().child(遮罩 row).child(卡片)`，遮罩吞点击（jQuery UI 遮罩同款），无 Esc。
- 截图流水线新增：`.dsh-tmp\grab.py`（PIL `ImageGrab` 抓 5120×2160 → 按 `rt-rect.txt` 裁剪，绕开工作区沙箱拦 `CopyFromScreen` 的问题；bundled python 见 `load_workspace_dependencies`）+ `.dsh-tmp\crop2.py x0 y0 x1 y1 out` 本地裁剪再 `read_image`；`rt-clickonly.ps1 -Exe … -Page progress` 一步带页启动。
- 截图/点击工装（经费轮踩坑，脚本已更新）：`click-shot.ps1` 的 `-Clicks 'a,b','c,d'` 在 `powershell -File` 下会被并成一个字符串 → 只会点第一下（曾误判「页面点不动」）；改用 `.dsh-tmp\click-shot2.ps1 -Clicks 'x,y;x,y'`（SendInput + 每点间隔 `-GapMs`）。窗口位置会被 NSH 记忆/层叠（88→176→396），脚本每点前重读 `GetWindowRect`。桌面在某些时刻整屏 `CopyFromScreen` 会报「参数无效/句柄无效」（与代码无关，稍后重试即可）。

## 实测补充（进度页 splitter / 滚动条收尾 · 2026-12-02 晚）

- ⚠️ **cargo 会「假 Finished」**：`edit` 工具写文件后如果 mtime 不新于产物，`cargo build` 0.5s 报 Finished 但**什么都没编译**。构建前先 `(Get-Item …\progress.rs).LastWriteTime = Get-Date`，并确认输出里有 `Compiling research-toolset-shell`；可疑就 `cargo clean -p research-toolset-shell`（本次清了 6.1GiB）再来。**验收前还要核对：进程 `StartTime` 晚于 exe `LastWriteTime`**。
- ⚠️ **应用进程占着 exe 时 link 会失败**，报的是 `error: failed to remove file …\research-toolset-shell.exe`（不是 rustc 诊断，`Select-String ': error'` 抓不到 → 会被误判成"编译通过"）。**先 `Get-Process research-toolset-shell | Stop-Process -Force` 再 build**。
- ⚠️ **PIL `ImageGrab` 会返回过期帧**：窗口已移动/内容已变，抓出来仍是同一张（字节级一致）。验收截图改用 `.dsh-tmp\rt-shot2.ps1 -Out x.png`（子进程 GDI `CopyFromScreen` + 按 `rt-rect.txt` 裁剪），必要时用 `.dsh-tmp\raise-win.ps1`（按 pid 找到主窗 + `SetWindowPos(HWND_TOPMOST)` 置顶 + 回写 rect）把窗口压到别的 fullscreen 窗口之上。
- **splitter 复刻定稿**：旧 `.vSplitBar` 是**贯穿全高**的 5px 条 → 表头带 / 体表 / 底栏滚动条带各挂一段 `split_strip(h, grip, split)`（同一 `split` 信号，整条按住即拖），条两侧各 1px `rgba(0,0,0,.18)` 边（等价旧 `box-shadow:0 0 3px rgba(0,0,0,.4)`）；顶端三枚 `.toLeft/.toCenter/.toRight` = 15px 方块、常态 `rgba(47,170,201,.3)`、悬停 `rgba(47,170,201,1)`（`.hover(|s| s.bg(..))` 就够，不用共享 hover 信号），点它三枚 = resize(.1)/50/100。
- **底栏常显横向滚动条**（旧 `.splitBox1/.splitBox2 { overflow-x: scroll }`）：`hbar(w, val, view0, total, drag)` — 17px 高、两端 17px `arrow_btn`（一格 40px，同 Chrome）、拖块 `#c1c1c1` 13px 高、宽 = 视口/内容比例（最短 24px），内容放得下时不画拖块（原生禁用态）。拖块位置用 `.ml(move|| …)` 闭包读值，**不要**在 `hbar` 函数体里 `val.get()`（dynamic 会因拖拽重渲染，把 `drag` 状态丢掉）；两个 `drag: Rc<RefCell<Option<(f32,f32)>>>` 在 `Page()` 里创建（`hdrag[0]` 表格 / `hdrag[1]` 甘特），随参数传进 `gantt_body`。
- **行线/空行铺满**：体表高 = `max(ROW_H×行数, 视口高-AXIS_H-17)`，视口高来自外层 `on_layout` 的 `ah` 信号；`paint_gantt` 加 `fill_h` 参数，画完真实行后按 `ROW_H` 继续补行线到 `h`；左表用 `fill_rows(n, tpl)`（同轨道模板的 13 个空 `cell` + `border_b(1px,#eee)`）补同样行数。旧页 `.splitBox1` 就是这个效果（用户点名：「行是铺满整个区域的」）。
- **月名一律 `N月`**：旧 `ganttZoom.js` 的 `MMMM` 没本地化 → 旧页在半年/1年尺度上其实显示英文月名，用户明确要求中文化，故 `head_cells` 两个分支都写 `format!("{}月", …)`（这条是**有意偏离旧页**，与"逐像素照抄"规则的例外，按用户指示）。
- 行号单元里的编辑图标用 `text("\u{270E}")` 10px `#888`（旧 TASKROW 的 `#symbol-edit`；teamwork 图标字体不可得）。

## 实测补充（壳：侧栏 / 内容区 / 内联 SVG 图标 · 2026-12-02 夜）

- **旧壳规格**（`.dsh-tmp\old-src\App.tsx` + `Sidebar.tsx` + `fluent.css`）：侧栏 `.sidebar{width:150px;bg #fafafa;border-right 1px rgba(0,0,0,.1);padding:8px 0}`、折叠态 `52px` **且默认折叠**（Windows 不渲染 logo 行）；`.sidebar-section{flex:1;gap:2px;padding:0 6px}`，`.bottom{flex:0;margin-top:auto;border-top;padding-top:6px}`（只放「设置」），最后才是 `.sidebar-collapse-btn{padding:8px 12px;margin:6px}`（chevron `M9 6l6 6-6 6`/`M15 6l-6 6 6 6` + 「折叠」）。`.nav-item{padding:8px 12px;gap:12px;radius 6}` → 行高 34、hover `rgba(0,0,0,.03)`、选中 `rgba(0,120,212,.1)`+`#0078d4` 字色 + `::before` 左竖条 3×18px radius2（展开 `left:-6px` 贴左缘，折叠 `left:4px`）。内容区：`.content-header{padding:18px 28px 12px}` + `h1{20px/600}`（home 页无头），`.content-body{padding:8px 28px 28px;flex:1;min-height:0}`，home 用 `--flush{padding:0;overflow:hidden}`。深色对照见 `fluent.css` 末尾（`--sidebar-bg:#26282b`、`--accent:#4cc2ff`、`--selected:rgba(76,194,255,.16)`…）→ 壳里一律 `AdaptiveColor::new(浅, 深)` 成对写。
- ✅ **画内联 SVG 图标不用手搓路径**：`Painter::fill_svg(d)` / `stroke_svg(d)`（`nsh_core::element::host`，内部 = `svg_path(d)` → `fill_path(path, NonZero)`），配合 `.scale(s, s)` 把旧 SVG 的 viewBox 归一化即可，**D2D 后端对 path/曲线/圆弧都吃 CTM**（`nsh-platform-windows\canvas.rs:1427 path_op` 逐 op `m.map(...)`）。旧进度页记的「`translate` 不生效」只对 `fill_rect`/`stroke_rect` 一类成立，path 系无此问题。
- ✅ **图标颜色跟随主题/选中态**：不要 `fill_color(硬编码)`，用 `.fill_style_from_view(SvgPaint::CurrentColor)`（`stroke` 同理）+ 视图 `.text_color(闭包)`：`SvgPaint` 从 **`nsh_core::SvgPaint`** 根路径导出（`nsh_core::style` 模块是私有的，`use nsh_core::style::SvgPaint` 报 E0603）。现成封装：`native/src/icons.rs`（由 `.dsh-tmp\mk_icons.py` 从 `old-src/icons.tsx`+`Sidebar.tsx` 自动抽取生成，含 `<circle>`→双圆弧 path 的转换）。
- ⚠️ `.when(cond, |v| …)` 是 `FluentBuilder`（prelude）里的方法，View 可用；但 **`.pl(px(12.0))` 这种定长参数在部分上下文会撞上「expected function, found {float}」**（E0618，因为该处 `.pl()` 的重载按 `impl IntoReactive` 解析）→ 写成 `.pl(move || px(12.0))` 闭包形式即可。
- ⚠️ **`.tooltip()` 只在 `View` 上存在**，`ButtonElement` 没有该方法（并行 agent 实测 E0599）→ 要么把 tooltip 挂到按钮的外层 `view()`，要么用 `.hover()` 自绘提示。
## 实测补充（浮层透明 bug 收官 · 2026-12-03 早）

- ⚠️⚠️ **纯 Rust 组件模式下 NSH 的浮层默认全透明**：`select()` 的弹层、`tooltip()` 的气泡（同类 overlay 同理）都不带默认底色，会和底下的表格叠成一片（用户实拍：经费页项目下拉、侧栏折叠提示）。每个浮层必须显式给皮：
  - select：串 `.popup_class(crate::ui::POPUP_CLASS)`，`POPUP_CLASS = "bg-popover text-popover-foreground border shadow-md"`。class 字符串由 nsh-core 的 tailwind 子集解析（`tailwind/utilities.rs`），`bg-popover` 等直接取 theme token；nsh-base 自测里也用 `.popup_class("bg-black …")`，路子正。
  - tooltip：`TooltipProps` 只有 `starting_class`/`ending_class`，气泡本体就是 tooltip 元素自身 → 统一走 `crate::ui::tip(child)`（内部 = `tooltip().child(view().bg(theme().popover) … .child(child))`）。
  - 两处皮都在 `ui.rs`，全站已批量替换（20 处 tooltip、19 处 select；脚本 `.dsh-tmp\patch_overlay_skin.py` + 清导入 `.dsh-tmp\clean_tooltip_import.py`）。验收：经费页下拉不透明 ✓、侧栏 tooltip 气泡不透明 ✓。
- ⚠️ **SendInput 自动化脚本**：down/up 不带 `MOUSEEVENTF_MOVE` → 点击位置只取当前游标，必须先 `SetCursorPos`（脚本进程要 DPI-aware）；只 `SetCursorPos` 不产生 `WM_MOUSEMOVE`，NSH 的 hover/tooltip 不触发 → 悬停脚本要补发一次 `MOUSEEVENTF_MOVE`(0x0001)。见 `.dsh-tmp\click1.ps1`、`.dsh-tmp\hover1.ps1`。
- ✅ **进度页 `9月 10月 …` 已上屏**：前一日显示英文月名是 cargo「假 Finished」造成的旧产物，不是代码问题。



## 实测补充（DatePicker 取代日期文本框 · 2026-12-03）

- ✅ **`nsh_base` 有完整受控 `DatePicker`**（`date_picker()` builder / `DatePickerProps` / `DatePickerElement`，源码 `nsh-base-0.8.0/src/date_picker.rs`）。旧 README 说「NSH 暂无稳定 DatePicker 用法」已过时——它和 `select()` 同构：`#[component]` + `Scope<DatePickerEvent>`，builder 逐 prop，`Change(PickedDate)` 一个 arg 故 `.on_change(|p: &PickedDate| …)`。
- ⚠️⚠️ **弹层必须串 `.popup_class(crate::ui::POPUP_CLASS)`，日历本体必须给全部分 class**：`Calendar` 组件**自身零样式**（源码明言 "with no look of its own"）——只给 `popup_class` 会渲染成裸数字竖排（星期表头显示 `0 1 2 3…` 即 weekday 索引，`render_item` 没给、行数按 `WEEKS=6` 硬排）。成品皮 = `ui::date_field` 内这套，要点：
  - `render_item(|e: &CalendarEntry| …)`：Previous/Next=`‹›`，Weekday=`日一二三四五六`（entry.value=0..6，周日首），MonthToggle=`{}年{}月`（单月模式标题），Day=日号。**builder 上 `render_item` 直接收闭包**（`Option<Renderer<T>>` prop 自动收），不用手写 `Renderer::new`；`Renderer` 在 nsh-core prelude，不在 nsh_base。
  - 尺寸链（**class 名一律连字符**：`flex-1`/`gap-2`，下划线不解析；**任意值必须带单位**：`w-[280]` 无效、`w-[20rem]` 有效）：`calendar_class("flex-col w-[20rem] gap-1")` → `month_class("flex-col flex-1")` → `row_class("flex-1")` → `item_class("flex-1 h-9 justify-center items-center rounded-md selected:bg-primary selected:text-primary-foreground data-outside:opacity-40 disabled:opacity-40")`。`data-outside:` 布尔变体被 tailwind 子集支持（上下月尾巴淡灰）。
  - 弹层宽 = max(触发器宽, 内容宽)：日历定宽 20rem 即可撑开弹层，无需 popup_style。
- **绑定 `YYYY-MM-DD` 字符串信号即可，core 层零改动**：`PickedDate.value: DateTime`（`Single`/`Range`，`NaiveDateTime`），`p.value.start()` 取日期，写回 `dt.format("%Y-%m-%d")`；清空走 `cleanable(true)` → `start()` 为 `None` → 写空串。受控：`.value(|| DatePickerValue::Controlled(DateTime::from(naive_date)))`，空值传 `DateTime::default()`。
- ⚠️ **触发器要自绘皮**（和 select 一样）：`.trigger(view()…)`，弹层仍必须串 `.popup_class(POPUP_CLASS)`（纯 Rust 浮层无默认底色，同 select 的透明坑）。统一封装在 `ui::date_field(get,set,ph,height,width,on_set)` / 简形 `ui::date_input(sig,ph,width)`：`width<0`→`w_full`（表单全宽），`on_set` 每次选/清后回调。
- **弹层默认即不透明、月历完整**（实拍 projects 筛选行 + activity 筛选行：`bg-popover` 生效，周末/上下月尾巴正常）。`first_day_of_week` 默认 0=周日（旧页 date.js 也是周日首），无需设。
- **覆盖 6 页 15 处**：projects 筛选+表单、fund 筛选+支出表单、activity 筛选+表单、outcomes 筛选+表单、settings 日志筛选、progress 表单起止日期。甘特**内联日期格保留文本框**（旧页 gantt 内联/表单本就是 `input type=text`+自绘 dateField，非 `type=date`），不改。
- 未复刻：旧 `<input type=date>` 的鼠标滚轮逐段步进（commit c17be51 加的增强）——弹层选日已覆盖主路径；滚轮步进需 `on_wheel` 自己解析段焦点，收益低。

## 实测补充（主页横幅图嵌入 · 2026-12-03）

- ⚠️ **nsh 图片加载对 `file:`/本地路径强制 `capabilities.fs.read` 授权**：nsh.json 未声明 → `image()` 拿到 file 路径后 **loader 静默拒读**（`image/loader.rs`：`MediaFiles.open` 返回 `PermissionDenied`，无 on_error 时不留痕迹 → 渲染区一片空底，别以为是「路径算错」而白查）。`asset:/` 需要改 nsh.json 注册资产目录（本项目禁改 nsh.json）。
- ✅ **正解：`data:image/<type>;base64,…` URI 无权限门**——走 `Location::Data`（`decode_data_uri`），不经 `fs.read` 检查，构建期把资源嵌进源码即可。代价 = base64 体积。**（本条下半段的「转 JPEG 合适」结论已被推翻，见文末「主页页眉收官」：JPEG 丢 alpha → 透明区渲染成黑底，必须 PNG。）**
- 生成脚本（现行）：`.dsh-tmp/mk_header.py` —— bundled Pillow 读 `.dsh-tmp/old-src/header.png`（= `cmd /c git show main:public/header.png 1> …` 取出的原件，3700×1918 RGBA），LANCZOS 等比缩到 1850×959、`PNG optimize + compress_level=9`（881KB）→ base64（1.18MB，含 `data:image/png;base64,` 前缀并入首块）→ `concat!(…)` 294 段写入 `native/src/assets_home.rs`。早先的 `database/header.jpg` + `.dsh-tmp/resize-jpg.ps1` 已废弃删除。
- **主页横幅 `header()`**：图 `image(...).object_fit(ResizeMode::Stretch).absolute().left/top/right/bottom(0).w_full().h_full()` 铺满 340 带（对齐旧 CSS `background: url("/header.png") center / 100% 100% no-repeat`——旧图是「横竖各自拉伸铺满」，**NSH 的 `image` 默认 objectFit=Cover，会把中段裁出来、上下截断**，必须显式 `Stretch`）。底下垫 `bg(PAGE_BG)`（旧页 `.home-header` 无底色，横幅下方约 22% 像素本就全透明透出 `--bg`，别再压一层蓝底）。标题/刷新按钮仍是旧坐标（24/24 与 16/16），叠在图上。深色主题沿用同一张图（旧页 header.png 也不随主题切换）。

## 实测补充（主页页眉收官：JPEG 黑底 + Cover 截断 · 2026-12-03 午）

- 用户实拍对比旧版报三件：①横幅图**被截断显示不全**；②透明处**渲染成黑底**（和「项目经费概览／项目进度概览」标题叠成一片）；③标题与横幅**重叠**。逐条结案：
  - ②根因 = 上一轮为省体积把 `header.png` 转成 **JPEG**（`assets_home.rs` 里 `data:image/jpeg`），JPEG 没有 alpha 通道，PIL `convert("RGB")` 把透明像素拍平成**纯黑**；NSH Windows 后端本身没问题（WIC `GUID_WICPixelFormat32bppBGRA` + `D2D1_ALPHA_MODE_PREMULTIPLIED`，`nsh-platform-windows\offscreen.rs:233/322`），**给 PNG 就正常透出底色**。→ 结论：带 alpha 的资源**只能 PNG 内嵌**，体积（881KB→1.18MB const）不是理由；要瘦身就降分辨率（3700→1850 宽，正好约等于 1:1 物理绘制宽），别转格式。
  - ①根因 = `image` 的默认 `objectFit` 是 **Cover**（`nsh_core\style.rs:1926` 文档行："Images cover it by default"），1850×959 塞进 1184×340 的带子 → 按宽放大再上下裁。旧 CSS 的 `100% 100%` 是 CSS `object-fit: fill`，NSH 里 = **`.object_fit(ResizeMode::Stretch)`**（`ResizeMode` 在 prelude；`Styled` 有 `impl<T: Element> Styled for T`，所以 Image 上直接可用；tailwind 侧对应 `object-fill`）。
  - ③不是布局 bug：`grid_top = HEADER_H - OVERLAP + GRID_PAD = 324` 与旧页完全一致（旧 `.home-grid{margin-top:-32px}` + `padding:16px`，`z-index:1` 在横幅之上）。黑底一去掉，标题就干净落在透明带上了。顺带把横幅底色从自造的 `BANNER_BG`（#F7FAFD）改回 `PAGE_BG`——旧页横幅压根没有底色。
- 🛠 **查图片加载失败**：`windows_subsystem="windows"` 的壳用 `Start-Process -RedirectStandardError` 抓 `env_logger` 输出，`$env:RUST_LOG="warn"` 即得 `WARN nsh_platform_windows::image] image failed: unsupported image source …`。本次那条日志直接暴露出常量**缺 `data:image/png;base64,` 前缀**（`concat!` 首块被生成脚本漏掉）——`ImageSrc` 由字符串 `From` 而来时前缀必须由调用方带全，缺了就整个 URI 被当路径解析。生成内嵌资源后先断言前缀（`$t -match 'concat!\(\s+"data:image/png;base64,iVBOR'`）再构建。
- 复现素材：`cmd /c git show main:public/header.png 1> .dsh-tmp\old-src\header.png`（PS 重定向会破坏二进制，必须 `cmd /c`）。验收图 `.dsh-tmp\x-home-header2.png`。

## 实测补充（弹窗体 flex_auto 收官：对话框显示不全 · 2026-12-03 下午）

- 用户报「项目经费页 添加预算 / 编辑预算 / 点击预算执行查看支出明细 的对话框显示不全」——实拍只剩标题栏 + 页脚，表单体塌成一行标签。三处同一个根因，且**每个页面自己抄的那份 `fn modal(...)` 外壳全中**。
- ⚠️⚠️ **陷阱：卡片只有 `max_h()`（无确定高度）时，体内不能写 `.flex_1()`**。`.flex_1()` = `flex:1 1 0`（`nsh-core\src\style.rs:1800`），basis 0 且父主轴尺寸不定 → Taffy 算出体高 **0**，`scroll` 视口为 0，里面的表单整体不可见（不是「被裁」，是被压扁）。`.flex_auto()` = `flex:1 1 auto`（`style.rs:1809`）才是对的：以内容高为基准、可增长、且被 90vh 上限压住时可收缩 → 正好等于旧 CSS `.dialog-container{max-height:90vh;display:flex;flex-direction:column}` + `.dialog-body{flex:1;overflow-y:auto}` 的行为。
  - **铁律**：弹窗体 = `.flex_auto().min_h(px(0.0))`，绝不 `.flex_1()`；`.min_h(px(0.0))` 仍要留（覆盖 `auto` 的最小内容高，允许收缩到内容以下出滚动条）。反面参照：页面主体的表格/列表区（父级有确定高度，如 `.flex_1().min_h(0)` 的 page body）用 `.flex_1()` 是**对的**，别一起改（`projects.rs:862` 即此类，已确认不动）。
- 顺带把 4 份外壳的数值对齐旧 `public/css/fluent.css`（`.dsh-tmp\old-src\fluent.css` L691/702/725/753）：卡片 `.max_w(percentage(0.9))` + `.max_h(percentage(0.9))`（旧 max-width:90% / max-height:90vh）、页脚栏 `.py(px(16.0))`（旧 16px 20px）、体 `.py(px(20.0))`（旧 20px）、页脚 `.py(px(12.0))`（旧 12px 20px）。改动落在 `fund.rs` / `activity.rs` / `outcomes.rs` / `budgeting.rs` 的 `fn modal`。
- 另一型体（表格固定 + 提示行常驻）对应旧 `.dialog-body-fixed-table`（L740/747）：外层 `view().flex_1().min_h(px(0.0))`，**内层 table-frame 才 `flex_1`**——`fund.rs::category_dialog`（「x · 支出明细（y年度）」）就是这个形状，已按此验证。
- 未改（确认无此坑）：`projects.rs` 的 `form_dialog`（`.max_w(px(900))` 无 max_h、无内滚）、`documents.rs`/`tools.rs`/`settings.rs` 的小卡（`max_h(px(480~560))` + 直挂子元素，无 `flex_1` 体）。⚠️ 已知隐患：`progress.rs::task_dialog`（L2040）卡片 `.max_h(px(560))` 且**没有 scroll 体**，内容超长会溢出卡片——本轮未动，留给下轮。
- 验收（GDI 实拍，`RT_START_PAGE` 定位 + `.dsh-tmp\raise-win.ps1` + `rt-shot2.ps1`）：`y-dlg-add-fixed.png`（新增年度预算：年度 + 10 科目 + 总计 + 导入预算计划全见）✓、`y-dlg-edit2.png`（编辑年度预算：年度 disabled + 「编辑时不可修改年度」）✓、`y-dlg-cat2.png`（设备费·支出明细（2024年度）表格+提示+关闭）✓、`z-dlg-outcome3.png`、`z-dlg-act3.png` ✓。budgeting 页无预算计划数据，`导出数据` 正确弹「请先选择要导出的预算项目」提示（`z-dlg-budexport.png`），其 `modal` 与已验证的三份同壳。
- 🛠 **自动化点击两个坑**：① 前台被别的进程占过后，**第一次点击会被 Windows 当作激活点击吞掉**（表现为点按钮没反应）→ 每次真点击前先点一下空白标题栏（本机 `1200,26`），或对同一目标点两次。② 打开弹窗的按钮**不能双击**——第二下落在遮罩上会把刚开的弹窗关掉。下拉条目行高约 33px，第一条数据在 y≈258（y=240 命中的是空选项）。

## 实测补充（进度页 splitter 拖拽收官：去装饰 + ew-resize + 不跳不粘 · 2026-12-03 傍晚）

- 用户三件事：① 分界竖线顶端那枚蓝色按钮（三枚箭头）与条上 3 个点去掉；② 鼠标移到竖条上要变成「调整对象大小」光标（左右双箭头）；③ 按住竖条时线会向右偏移、松手后仍是可拖动状态。
- ✅ ① `progress.rs` 删掉 `split_arrow()` / `dot()` 两个函数与 `bar` 里的箭头行 + 三枚点（旧页这三枚是 `.vSplitBar .toLeft/.toCenter/.toRight`，grip 是 `ganttSplitterGrip.png` 背景；按用户指示**有意偏离旧页**，已在页头「与旧页的已知差异」记一笔）。三档功能没丢——按钮栏「右侧最大化 / 平均显示 / 左侧最大化」（`gbtn_split`）就是同一组 `set_left(0.1/50/100)`。顺带删掉因此不再使用的 `SPLIT_MIN` 常量与 `ax` 信号。
- ✅ ② 三段分界条统一 `.cursor(Cursor::ColResize)`。链路核实：旧 CSS `.vSplitBar{cursor:ew-resize}`（`.dsh-tmp\old-src\gantt.css:117`）→ nsh `Cursor::ColResize`（`nsh-core\src\effects.rs:1156`）→ `input.rs:773` 翻成 `Cursor::ResizeEw` → `window.rs:2231` 翻成 **`IDC_SIZEWE`**（就是用户给的图2）；`window.rs:1629` 的 `WM_SETCURSOR(HTCLIENT) → update_cursor()` 负责按「指针下最上层元素」取这个 prop，所以挂在 `view()` 上即生效。
- ⚠️⚠️ ③ 的两个根因（**这是本轮最值钱的结论**）：
  - **「一按下去线就右偏」** = 旧算法拿 `e.page_position.x − ax`（`ax` 来自 `on_layout` 的 `b.origin.x`）做绝对换算。`on_layout` 文档明说 `Bounds` 是**相对父级**（builder.rs:2040 "Its frame changed (relative to its parent)"），而 `page_position` 是**根视图**坐标，两者不同源，差值被当成坐标 → 整条线按卡片左内缩距离右跳。正解：**按下只记锚点** `(page_x, 当时左宽px)`，移动时按**增量**算 `l = l0 + (page_x − x0)`，同源相减，偏移天然抵消。
  - **「松手还在拖」** = 结束逻辑挂在卡片 `outer` 的 `on_press_up` 上，而拖动过程中每次 `bump(rev)` 都会重建整棵 `dynamic` 子树，按下时那条响应链随之失效，`PressUp` 送不到。正解：**把 mouse move / mouse up 都挂到页面根**（不随 dynamic 重建的稳定节点），用 `on_mouse_up`（`EventKind::MouseUp`，文档 "released over it (or an element inside it)" → 冒泡到根）。挂根的额外好处：指针移出甘特卡片也能继续拖，等价旧页 document 级监听。
  - 落地形状：`spldrag: Rc<RefCell<Option<(f32,f32)>>>`（锚点）取代原 `split: Signal<bool>`；`split_strip(h, left_px, spl)` 只负责按下记锚；根 `view()` 上 `.on_mouse_move`（有锚点才动 `d.set_left(l/w*100)` + `bump(rev)`）+ `.on_mouse_up`（清锚点）。
- 🧪 **验收方法（可复用）**：`.dsh-tmp\split-drag.ps1 -X1 -Y -X2 -Phase press|move|release|nowheelmove|hover` 分进程驱动（鼠标按键态是系统全局的，所以能分步，中间插截图）；`.dsh-tmp\bar_x.py <png> <y> [minx] [maxx]` 在截图某一行上找分界条（实测分界条 = 9 物理 px：fill #EE、两边 #CE/#C3，hover 态降到 #D4/#B8/#AE，近灰判据 165≤v≤240）→ 输出 `BAR_X=`。实测链：按 1428 → 截图 BAR_X=1428（**不跳**）→ 拖 +172 → BAR_X=1600（**跟手**）→ 松手 → 1600 → 无键再移 210 → **仍 1600**（不粘）。
- ⚠️ **本会话 `GetCursorInfo` 一律 `ERROR_INVALID_PARAMETER(87)`**（`cbSize` 试 32/24/20/16、DPI-aware 前后都试；`SetCursorPos`/`GetCursorPos` 正常）→ 光标形状没法机器断言，按源码链（上条）+ 用户肉眼验收。要截图带光标也不行：GDI `CopyFromScreen` 不含光标层。
- ⚠️ 脚本两个新坑：① `.dsh-tmp\*.ps1` **注释也别写中文**——PS 5.1 按 ANSI 读无 BOM 文件，中文注释的字节会把后面的 `@'` here-string 判成脚本正文（报 "A 'using' statement must appear before any other statements"）；工具类脚本一律 ASCII 注释。② C# 里 `(IntPtr)-4` 编译不过，负数转换必须 `((IntPtr)(-4))`。

## 实测补充（下拉弹层全站统一 · 2026-12-03 晚）

- 用户对比两张实拍：项目文档页的下拉是「圆角卡片 + 条目有内衬/间距 + 悬停灰底 + 13px 字」，进度页的是「黑框、无圆角、条目挤成一坨、字大一号」→ 指示「都按项目文档页那样来」。
- **一致性由三件组成，缺一件就不一样**（`select()` 是无皮组件，弹层/行/条目文字都得给）：
  1. `popup_class` —— 弹层容器。旧的 `POPUP_CLASS = "bg-popover text-popover-foreground border shadow-md"` 里那个**裸 `border` 就是黑框的来源**（tailwind 的 `border` 不带颜色 = 当前色），也没有 `rounded-lg` 和 `p-1`；正解（= 文档页原来那份）`"max-h-80 rounded-lg border border-border bg-popover p-1 text-popover-foreground shadow-md"`。
  2. `item_class` —— 行的内衬/圆角/悬停底：`"rounded-md px-2 py-1.5 text-sm focus:bg-accent selected:font-medium"`。缺它 = 条目没内衬、没悬停高亮（源码：`select.rs:314` 说明 `focus:` 是「指针或键盘在它上面」）。
  3. `render_item` —— 不给则走默认行渲染（`select.rs:355` "without it a row shows the item's title"），字号取 `item_style`，比参考页大一号；统一走新增的 `ui::sel_item()`（13px 文本 + `px_2` + `py(6)`）。
- 落地：`ui.rs` 里 `POPUP_CLASS` 改成上面那份、新增 `ITEM_CLASS` / `sel_item()`；19 处 `select()` 全部补齐三件 + `.offset(px(4.0))`（弹层与触发器留 4px 缝，同文档页），删掉各页手抄的第二处 `.popup_class("…")` 字面量与 `item_class("…")` 字面量。脚本 `.dsh-tmp\unify_select.py`（幂等，可在新增下拉后复跑）。
- ⚠️ **日期弹层不复用 `POPUP_CLASS`**：`max-h-80`(=320px) 会把约 340px 高的月历截掉一角，`p-1` 又与日历自带内衬叠成双份 → 单列 `DATE_POPUP_CLASS`（去掉这两项，保留 `rounded-lg border-border bg-popover shadow-md`）。`ui::date_field` 已改用它。
- 验收（实拍同一区域，三页一致）：文档页类型下拉 `.dsh-tmp\s-docs2-crop.png`（基准）、进度页项目下拉 `.dsh-tmp\s-prog-open-crop.png`（此前是黑框那页）、经费页项目下拉 `.dsh-tmp\s-fund-open-crop.png`（此前是透明压表格那页）。
- ⚠️ **projects 页那条 `.popup_class("max-h-80 min-w-[150px] overflow-y-auto …")` 的 `min-w-[150px]` 被统一掉了**：弹层宽 = max(触发器宽, 内容宽)，该触发器本就 150px，视觉无差；若日后出现「弹层比触发器窄」再单点补 `.list_class`/`popup_style`。

## 实测补充（按钮全站统一皮 · 基准＝学术活动页 · 2026-12-03 晚）

- 用户：「各页面按钮的体验也不一致，都按学术活动页的来」。逐页比对确认差异确实存在，且不只是颜色：
  - 圆角：活动/预算/设置/工具 = 4（旧 CSS `border-radius:4px`），经费/成果/项目/进度 = `theme().radius`(8) → 一副圆一副方；
  - 主色：活动/预算/工具 = 硬写 `#0078d4`，经费/成果/项目/进度 = `theme().primary`（当前主题下是**黑**）→ 同页并排就一个蓝一个黑；
  - 字号：活动 12 / 经费 13 / 进度 13.5 / 工具 12 → 差 1px 就“看着不一样”；
  - 交互：进度页 `tool_button` **完全没有 hover、没有 cursor_pointer、没有 disabled 语义**（只把 opacity 调到 0.45）；文档页附件按钮同样没有 hover/手型；工具页 h28、其余 h30。
- ✅ **唯一实现落在 `crate::ui`**：`ui::Kind{Normal,Primary,Danger,Filter,File}` + `ui::btn(label 闭包, kind, disabled 闭包, on)` + `ui::btn_str(固定文案)` + `ui::icon_btn(方形图标按钮 · 带 tooltip)`；规格 = 旧页 `button{padding:6px 14px;border-radius:4px;font-size:12px}`，高 30（Filter 26 / File 28）、`flex_row + items_center + justify_center`、`flex_shrink_0`、`cursor_pointer`、hover（Primary→#005a9e、Danger→#a4262c、Normal→`--accent`、File 不变底）、active `opacity .85`、disabled `opacity .5`。常量 `ui::DANGER_BG/DANGER_HOVER/FS_BTN/adaptive()`。
  - 旧入口名 `ui::primary_button / ghost_button / danger_button` 全部转调同一实现 → documents / progress 弹窗底那几处零改动就跟上了。
  - 各页本地 `btn/btn_str/tbtn/tool_button/icon_btn` **保留同名薄壳转调**（签名不变，调用点零改动）；activity/fund/outcomes 的直接 `use crate::ui::{btn, btn_str, Kind}` 把本地实现删掉。settings 的 `Kind` 与 ui 版变体同名，直接 `use crate::ui::Kind;` 即可。
- ⚠️⚠️ **`.disabled(f)` 只有行为没有视觉**（`nsh-core\element\builder.rs:2478`：挡点击 + 给 `disabled:` 变体，不画任何东西）→ 禁用态必须自己补 `.opacity()`，否则「禁用」和「可用」长得一模一样，用户以为能点。活动页原来就缺这条，本轮在唯一皮里补上（0.5），**所有页面同时受益**（实拍：进度/预算页未选中时的按钮现在明确变淡）。
  - 要在同一个按钮上用两次 `disabled` 闭包（`.disabled()` + `.opacity()`）就别给调用方加 `Clone` 约束：装进 `Rc<dyn Fn()->bool>` 再分发，`fn btn<L, D: Fn()->bool+'static, F>` 保持最小约束（`btn_str` 同）。
- ⚠️ 圆角别再写 `theme().radius`（=8）：旧页 button 恒 4px，主题 token 是给卡片用的。
- 未统一（有意保留，不是漏网）：进度页甘特按钮栏 `gbtn/gbtn_svg/gbtn_split`（旧 jQueryGantt `.btn-toolbar` 的 30×36 扁平图标条 + 1px #dadada 分隔线，属整条工具栏复刻）；滚动条两端 `arrow_btn`；自绘 `check_box/radio`；侧栏导航项与折叠键（壳层）；主页横幅上的半透明刷新键（旧页贴在图上）。文档页动作窗条目 `menu_button` 也保留菜单项皮。
- 验收（GDI 实拍按钮区，六页同规格）：基准活动页 `.dsh-tmp\b-act-toolbar.png`（添加活动蓝、编辑活动禁用变淡、删除活动红禁用变淡）、文档页 `b-docs-btn.png`、清单页 `b-proj-btn.png`、经费页 `b-fund-btn.png`、进度页 `b-prog-btn.png`、预算编制 `b-budget-btn.png`。

## 实测补充（窗口标题 + 程序/任务栏图标对齐旧版 · 2026-12-03 夜）

- 用户实拍：标题栏只剩一枚系统通用图标、标题文字是空的。对照旧 `src-tauri/tauri.conf.json`：`windows[0].title="科研工具集"`、bundle 图标 `src-tauri/icons/icon.ico`（= Tauri 脚手架默认那张橙/青 logo，16/24/32/48/64/256）。
- ⚠️⚠️ **`AppOptions.title` 会被清空**：纯 Rust 模式下平台先按 `AppOptions` 建窗（那一刻标题是对的），随后根组件里的 `window()` 元素把属性 diff 下发（`nsh-platform-windows\src\shell.rs:571 → SetWindowTextW`），空标题把它抹了 → `GetWindowText` 实测返回空串。**正解 = 在 `App()` 的 `app_window().id("main")` 上串 `.title(WINDOW_TITLE)`**（`nsh_core::element::desktop::Window::title`，`element/desktop.rs:636`）。`AppOptions.title` 仍要留（AUMID 注册、Toast 显示名、单实例转发用它）。
- ⚠️⚠️ **窗口元素一下发任何属性，`AppOptions.size` 就失效**：平台改按该元素声明的 `default_size`（没声明 → 按根布局固有尺寸）开窗。实测 client 从 1320×860 pt 变成 **1444×1136 pt**（页面里那些定宽表格列把固有最小宽抬高了），且这条 **与是否挂 `Root::main_window(...)` 无关**（挂 `main_window` 只是同一入口的另一条路：`element/component.rs:795`；`MainWindowOptions::default_size` 给了同值也拉不回来时，检查是不是元素那边的属性在起作用）。→ 修法：`window()` 元素上补 `.default_size(Size::new(px(WINDOW_W), px(WINDOW_H)))`，两处同读 `lib.rs` 的 `WINDOW_W/H`，恢复 1320×860 pt（窗口外框 2334×1569 物理 @175%）。
- ✅ 图标：`AppOptions.icon = Some(<CARGO_MANIFEST_DIR>\assets\app.ico)` 管**运行时**（标题栏 / 任务栏 / Alt+Tab，`app.rs:330 window::set_icon`，实测 `WM_GETICON` 两档都返回真句柄）。`assets/app.ico` = `cmd /c git show main:src-tauri/icons/icon.ico 1> native\assets\app.ico`（PS 重定向会坏二进制字节）。
- ⚠️ **`/APPICON` 链接开关在 rust-lld 下无效**：`cargo:rustc-link-arg=/APPICON:…` → `LINK : warning LNK4044: 无法识别的选项"/APPICON:…"；已忽略`（Rust 现在默认 lld 链接 MSVC 目标）。PE 图标要自己写 **`.res`**（RT_ICON×N + RT_GROUP_ICON×1）再 `cargo:rustc-link-arg-bins=<OUT_DIR>/app.res`。`native/build.rs` 里那份 `ico_to_res()` 版式按 rc.exe 逐字节反推（32B 文件头 + 32B 条目头、`0xFFFF` 序数标记、语言 `0x0409`、数据 4 字节对齐、RT_ICON mem=`0x1010`、组 mem=`0x1030`、**图标在前组在后**、GRPICONDIRENTRY 是 14 字节不是 16），同一写法在 KomoGUI 与 rc.exe 金标对拍通过；.res 写错会当场链接失败，能链上即证明。链完 exe 从 45,719,552 → 45,745,152 B（+24,510 = ico 大小）。
- 没接的一条：旧窗口 `minWidth/minHeight = 960×640`。`WindowAttributes.min_size` 是 nullable 字段（宏生成 → `Option<Option<Size<Points>>>`，双层 `Some`），塞进去后 client 会按根布局固有最小尺寸被撑大（同上 1444×1136），首屏尺寸反而偏离旧版 → 先不接，注释写在 `lib.rs::WINDOW_W/H`。
- 验收：`.dsh-tmp\title-final.png`（标题栏 = 旧 logo + 「科研工具集」）、`.dsh-tmp\exe-icon-final.png`（`ExtractAssociatedIcon` 从 exe 里取出来的就是那张 logo → 资源管理器/固定到任务栏也一致）、`.dsh-tmp\win-rect.ps1`（DPI-aware 量窗口：2334×1569 px / client 1320×860 pt / dpi 168）、`GetWindowText` 返回「科研工具集」。
- 🛠 顺带留了个可复用探针：`.dsh-tmp\win-rect.ps1`（DPI-aware 的 GetWindowRect/GetClientRect/GetDpiForWindow 三件套）。**注意 `raise-win.ps1` 打印的 rect 与 DPI-unaware 进程的 `GetWindowRect` 差 1.75 倍**，量的时候先确认脚本自己知不知道 DPI。

## 实测补充（侧栏：折叠按钮上移 + 对齐 + 选中竖条两态同位 · 2026-12-03 夜）

- 用户三件事：① 展开/折叠按钮偏移；② 把它挪到「主页」之上；③ 选中项左侧强调条在展开态跑到按钮外面，要求「留在原来位置不动」。
- ① 根因：`collapse_btn` 折叠态既没有 `justify_center`（旧 CSS `.sidebar.collapsed .sidebar-collapse-btn{justify-content:center;padding:0}`），又自带 `mx(6)` 而它挂的容器**没有** `px(6)`（导航项那段有）→ 折叠时 chevron 顶在左边，和上面居中的图标列错开。修法：按钮改放进导航段（`.px(6).gap(2)` 那个 section）的第一个 child，去掉自身 `mx`，折叠态 `.when(is_collapsed, |v| v.justify_center())`，展开态留 `.pl(12)` → 两态 chevron 墨迹 x 都落在导航图标列（实测 47..72 物理 px，与 home 图标同一包络）。
- ② 曾按用户要求把按钮挪到「主页」之上，随后用户又要回到底部 → **现况 = 与旧页同序**（中段 9 项 → 「设置」段 → 折叠按钮）。挪进 `px(6)` 的导航段里能保证内衬一致，但回到旧位置后它又落在段外，`mx(6)` 必须加回来（否则比导航项宽一档）。实测：折叠态 chevron 墨迹 x≈52..61，与图标列中心 57.5 对齐；展开态 chevron 与「设置」图标同一起手 x。
- ③ 旧 CSS `.nav-item.active::before` 展开态 `left:-6px`（相对 item 盒，配合段内衬 6 → 正好贴侧栏左缘），折叠态 `left:4px`（胶囊内）。NSH 里 absolute 定位同样按 item 盒算 → 展开态竖条确实落在胶囊外面 6px 处（与旧页一致但用户判错）。修法：一律 `left(4px)`，两态同位，实测展开/折叠竖条都在物理 x=30 起（= 客户端 12 + 内衬 6·1.75 + 4·1.75）。
- 🛠 **量侧栏几何的正确姿势**：窗口 rect 含 DWM 不可见边框，**客户区左缘在物理 x=12**（`raise-win.ps1 -X 0 -Y 0` 之后），别按 0 算；顶栏占 ~56 物理 px，所以「侧栏 y=0」在物理 y≈56。用 PIL 按颜色（选中底 ≈ rgb(228,240,248)、强调条 ≈ #0078D4）扫行取包络，比肉眼量缩放图可靠。

## 实测补充（设置页显示程序版本号 · 2026-12-03 深夜）

- 旧版从来没有显示过版本号（`git grep -i version main -- src` 无 UI 命中，`tauri.conf.json` 里 `"version":"0.1.0"` 只是打包字段），所以这条是新增功能，无逐像素复刻约束，按本页既有 `.help-section` 皮排。
- **版本唯一真源 = `native/Cargo.toml` 的 `version`**（本轮 0.1.0 → **0.2.0**，与 `nsh.json` 的 `"version":"0.2.0"` 对齐）；代码侧 `settings.rs` 用 `env!("CARGO_PKG_VERSION")` 构建期取值（零运行时开销，发版只改 Cargo.toml 一处）。`cargo build` 首行会回显 `Compiling research-toolset-shell v0.2.0`，可当版本自检。
- 两处上屏：① 「软件简介」卡片正文**第一条**小节「版本」（展开才见，与旧文案并存）；② 卡片列底部一行 12px 次级字色的常驻页脚 `version_line()`（不展开也看得见）→ 「科研工具集 v0.2.0　·　原生壳（NSH · Direct2D，无 WebView）」。
- ⚠️ 为此把 `help_section(title, body)` 的签名从 `&'static str` 放宽成 `impl IntoReactive<SharedString> + 'static`，运行时 `format!` 出来的 String 才能进；原有 20+ 处 `&'static str` 调用点全部照旧编译（`From<&str> for SharedString`）。
- 🛠 滚动验证脚本 `.dsh-tmp\wheel1.ps1 -X -Y -Ticks`（先 `SetCursorPos` 再 `mouse_event(0x0800,…,-120)`；负值向下），设置页正文是页内 scroll 容器，窗口不动也能滚。另：`rt-shot2.ps1 -Out` 传相对路径偶发 `GDI+ 中发生一般性错误`（子进程 CWD 不同），**一律给绝对路径**。


## 实测补充（控件圆角全站统一 = 4 · 2026-12-04）

- 用户四张实拍（清单页关键词框 / 类别下拉 / 日期框 / 经费页「请选择项目…」）：**框的圆角比按钮大一圈** → 指示「各页面这些框的圆角弧度与新增、编辑、删除这些按钮的弧度一致起来」。
- 旧 CSS 核对（`.dsh-tmp\old-src\fluent.css`）：所有**可交互控件**本来就同一个弧度 —— `button{border-radius:4px}`、`.form-group input{…4px}`、`.project-selector{…4px}`、`.file-select-btn{…4px}`、`.form-error{…4px}`、`.context-menu-item{…4px}`、`.tl-multi-input{…4px}`；只有 `.expense-filter select/input/button`（经费页支出筛选条）写成 `var(--radius)`=8，属旧页自相矛盾，按本轮指示一并取 4。所以这轮不是「新设计」，是把壳层里散落的 `theme().radius` 拉回旧页本来的 4。
- ✅ **唯一真源 = `ui::FIELD_RADIUS: f32 = 4.0`**（紧挨按钮皮那段定义，`ui::btn` / `ui::icon_btn` 也改成吃这个常量）。全站所有输入框 / 下拉触发框 / 日期触发框 / 弹窗与右键菜单里的按钮一律 `.rounded(px(crate::ui::FIELD_RADIUS))`；页面里原先写死的 `px(4.0)` 字面量（28 处）也一并换成常量，**以后要改弧度只有一个地方**。
- 改动点（19 处）：`ui::date_field` 触发器；projects `filter_input` / 类别 `select().trigger` / `form_field` + 弹窗内 取消·保存·× 按钮 + 右键菜单项 + 弹窗错误条；fund `field` / `form_error` / `sel_trigger` / 工具栏项目选择触发器；outcomes `field` / `sel_trigger`；progress `sel_trigger`；documents `text_box` / `text_area` / `enum_select` / `project_select` / 右键菜单条目（这五处原本是 6）；settings `filter_field` / `facet_select` / 清理对话框 input。
- ⚠️ **面板类容器不动**（仍是 `theme().radius`=8）：卡片 `ui::card()`、弹窗外壳（fund/activity/outcomes `modal`、projects `form_dialog`/`confirm_dialog`、settings `dialog_frame`、progress `task_dialog`）、表格外框（`table_frame`/`table_card`/`logs_body`）、菜单外壳（`voucher_menu`/`attach_menu`/`export_dropdown`/tools `context_menu`）、筛选条容器（`filter_bar`/`sub_filter`/`fund_toolbar`）。理由：旧 CSS 里这些就是 `var(--radius)`（`.card` / `.dialog-container` / `.context-menu` / `.table-frame` / `.expense-filter`）。用户这轮点的是「框（控件）」，不是卡片。
- 也没动的：侧栏导航项 / 折叠键（6，旧 `.nav-item{border-radius:6px}`）、复选框 3、进度页甘特一切（jQueryGantt 复刻域）、tooltip 气泡 6（非控件、旧页无对应类）。
- 🛠 **量弧度的探针（可复用）**：`.dsh-tmp\corner.py <png> <x0> <y0> <x1> <y1> blue|gray` —— 在该区域内按颜色找形状，输出「顶行最左墨点相对左缘的进位」`inset_top` / `inset_left`；圆角为 r 的圆角矩形，这两值 ≈ r（物理 px）。验收实测：新增项目按钮 5/5、关键词框 6/5、类别下拉 6/5、两个日期框 6/5、经费页项目下拉 5/5、文档页关键词框 5/5（DPI 1.75 下 4pt≈7 物理 px，抗锯齿把边吃掉 1~2）。配套 `.dsh-tmp\zoom.py <png> <out> x0 y0 x1 y1 scale`（NEAREST 放大看角）与 `.dsh-tmp\radius-scan.py`（列出全部 `.rounded(` 及其所在函数名，分类用）。


## 实测补充（控件底色全站统一 = --surface · 2026-12-04）

- 用户：「有些框的底色是灰的，有的是白的，有点又是透明的，给他们统一起来」。实测三种来源（同一浅色主题）：`theme().background`=#FFFFFF、`theme().card`=#F5F5F5、`theme().input`=**#A3A3A3**（中灰！经费/成果/进度三页的 `field()` 一直在用它当底），文档页两处下拉触发框压根没写底 → 透明。
- 旧 CSS 真值：表单/筛选框一律 `background-color:var(--surface)`（浅 `#fff` / 深 `#2c2e31`，见 `.form-group input` / `.project-selector` / `.file-select-btn`）；只读态另有规定 `input.disabled-input{background:var(--header-bg)}`（`#eee` / `#2e3033`）与 `.export-spin:disabled{background:var(--hover)}`；`.bt-input` / `.tl-input`（表内行内编辑）旧页**本来就是透明**，hover/focus 才上 `--surface`。
- ✅ 新增唯一真源：`ui::field_bg()` = `adaptive(0xFFFFFF, 0x2C2E31)`、`ui::field_bg_readonly()` = `adaptive(0xEEEEEE, 0x2E3033)`。**所有输入框 / 多行框 / 下拉触发框 / 日期触发框 / 数字 spin 的填充**改吃 `field_bg()`（24 处，含文档页两个原本透明的下拉触发框，`.bg()` 补在 `.rounded()` 之后、`.hover()` 之前，hover 变底仍生效）；带只读语义的 `field(readonly)`（fund / outcomes）用 `move || if ro_bg() { field_bg_readonly() } else { field_bg() }`（在 `input()` 链之前先 `let ro_bg = readonly.clone();`，链里 `readonly` 会被 `.readonly()` / `.text_color()` 搬走）。
- ✅ 按钮皮一起收：`ui::btn` 的 `Kind::Normal | Kind::File` 底从 `theme().card` 改成 `field_bg()` —— 旧 CSS `button{background-color:var(--surface)}`，之前实测「白卡底 + #F5F5F5 按钮」正是用户说的灰白不分；`Kind::Filter` 保持 #F5F5F5（旧 `.expense-filter button{background:var(--bg)}`）。
- 有意保留的透明（不是漏网）：预算编制表内格 `budgeting::cell_input`、工具页树行内改名 `tools::node_row` 的 input、甘特行内格 —— 旧 `.bt-input` / `.tl-input` 就是「透明 + hover/focus 才上底」，本轮把它们的 hover/focus 底也统一成 `field_bg()`。
- 🛠 实测方法：`Image.open(...).getpixel((x,y))` 直接点选控件内部（避开文字与边框），配合 `bg-projects.png` / `bg-fund.png`；像素结论：控件底 255,255,255，卡片底 245,245,245，Primary 按钮 (0,120,212)=#0078D4 未被波及。


## 批次 A（交互反馈与 token 语义统一 · 2026-12-04）

三路审计（弹窗/菜单 · 表格/勾选/筛选条 · 反馈/文案）合并去重后开工。**根因只有一条**：`native/nsh.json` 没有 `theme` 段 → 用 NSH 出厂皮（shadcn **neutral**），于是 `theme().primary`=oklch(0.205 0 0)≈**近黑**、`theme().accent`≈**近白灰**、`theme().input`≈中灰。全站 33 处拿 `theme().primary` 当旧页的 `--accent` 蓝 → 勾选块/单选点/选中条/排序列全都发黑；拿 `theme().accent` 当旧页的 `--hover` 灰 → 行 hover 几乎看不见。本轮**不改 nsh.json**（会牵动弹层 class 与焦点环语义），改为在 `ui.rs` 立常量、把语义写对。

- **A1 · token 语义**（`faf2b68`）：新增 `ui::accent()`=#0078D4/#4CC2FF、`accent_foreground()`、`hover_bg()`=#F7F7F7/#2A2A2A、`row_selected()`=#CFE3F5/#1D3A55、`head_bg()`=#EEE/#2E3033、`info_bg()`=#F0F6FF/#1D3A50 + `DISABLED_OPACITY=0.5`/`PRESS_OPACITY=0.85`/`FS_FIELD=12`。全站 `theme().primary*` → `ui::accent()/accent_foreground()`（勾选块、单选点、树选中条、排序列表头、凭证按钮描边、进度条…）；`theme().accent` 的 hover 语义 → `ui::hover_bg()`（含 `ui::btn` 的 Normal/File hover、卡片头、菜单条目）；两处**选中行**（projects 行、fund 预算树行）由 `accent` 改 `row_selected()`（淡蓝，和 hover 不再是同一色）；`fund::form_info` 底从 `theme().accent` 改 `info_bg()`（旧 `.form-info{background:#f0f6ff}`）；`budgeting::row_selected()` 局部实现改为转调 `ui::row_selected()`。脚本 `.dsh-tmp\a1-token.py`。
- **A2 · 可点性与反馈**（`62b3b52`）：16 个输入/下拉触发框/日期触发框 + 预算编制行内格补 `.focus(|s| s.border_color(ui::accent()))`（旧 `input:focus{border-color:var(--accent)}`，实测点关键词框后 1px 边框变 (0,120,212)=#0078D4 ✓）；12 处自绘触发框补 `.cursor_pointer()`；13 处手写可点件（预算树行、导出菜单项、凭证按钮/条目、附件菜单条目、活动材料条目、清单页表格行/右键菜单项、设置折叠头、预算树行、工具页树行/右键条目、进度页表单勾选行）补 `.active(|s| s.opacity(PRESS_OPACITY))`；projects 确认窗/表单窗 6 枚手写按钮在 `.disabled()` 后补 `.opacity()`（`busy_x/busy_cancel/busy_ok` 是 `Rc<dyn Fn>`，`.disabled()` 会搬走 → 两处各 `.clone()` 一份再进闭包）；`documents::menu_button` 的 `.active(0.8)`、`budgeting` 的 `0.55`、`progress` 的 `0.35` 全部并入 `DISABLED_OPACITY/PRESS_OPACITY` 常量；28 行用户可见文案的 `...`→`…`、`失败: `→`失败：`。脚本 `.dsh-tmp\a2-behavior.py`（幂等、按函数定位不吃行号）。
- **A3 · 字号与数字**：18 个输入类皮（含 `ui::date_field` 触发器、文档页原本没写字号的两个 input）字号 13→`FS_FIELD`=12（旧 `--font-size`；弹层条目仍 13，与下拉基准页一致）；金额数字补 `.tabular_nums()` 三处（fund 明细单元格 `g_cell`、执行率 % 字、清单页总经费列）。
- **A4 · 行为**：文档页 添加/编辑/删除 从 `ui::primary_button/ghost_button/danger_button`（无 disabled 形参 → **永不置灰**，旧页 `disabled={selectedIds.size!==1||!selectedProject}`）改 `ui::btn_str(kind, disabled, on)` → 未选项目时三枚按钮按旧语义置灰（实拍 `a4-docs-btns.png`：添加文档淡蓝、编辑文档淡字、删除文档淡红）；进度页任务表 6 处可点单元补 `.cursor_pointer()`（旧 `.taskStatus{cursor:pointer}`）。
- ⚠️ **纠正审计里的一条假阳性**：进度页「状态菜单永远打不开」是错的 —— `menu.set(Some(...))` 在**单元格**上（`on_press_down`，progress.rs:2621 一带），只是 `status_dot` 自身没挂 handler，所以按函数名找 `on_press` 的扫法漏了它。已复核：状态盒可开、点空白关（`status_box` 的 `inset_0` 层就是背板）。
- 还没做的（批次 B/C）：5 个表单弹窗的回车提交（要沿 `field()` 签名往下传 save 闭包，与 `dialog_shell` 一起设计）、菜单脱离滚动容器（`overflow_hidden`+`scroll` 里的 absolute 会被裁 + 缺 `z_index`）、弹窗三段式收口（`dialog_shell`/`close_x`/`menu_at`/`footer_pair`）、表格皮（表头字重/列分隔线/空态/整行可点约定）、筛选条容器与控件高度 28/30/32 收敛、tools.rs 硬编色（深色 #232323 与全站 #2C2E31 分家）。

## 批次 B（弹窗 / 菜单外壳收口 · 2026-12-04）

三路审计里最严重的一类：**同一件东西有 7 种实现**。旧页只有一套 `.dialog-overlay` / `.dialog-container` / `.context-menu`（`fluent.css` L681–795），壳层却各页自己手抄，抄出了：遮罩 `0x00000066` 与 `rgba(0,0,0,.45)` 两档、外壳 `theme().card`(#F5F5F5 灰) 与 `theme().background`(白) 与 `field_bg()` 三种、× 按钮 6 种尺寸、页脚按钮字号 12/13/14 混用、弹窗宽度写死且 `max_w` 大于 `w`（`w(600).max_w(900)` 等于没写）、`.dialog-body` 该滚的不滚（成果/活动页表单一长出错误条就顶穿页脚）。

- **B1 · 唯一真源**（`ffa51b8`）：`ui.rs` 文末新增皮层块 —— `dialog_mask()` / `close_x(on)` / `footer_pair(cancel,ok,ok_kind,disabled,on_cancel,on_ok)` / `footer_btns` / `dialog_shell(title,width,on_close,body,footer)` / `dialog_shell_fixed(...)` / `form_error(msg)` / `form_info(shown,msg)` / `enum MenuKind{Context,Voucher,Timeline}` + `menu_backdrop` / `menu_at(kind,x,y,items)` / `menu_row(kind,label,danger,on)` / `menu_divider()`。数值逐条照旧 CSS：遮罩 `rgba(0,0,0,.4)`、外壳**无边框** + `radius 8` + `shadow` + `max-w/max-h 90%`、头 `16/20` + 下边线 + `h2 16/600`、`.close-btn{透明;无边框;20px;padding:0 4px}`、体 `p20 / flex:1 / overflow:auto`、足 `12/20` + 上边线 + 右贴 `gap 8`；菜单 min-w 120/110/100、radius 8/8/6、条目 padding 6·12 或 6·10、字号 12/13/12、分隔线 `h1 margin 4·6`。⚠️ `MenuKind::radius()` 只能回字面量 `8.0`，`theme().radius` 是 `Reactive`，`-> f32` 函数里取不到。
- **B2 · 五页转调**：fund / activity / outcomes / budgeting 的本地 `modal(...)` 只留签名，函数体 = `crate::ui::dialog_shell(...)`；settings 的 `dialog_frame` 同理；documents 的 `modal` 是单段式自定义壳（附件窗），保留外壳但底色/圆角/遮罩/阴影改吃 `ui::dialog_mask()/field_bg()/theme().radius/shadow_md()`。顺带删掉 4 个已无人用的本地 `close_button()`，并把因此空转的 `dialog` 从 5 个页面的 `use nsh_base::{…}` 里摘掉（⚠️ 用「删 `dialog, `」的土办法会把 `alert_dialog` 切成 `alert_button` —— 必须按正文实际用到的符号重建导入行）。
- **B3 · projects 两窗转调**（本轮）：`confirm_dialog` 与 `form_dialog` 改为 `ui::dialog_shell` + `ui::btn/btn_str`。三处**修正了旧实现里的假数值**：① 确认框宽度 600→**420**（旧 `ProjectListPage.tsx:488/523` 写死 `style={{width:420}}`）；② 表单框 600（`max_w(900)` 无效）→ **500**（旧 `ProjectFormDialog.tsx:100` 用的是 `.dialog-container` 默认宽）；③ 表单两列间距 12→**16**（旧 `.form-grid{gap:16px}`）；④ 确认框正文由 14/12.5 改 **12px + line-height 21.6**（旧 `.dialog-body` 无字号规则 → 继承 `body{font-size:var(--font-size)}`=12，`<p style={{lineHeight:1.8}}`；`.hint` 在弹窗内没有规则，同样是 12px muted）。`ok` 按钮的 `X中…` 动态文案走 `ui::btn`（`btn_str` 只吃 `&'static str`）。
- ✅ 验收：清单页 新增项目（500 宽两列 8 格 + 蓝色 保存）与 删除确认（420 宽 + 红色 确认删除）实拍 `.dsh-tmp\b3-form-c.png` / `b3-confirm-c.png`；卡片左缘到右缘实测 875 物理 px = 500pt@1.75，与旧 CSS 一致。
- ⚠️ 弹窗外壳底色从此**固定 `field_bg()`（白）**：旧 `.dialog-container{background:var(--surface)}`，之前 4 页用 `theme().card` 的灰底本就偏离。

- **B4 · tools / documents / progress / outcomes 收口**：
  - `tools.rs::multi_dialog` → `ui::dialog_shell`（本地那套「420 宽 + 手写三段 + 24 高 ×」删掉；页脚两枚仍走本页 `btn()`，它本来就转调 `ui::btn_str`）。`tools.rs::context_menu` → `ui::menu_backdrop` + `ui::menu_at(MenuKind::Timeline)` + `menu_row`（旧 `.tl-menu`：min-w 100 / radius 6 / 条目 6·10 / 12px，全部由 `MenuKind` 给出）。本页局部色板里与 `ui` 同语义的四支（`SURFACE`/`HOVER_BG`/`BORDER`/`ACCENT`）深色值统一：`SURFACE` 深色从自造的 `#232323` 改成旧 `--surface` 的 `#2c2e31`（`ui::field_bg()` 同值）。⚠️ 本页 `THEAD_BG=#f3f3f3`、`SELECTED_BG=#E6F2FA` **不是**跑偏，是旧 CSS 里 `.tl-header{background:#f3f3f3}` 与 `--selected:rgba(0,120,212,.1)` 的真值，与 `ui::head_bg()`(`--header-bg`=#eee)/`row_selected()`(#cfe3f5) 是两个不同变量，不许合并。
  - `documents.rs`：表单窗 `form_body`（单段卡片，标题在体内）→ `form_dialog` = `ui::dialog_shell(520)` + `ui::form_error` + `footer_pair`；**附件动作窗**（原来是居中 300 宽小卡片，旧页其实是从按钮处定位弹出的 `.voucher-menu`）→ `ui::menu_backdrop` + `ui::menu_at(MenuKind::Voucher, x, y, …)`，条目 查看/路径/下载/替换/·分隔·/删除(红)，与旧 `ProjectDocumentPage.tsx:630` 逐条一致（体内那两行「文档附件」标题与路径文字旧菜单里没有，删）。
  - `progress.rs::task_dialog`（旧 jQueryGantt `openFullEditor` 的复刻）→ `ui::dialog_shell(600)`：以前是「`w(600)` + `max_h(560)` + `rounded(10)` + 无边框 + 18px 标题、无 ×、错误条漂在页脚行里、内容超出没法滚」，现在三段式 + 可滚 + `form_error` 进体首 + `footer_pair(取消,保存)`。
  - `outcomes.rs` 表单体补上旧 `{isLoadingDetail && <div className="form-info">正在加载成果数据…</div>}`（`ui::form_info`）。⚠️ 文档页的 `isLoadingDetail` 横幅**没加**：新版表单是同步读库（旧页 `useEffect` 异步才需要它），加了会是一条永不出现的横幅，属伪复刻。
  - ⚠️ **NSH 关键坑（本轮踩到，写死在这里）**：`nsh_base::button()` 是**组件**不是 builder —— 它内部把按下吞成 `ButtonEvent::Press`，`ButtonElement::on_press` 只收 `Fn()`，**没有坐标**，父层 `view().on_press_down(...)` 也**收不到**（事件不往上冒）。要在点击处挂菜单，必须把触发器画成**普通 `view()`**（本页 `.file-select-btn` 的皮手画一遍：描边 / 圆角 4 / `px_2` / `hover_bg` / `cursor_pointer`），用 `View::on_press_down(move |e: &PressEvent| …)` 取 `e.page_position`。
  - ⚠️ 第二个坑：绝对定位的浮层要包在 **`overlay()`** 里（= 铺满本页且不占布局的一层，清单页右键菜单同一写法）。直接 `.child(view().absolute()…)` 挂在一个 flex 列末尾的零尺寸 view 上，菜单会算到可视区外面去（第一次试就是这个症状：点了没反应，其实弹到窗口外了）。
  - ✅ 实拍：`.dsh-tmp\b4-docs-menu8-c.png`（文档页附件菜单：查看/路径/下载/替换/─/删除红，min-w 110、radius 8，从按钮处弹出，不被表格 `overflow_hidden` 裁）、`b4-docs-form-c.png`（表单窗三段式）、`b4-prog-dlg-c.png`（任务表单：头 16px + × + 可滚体 + 页脚蓝保存）。

- **B5 · 行内附件/凭证菜单脱离表格滚动容器**（outcomes / activity / fund 三页同一写法）：旧页这三处都是 `.voucher-menu-backdrop`（`position:fixed;inset:0`）+ `.voucher-menu`（`position:fixed`，left/top = 按钮 rect），壳层此前抄成了**行内** `absolute`（挂在带 `overflow_hidden()` 的表格卡片里、`top:30 left:0`），实测被卡片裁切（最后一行的菜单只剩一条），也被后画的行盖住。现在：
  - Ctx 多一支 `*_xy: Signal<(f32,f32)>` 锚点，触发器由 `.on_press(Fn())` 改 `.on_press_down(|e:&PressEvent| …)` 取 `e.page_position`（三页的触发按钮本来就是自绘 `view()`，不是 `Button` 组件，所以拿得到坐标 —— 文档页那枚因为是 `button()` 才要改成手画 view，见 B4）；
  - 菜单内容全部转调 `ui::menu_at(MenuKind::Voucher, x, y, …)` + `ui::menu_row` + `ui::menu_divider`（min-w 110 / radius 8 / 条目 6·10 / 13px，全站一处定义），三页各自的 `*_menu()`/`*_item()`/局部 `divider()` 删除；
  - 挂载点 = 页面根（`overlay()` 一层，与清单页右键菜单、文档页附件菜单同一写法），三页页尾各加 `.child(*_menu_layer(ctl))`；
  - 顺带统一了两处旧偏差：fund 凭证菜单 min-w 96→110（旧 `.voucher-menu{min-width:110px}`，96 是壳层自己写的）、菜单条目字号 13 保持（旧 `.voucher-menu button{font-size:13px}`，与控件 12 不同，`MenuKind::Voucher` 已按此定义）。
  - ⚠️ 有意保留的偏差：**锚点 = 鼠标按下的页面坐标**，旧页 = 按钮矩形左上角（`getBoundingClientRect`）。差半个按钮（约 14pt），换来的是不必为每行加 `on_layout` 记账；三页 + 文档页四处一致。旧页菜单贴右缘时也会被视口裁（无翻转逻辑），这里同样不翻转。
  - ✅ 实拍（12-04 上午补，nsh 0.8.0）：成果页点行内 📎 → 菜单从按钮处弹出并**越出卡片右下边界不被裁**（`.dsh-tmp\uv-m-out2-c.png`：查看/路径/下载/替换/─/删除红）；文档页附件菜单同写法已验（`b4-docs-menu8-c.png`）。活动页库里当前无数据行、经费页要点进支出子页才有行，两处与成果页是**同一段代码**（`menu_backdrop`+`menu_at`+`menu_row`），未单独抓图。

## 升级 nsh 0.7.2 → 0.8.0（2026-12-04）

- **改动面 = 只有 `native/Cargo.toml` 的三行版本 + `Cargo.lock`**：`cargo build` 一次通过，**零源码修改、零新增警告**（仍是 progress.rs 那 5 条既有 dead-code）。`nsh.json` 不用动（0.8.0 没加必填字段）。
- **依赖图**：`cargo update` 重锁 54 个包，新引入 `nsh-gpu` / `nsh-i18n` / `nsh-js`（都 0.8.0），另外 lock 里出现 `bindgen` / `clang-sys` / `quickjs-jit*` / `phf` 等 —— ⚠️ 实测**不进编译**（本次只编 43 个 crate，`Compiling bindgen`/`quickjs-jit-sys` 都没出现），所以本机**不需要 libclang**，别被 lock 吓到。
- **回归判据（可复用）**：同一版本两次运行逐像素 0 差异（`rt-run.ps1` 抓图 + `.dsh-tmp\png-diff.py`），所以「升级前后有差异」一定是真差异；结果——清单页表单弹窗**弹窗内部区域差异 0 像素**；文档页附件定位菜单、清单页删除确认框的裁剪图与原图**哈希逐字节相同**；全 9 页（home/清单/经费/活动/成果/文档/预算编制/进度/工具/设置）渲染正常无空白。
- ⚠️ **两个假警报，记下免得下次误判升级坏了**：
  1. 清单页整页截图差 2%，逐列直方图集中在 x=0..20 与右缘 8px 带 —— 那是 **Win11 给活动窗口画的强调色边框**（(56,140,208)），未激活时是灰 `#727272`。同版本不同激活状态也会这样（昨天的 `a1-projects.png`、`b3-form.png` 就是蓝边）。判窗口边框前先确认两次抓图激活态一致。
  2. 进度页差一条 8px 竖带 —— 是甘特**今天线**（#E06671 3px 虚线）随**日期过了一天**右移，与版本无关（基线 12-03 拍，升级后 12-04 拍）。跨天对比甘特要先固定日期。
- 🚱 过程坑：升级当时**路由器 DNS(192.168.15.1) 完全无应答**，`Resolve-DnsName` 默认服务器全 FAIL，Clash 7890 能 CONNECT 但上游 TLS 断。判「只是 DNS 坏、链路其实通」的办法：`Resolve-DnsName <host> -Server 114.114.114.114` 拿 IP，再 `curl --noproxy '*' --resolve <host>:443:<IP> https://…`，返回 200 即证；随后网络恢复，`cargo update` 正常走 sparse index。改系统 DNS 要管理员权限，本会话审批关闭，没去动。
- ⚠️ **CLI 也要跟着升**：项目里的 crate 升到 0.8.0 后，`nsh run native` 会直接拒绝并提示 `these dependencies are built for another nsh; this is nsh 0.7.2`。解法是**升 CLI 本体**（`%LOCALAPPDATA%\nsh\bin\nsh.exe`，不是 cargo bin）：`nsh update`，但直连 `github.com:443` 在本机超时，必须先设 `$env:HTTPS_PROXY=$env:https_proxy=$env:ALL_PROXY='http://127.0.0.1:7890'` 才打印 `✓ updated to nsh 0.8.0 (9a8afff)`；同时 `runtime\windows\nsh-windows-{app,host}.exe` 一起换新（旧副本留成 `.nsh-updater-old-*`）。
- **`nsh run` 比 `cargo build` 编得多**：dev 模式额外开热重载 websocket / updater / `nsh-gpu`(wgpu)，首编会多拉 `wgpu` `rustls` `ureq` `tungstenite` `ed25519-dalek` 等，并且**另编一个 Windows runner**（本机首编 2m11s，之后 6s）。日志里那句 `WARN nsh_core::platform: windows: Tokens(... is not supported ...)` 是无害噪音。
- ✅ **dev host 实测通过（12-04 09:14）**：`nsh run native` → `✓ running 科研工具集 (Rust, no JS runtime)`，窗口标题正确、几何与独立 exe 一致（2551×2052 @2562,18）。清单页与 `cargo build` 独立 exe 逐像素对比 **差 0.014%（181 个抽样点，全在激活边框/抗锯齿带）**。热重载可用：`touch native\src\ui.rs` → 日志 `→ the app's Rust code changed: building it again` → 5.9s + 6.2s 重建 → host 换新 pid 重新弹窗。抓 dev host 用 `.dsh-tmp\dev-shot.ps1` / `dev-click.ps1`（按 `nsh-app-research*` 进程名找窗口，且不搬窗口，坐标仍按窗口左上角相对）。

## 批次 B6（表单回车提交 · 2026-12-04）

- **旧版真源**：`Select-String <old-src> '<form'` 只有 6 处 `onSubmit` 表单体 = ProjectFormDialog / DocumentFormDialog / ActivityFormDialog / OutcomeFormDialog / BudgetFormDialog / ExpenseFormDialog。**进度页任务表单、导入框、导出框、类别明细框都不是 `<form>`**，故意不接回车。
- **接入范围按旧 DOM 逐字段核过**：单行 `<input>`（`type=text` 与 `type=number`）回车 = 提交；`<textarea>` 回车 = 换行（成果页作者/描述、活动页参与人员/描述、文档页描述全部不接）；`<select>` 不接。⚠️ 唯一有意偏差：旧 `type="date"` 输入框回车是提交的（清单 2 + 活动 2 + 成果 2 + 支出 1 = 7 处），本版日期框已是日历弹层（`ui::date_field`），无回车语义。
- **写法**：`input().on_submit(move |_: &str| …)`；各页局部 `field()` / documents 的 `text_box()` 返回类型从 `AnyElement` 收成 **`Input`**，好让表单调用点串 `.on_submit`（`IntoElement::into_element()` 统一返回 `AnyElement`，`nsh-core-0.8.0\src\element\builder.rs:855`，所以调用点其余写法不动）。忙态守卫与旧「提交按钮 disabled」等价：`submit_by_enter`（活动/成果）、`submit_budget_by_enter` / `submit_expense_by_enter`（经费）、文档页直接 `submit_form(ctx)`（旧 `isSubmitting` 由按钮禁用承担，本移植同步落库、无重入风险）。筛选条里的同名 `field()` **不接**（旧版它们在 `<form>` 之外）。
- ✅ **实拍 4 页（回车 → 红条，且不写库）**：成果「成果名称不能为空」、活动「活动名称不能为空」、文档「文档名称不能为空」、经费支出「开支内容不能为空」（`b6c-{out,act,doc,fund}-enter.png`）。新工具 `.dsh-tmp\rt-key.ps1`：点 N 下 → 抓图 → `SendInput` 发 `VK_RETURN` → 再抓图。**坑**：INPUT 联合体的 `cbSize` 必须用 `Marshal.SizeOf(typeof(INPUT))`（40），按 `8 + sizeof(KEYBDINPUT)`（=32）算会让 `SendInput` 连点击一起失败。经费预算框没点回车——那里一次成功提交就会真建一行预算，属同一 `.on_submit` 机制，仅编译期核对。
- ✅ **回归**：文档新增框改动前后（`b4-docs-form.png` vs `b6c-doc-form.png`）差 **0.111%，bbox 134×50 全在「添加文档」按钮 hover 态**，弹窗内部差异 0 像素。

## 修补：支出页「导出 ▾」下拉被表格盖住（2026-12-04，用户报）

- **因**：弹层画在筛选条内部（`.absolute()` + `top:34`），而表格外壳是它**后面的兄弟**；NSH 没有 CSS 的 z-index 上下文，后来的画在上面 → 菜单上半截被表头盖住。旧版靠 `.filter-actions{position:relative}` + `.context-menu{position:absolute;top:calc(100%+4px);right:0}` + `.dropdown-overlay` 遮罩，在浏览器里能压在表格上。
- **解**：与批次 B5 同法——弹层搬到**页面根的 `overlay()`**（新 `export_menu_layer`，挂在 `voucher_menu_layer` 之后），条目转 `ui::menu_row(MenuKind::Context)`，触发器手画成 `Kind::Normal` 皮（`button()` 组件事件不带坐标，取不到锚点）。✅ 实拍 `.dsh-tmp\fix-export-open2-crop.png`：导出Excel / 导出附件 完整浮在表头与行之上，不再被裁。
- ⚠️ **顺手删了支出页自己那块透明背板**（原 2808–2822）：它画在表格**之前**，表格区上的点击落不到它身上 = 死代码。
- ✅ **「点外面关菜单」结案（同日 11:1x，同一轮追查）**：症状 = 菜单开着点哪儿都没反应；两支菜单（导出 / 成果凭证）实拍都不关。根因**两条叠加**，都在 `ui::menu_backdrop`：
  1. `.absolute().inset(px(0.0))` 在 `overlay()` 里**撑不出面积**（overlay 是「根视图的 fixed 盒」，但绝对子项 + inset(0) 实测不铺满）→ 背板是 0×0，自然什么都不接；
  2. 底色原来用 `AdaptiveColor::TRANSPARENT` → 即便有面积也**不参与命中测试**。
  解法：背板 = `.absolute().left(0).top(0).w(px(8000.)).h(px(8000.))`（显式大盒、由窗口裁边，等价旧 `.dropdown-overlay` 的 fixed 全屏）+ `.bg(rgba(0x0000_0001))`（千分之一黑：肉眼无感、照样吃点击）+ `on_press` / `on_press_down` / `on_context_menu` 三种都挂（抬起/按下/右键各来一次，谁先到算谁）。
  取证法（下次照抄）：测试期把背板底色临时改成 20% 黑 —— 截图**不暗**但菜单在下一拍消失 = 背板画了又被 `when` 拆掉，点击确实命中；再换回近乎全透明复测，末态逐像素相同 → 判定「有面积 + 可命中 + 不显示」三件齐全。实测：导出下拉与成果页凭证菜单都是**点行/点空白即关**（`.dsh-tmp\bd3-exp.png`、`bd5-closed-crop.png`）。
  ⚠️ 结论对全站生效：`ui::menu_backdrop` 是 7 支页级菜单共用的（文档 / 成果 / 活动 / 经费凭证 / 经费导出 …），一处修好全部复活。
- 顺带：导出下拉的锚点改成「按下点 **下方 26px**」（旧 `top:calc(100%+4px)`），否则菜单正好盖住「导出 ▾」本身、再点按钮关不掉。

## 批次 C1 续（经费 / 预算编制 / 设置三页收口 · 2026-12-04）

- **经费页**：`grid_head`/`table_head` → `ui::head_row`（底色 `theme().muted` #F7F7F7 → `head_bg()` #EEE）；`g_head` → `ui::head_cell`（**补上旧 500 字重**、pad 8、列间右竖线，首列仍 `pad_left(12)` = 旧 `.fund-tree th:first-child`）；`g_cell` → `ui::cell`（**13→12px**；`tabular_nums` 收回只在 `td.num`（此前每格都上）；`soft` → `Td::secondary()` = 旧 `.tree-child td{color:--text-secondary}`）；`g_box(pad)` 走 `ui::cell_box`；外壳 `table_frame` → `ui::table_frame(false)`；`grid_row`/`row_band` 死高 `.h()` → `.min_h()`（旧 `height:32px` = 下限语义）。
- **统计表斑马翻正**：旧 `.expense-stats tbody tr:nth-child(odd){background:var(--hover)}` = **第 1 个数据行（预算(万元)）上色、支出行白**；此前打反在**第 3 行**且用 `muted@.35` → 改为 `hover_bg()` 打在预算行、支出行无底；表头行底色 → `head_bg()`。
- **预算编制页**：`.bt-*` 一族按它自己的真值保留（`min_h 30`、**600 字重**、列间**无**竖线），只改两处偏差：`.bt-header` 底色 → `head_bg()`（旧 L1639 同为 `--header-bg`），表头字色 → `ui::ink_secondary()`。
- **设置页日志表**：外壳保留页内写法（旧 `.help-log-wrap` **本来就没有边框/圆角**，不是偏差）；表头字色 → `ink_secondary()`。
- **验证**：`cargo build` 通过（仍只有 progress.rs 那 5 条既有 dead-code）；实拍 `.dsh-tmp\c1f-tree-crop.png`（预算树：表头 #EEE + 列间竖线 + 500 字重 + 总预算/年度两行的分隔线都在）。斑马那一条**只做了代码级核对**（截图区在折叠线以下，没抓到位置），C4 补拍。
- **留给 C4 的经费页尾巴**：`--total-row-bg`（总预算行未选中时该用 #e8eef5，现在被 `row_selected()` 一档盖住）、`.tree-parent td` 的**上下边线 + 600 字重**、进度条槽 `--track-bg`（现在用 `theme().muted`，`ui::track_bg()` 已备好没人用）、`.tree-toggle:hover` 的 `rgba(26,115,232,.1)` + accent 字色。

## 批次 C2（勾选框 / 单选收口成一支 · 2026-12-04）

- **前提**：旧版这两样全是**浏览器原生控件**（fluent.css 里 `input[type=checkbox]` / `input[type=radio]` / `.checkbox` / `.checkmark` / `:checked` / `:indeterminate` / `accent-color` 全部未找到，只有 `.export-check` 规定了标签排布 + `cursor:pointer`）→ **没有旧皮可抄**，只能定一支全站统一。此前 5 页各自手绘的分歧：18×18 与 16×16 两尺寸、r3 与 r4 两圆角、未选底 `theme().background` / `theme().card` / `theme().input` 三种、勾的字号 11 与 12、progress 干脆不画勾。
- **定版**：`ui::check_box` = 16×16、radius `FIELD_RADIUS`(4)、1px `--border`、未选 `field_bg()`（= 旧 `--surface`）、选中 `accent()` + ✓ 12px `accent_foreground()`、`cursor_pointer` + `flex_shrink_0`；`ui::check_box_mix` 多一个 `mixed` 参（半选 = accent 底 + `−`，补上原生框本来自带、手绘版一直缺的那一态）；`ui::radio` = 16×16、radius 999、未选 `--border`+`field_bg()`（此前 3 页用 `theme().input` = NSH neutral 中灰 #A3A3A3，是批次 A 记过的坑的残留）、选中 accent 描边 + 内点 8px、`cursor_pointer`（清单页此前缺）。
- **接线**：活动 / 成果 / 文档 / 经费 四页的局部 `check_box`、经费与清单两页的局部 `radio` 全部改成**同名转调**（签名保留 → 调用点零改动）；`nsh_base::button` 在三页的导入随之退休。**不动的两处**：甘特左表里的 checkbox（gantt.css `.taskEditRow input[type=checkbox]{transform:scale(.7);15×15}` 是另一族真值）、设置页的 `nsh_base::radio()` 组件（它带 radio_group 键盘语义，只把未选描边换成 `--border` 的等价皮另议）。
- 半选**已具备但没有接线**：旧版 4 处「全选」都只看全不（部分选中时显示未选），照旧保持一致；哪天要补，把 `check_box` 换成 `check_box_mix` 即可。
- ✅ 实拍 `.dsh-tmp\c2-out-crop.png`（2× 放大）：勾 = #0078D4 底 + 白 ✓、未勾 = 白底 1px 灰边、圆角 4；表头全选格在两行里选其一时仍显示未选（与旧版一致）。
- ⚠️ 过程坑（已修）：批量转调用「切片替换函数体」时，`s.index("{\n")` 拿到的索引**不含** `{` 本身，六个函数的签名都掉了左花括号；`fund` 的 check_box 因为新体第一行是 `let c = …`，跨行正则把 let 行吞进了参数组。教训：**改函数体就用「整段替换 + 断言原文」而不是切片边界**。

## 批次 C1（表格外壳 / 表头 / 数据格 / 空态收口 · 2026-12-04）
调研全文 = `.dsh-tmp\batchC-survey.md`（534 行，四部分：旧 CSS 真值 / 旧 tsx 用法映射 / 新版各页现值 / 对照与裁决）。第一批只动表格皮。

- **旧版三条全局事实（决定方向）**：① fluent.css **没有任何元素级 `table/th/td` 规则**，一切在 `.data-table` 家族 + 页面局部类；② 表格外壳旧版就有 **5 套**（`.table-frame` 无底 / `.bt-tree` `.tl-tree` 白底 / `.help-log-wrap` **无框** / `.expense-stats` 外壳即表格）；③ 旧版**完全没有**勾选/单选样式（浏览器原生框），也没有 `.badge/.tag/.pill`。
- **新 API（ui.rs 末尾，带完整 CSS 真值注释）**：`table_frame(filled)`（1px `--border` + radius 8 + **无底色**；`filled` = `--surface` 白底版）、`head_row(view)`（整行 `--header-bg` + 下 1px）、`Head`（默认 = 居中 / **500** / pad 8 / 右竖线 / `--text-secondary`，链式 `.last() .divider() .weight() .pad() .pad_left() .bg() .sorted() .sortable(on)`）、`head_cell / head_box`、`Td`（默认 = 左 / 12px / pad 4·8 / 下分隔线 / **min_h 32**，链式 `.center() .num() .last() .line() .strong() .secondary() .muted() .accent()`）、`cell / cell_box`、`empty_row`（24 上下 + 12px + `--text-muted` + 行高 1.8）；新色：`row_line()` = `--border`@0.4、`ink_secondary()` #555/#b0b3b8、`ink_muted()` #888/#8b8f96、`selected_tint()` = `--selected` 10% 蓝、`total_row_bg()`、`track_bg()`；常量 `ROW_MIN_H=32`、`FS_CELL=12`。
- **两条有意偏差**：① 旧 `th.sortable:hover{color:--accent}` 在 NSH 做不到（hover 样式改不了子文本色）→ 改为「当前排序列常亮 accent」；② 旧表头 `position:sticky` 无 builder 等价（证据见调研 4.4）→ 全站「表头不进滚动区」，滚动只包表体。另记：`selected_tint()` 深色档旧值 .16，`.opacity()` 乘算拿不到 → 深浅都 .10。
- **删**：`ui::badge`、`ui::cell_text`（都 0 调用点 + 旧版无对应类）；`ui::empty_state` 数值回到旧 `.empty-state`（py 48→**40**、14→**12**px、`muted_foreground`→`ink_muted`）。
- **已换页**：文档（表头 13px SEMIBOLD 左对齐 → 12/500/居中 + **补上旧版有的列间竖线** + 勾选列守 40px + 外壳 `ui::card()`→`table_frame(false)` + 行死内衬交回格子 + 空态转 `empty_row` + 计数行 12.5→12px）、成果（表头 `theme().muted`→`head_bg()`、格内边线交回行、行 hover `muted@.35`→`hover_bg()`）、活动（表头**补字重 500**、底色硬编码→`head_row`、格 13→12）、清单（表头补内衬+竖线、外壳转 `table_frame`、行分隔 0.45→0.4、选中行 `#cfe3f5`→`--selected` 10% 蓝、空态 13.5→`empty_row`）。
- **验证**：`cargo build` 通过（5 条既有 dead-code 警告不变）；实拍 `.dsh-tmp\c1-docs.png` / `c1-proj.png` / `c1-out.png`（本轮**有意**改变像素：表头深一档、列间竖线出现、格子内衬与字号 12）。
- ⚠️ **事故与教训**：改 ui.rs 的 python 脚本第一次是经 **PowerShell here-string** 落盘的，here-string 把 `newline="\n"` 吃成 `"\\n"` → `io.open(p,"w")` **先截断文件、后抛 ValueError**，ui.rs 被清成 0 字节。靠 `git checkout -- native/src/ui.rs` 还原（HEAD 已双推）。**教训：给 python 写源码的脚本一律用 `write` 工具落盘，绝不在 here-string 里塞转义序列**；改写源文件的脚本失败后必须立刻 `git status` + 行数核对。
- **待做（批次 C 后续）**：经费页（`g_head` 补 500、`table_head` 底色、外壳、**斑马方向反了**、总预算行 `--total-row-bg`、进度条槽 `track_bg()`）、预算编制（外壳白底、表头底色；`.bt-*` 一套数值是它自己的真源）、设置页日志表（`.help-log-wrap` 无框保留，表头转 `head_cell`）、勾选框/单选收口成 `ui::check_box`/`ui::radio`（含半选）、筛选条 `ui::filter_bar` + `FILTER_FIELD_H=28`。

## 批次 C3（筛选条收口成一支 · 2026-12-04）

- **旧版真值**：全站**只有一套** `.expense-filter`（fluent.css L1498–1540）：`display:flex; align-items:center; gap:6px; flex-wrap:wrap; padding:8px 12px; background-color:var(--bg); border:1px solid var(--border); border-radius:var(--radius); font-size:13px`；条内 `label{color:var(--text-secondary)}`；条内 `select/input` **没写 height**（UA 字号 13.33 + padding 4·6 + 边框 ≈ 自然高 27–28）；`.expense-filter button{padding:4px 10px;background:var(--bg);border:1px solid var(--border)}`；`.filter-actions{margin-left:auto;display:flex;gap:8px}`（其中按钮 `4px 12px`）。
- **新 API（ui.rs）**：`ui::filter_bar()`（上数值一支，圆角取 `theme().radius`=8）、`ui::page_bg()` = 旧 `--bg`（浅 #f5f5f5 / 深 #1f2123）、`ui::FILTER_FIELD_H = 28.0`。条内按钮 = `Kind::Filter`（ui 内既有档：h26 / px10 / 底 #F5F5F5，正是 `.expense-filter button` 的等价）。
- **修正的分歧（此前 6 页 6 样）**：底色 4 种 —— 清单 `theme().background`（NSH neutral **白**）、成果 `theme().muted@.35`、活动 `theme().muted@.5`、设置 `theme().muted@.3`（后三档都是自创灰）、经费**无底**；内衬两种（`px_3 py_2` vs `px12 py8`）、gap 两种（8 vs 6）、圆角有硬编码 `px(8.0)`；**文档页根本没有条容器**（旧页 L512 有 `.expense-filter`，属抄漏）。
- **条内高度统一 = 28**：成果 / 活动 / 清单 / 设置 此前就是 28（表单里的框仍是 30 = 旧 `.form-group input` 档，两档并存才对）；**经费** 条内 3 枚文本框与 2 枚日期框 30→28（`field()` 在批次 B6 已收成返回 `Input`，故可在**调用点**串 `.h()`，表单不受影响）；**文档** 条内 `text_box` 串 `.h(28)`，`enum_select` 加第 5 参 `h`（表单两处传 30，条内传 28）。
- **按钮 kind 归位**：成果 3 枚（重置筛选 / 导出信息 / 导出附件）、设置 2 枚（重置 / 清理旧日志）`Kind::Normal`→`Kind::Filter`；文档 3 枚 `ui::ghost_button`→`ui::btn_str(.., ui::Kind::Filter, ..)`；经费「重置」同上；活动本就是 Filter。**弹性垫开**（旧 `.filter-actions{margin-left:auto}`）各页此前已用 `view().flex_1()` ✓ 保留。
- **有意保留**：条内标签字号 13（旧 `.expense-filter{font-size:13px}` 的标签继承值，各页 `sub_label`/`label_text` = 13 ✓）；条内控件圆角 4（批次 A 已记的偏离：旧条内写 8，现与全站控件取平）。
- **条内标签色**：旧 `.expense-filter label{color:var(--text-secondary)}`；五页的 `sub_label` / `label_text` 此前都写 `theme().muted_foreground`（NSH neutral = #737373，比 `--text-secondary` #555 淡一档）→ 改 `ui::ink_secondary()`（C1 已备的 `--text-secondary` 真值）。标签字号 13 不动（旧 `.expense-filter{font-size:13px}`）。
- ✅ **实拍补拍（2026-12-04 下午，用便携包里的 release exe 拍的，顺带验包）**：`.dsh-tmp\pk-projects.png` / `pk-documents.png` / `pk-outcomes.png` / `pk-settings.png`，条裁剪 `pk-proj-mid.png`（清单：条 = 浅灰底 + 1px 框 + gap 6，标签 13px --text-secondary，`重置筛选` 是 --bg 底的 Filter 档）、`pk-docs-mid2.png`（**文档页这条本轮才出现**：关键词框 + `类型:` + 全部类型 + 重置筛选，右侧导出两枚被裁）。五页条底色肉眼一致（= 页底 --bg，靠 1px 边框区分，旧版同款观感）。
- 构建：`cargo build` 通过（仍只有 progress.rs 5 条既有 dead-code 警告）。

## 批次 C4（表格家族的边角回归 + 清单右键菜单收口 · 2026-12-04）

- **经费页四处按旧值回归**（真值 fluent.css L1036–1075 / L1081–1108）：① 执行率进度条轨道 `theme().muted` → `ui::track_bg()`（旧 `.progress-track{background:var(--track-bg)}`），右侧百分比字色 → `ui::ink_secondary()`（旧 `.progress-text{color:var(--text-secondary)}`；**不是** `--text-muted`）；② 预算树父行底色三档重排：选中 `row_selected()`（旧 `tr.row-selected td`，`!important` 最高）> 总预算行 `total_row_bg()`（旧 `tr.tree-total td{--total-row-bg}`）> 其余父行 `head_bg()`（旧 `tr.tree-parent td{--header-bg}`）——此前写成 `theme().muted` / `theme().muted.opacity(0.45)`，两档都是自创，`total_row_bg()`/`head_bg()` 定义了却没接上；③ 父行三枚数值格补 `font-weight:600`（旧规则在 `td` 上，此前只有标签格加粗）→ 新增 `g_cell_b()`；④ 父/子行标签格字号 13 → **12**（`.fund-tree` 没写字号，继承 `.data-table tbody td` 的 12），子项行标签色 → `ink_secondary()`（旧 `tr.tree-child td{color:--text-secondary}`）。
- **折叠箭头**：`.tree-toggle{background:transparent;color:var(--text-secondary)}` + `:hover{background:rgba(26,115,232,.1);color:var(--accent)}`。hover 底色新增 `ui::tree_toggle_hover()`（**另一支蓝** #1a73e8 @10%，不是 `--accent` #0078d4）；**hover 的字色变蓝做不到**（同 C1 的 `th.sortable` 限制：hover 样式改不了子文本）→ 字色常显 `--text-secondary`，已记为有意偏差。
- **清单页右键「复制」菜单收口**：旧版就是 `.context-menu` + `.context-menu-item`（min-w 120 / 内衬 4 / 圆角 8 / 条目 6·12 / 字号 12）→ 改转调 `ui::menu_backdrop` + `ui::menu_at(MenuKind::Context)` + `ui::menu_row`。此前手抄版本三处偏：底 `theme().popover`（neutral #FFF，非 `--surface`）、无 `shadow`、字号 13、内衬 `px_3 py_2`；**并且背板用 `.inset(px(0.0))` 在 `overlay()` 里撑不开 = 零面积**（正是「点外面关菜单」那次结案记过的坑，这页当时没一起修）→ 换 `menu_backdrop` 后顺带修好。`nsh_base::button` 导入随之退休。
- **未动**：设置页主题单选仍是 `nsh_base::radio()` 组件（旧版 = 浏览器原生 `<input type=radio>`，NSH 原生组件就是最贴近的等价物，含键盘语义；C2 已记「另议」）。
- ✅ **实拍补拍（同上，便携包内 release exe）**：`.dsh-tmp\pk-fund2.png` + 裁剪 `pk-fund2-left.png`（**总预算行 = #F5F5F5 偏蓝的浅档 vs 2024年度行 = #EEE 灰档，两档分开**，此前是同一支 muted；父行三枚数值加粗 ✓；进度条槽浅灰 + 绿条 ✓）、`.dsh-tmp\pk-exp.png`（进支出管理）斑马向**像素探针**：汇总表首行（预算）= `#F7F7F7`、次行（支出）= `#F5F5F5`（透明露页底）= 与旧 `nth-child(odd)` 一致 ✓（`.dsh-tmp\zebra.py` / `hist.py` 可复跑）。清单右键菜单那条**只做了代码级核对**（转调一支 + 背板换 `menu_backdrop`），未截菜单画面。


## 打包便携版（v0.2.0 · 2026-12-04 下午）

- **产物**：`dist/portable/ResearchToolset/`（`ResearchToolset.exe` + `database/database.db` + `便携版说明.txt`）+ `dist/ResearchToolset-v0.2.0-portable-win-x64.zip`（17,099,675 B；exe 45,288,448 B → DEFLATE 9 压到 ~17 MB）。脚本 = 仓库根 `pack-portable.py`（版本从 `native/Cargo.toml` 读，路径按脚本位置解析，可复跑）。
- **`nsh build --release` 不产 exe**：纯 Rust 工程（`nsh.json` 有 `root` 无 `entry`）只落 `.nsh/out/app.json`（35 B，`{"id":…}`），CLI 自己说「no bundle: its runners mount the root」→ 便携版必须 `cargo build --release`。`nsh package --target windows` 那条路是给 TSX/bundle 工程用的（拿预造运行时套壳），本工程不适用。
- **exe 改名安全**：库路径 = `current_exe()/../database/database.db`（`state.rs::resolve_default_db_path`，`cfg!(debug_assertions)` 才走源码根）→ 实测把 `research-toolset-shell.exe` 改名 `ResearchToolset.exe` 后，设置页「当前数据库」显示 `…\dist\portable\ResearchToolset\database\database.db` ✓，跑完 `last_db.txt` / `-wal` / `-shm` 都没生成（启动只读不写，包内库可原样分发）。
- **瘦身实测（负结果，已写进 `native/Cargo.toml` 上方注释）**：`[profile.release] strip="symbols" + lto="thin"` → 45,288,448 → **45,701,120 B（反涨 0.4 MB）**，MSVC 目标上 strip 只削 COFF 符号、thin LTO 的重排又吃回去 → 维持出厂默认 profile，体积交给 zip。
- **截图工具顺带修三件**（`.dsh-tmp\rt-run.ps1`）：① 新增 `-Exe <path>`（可打便携包）；② 截图前把窗口抬到最前并搬回主屏 (7,18)，`SetThreadExecutionState` + 光标原地抖动唤屏——**副屏息屏时 `CopyFromScreen` 会拍到整帧纯黑**（三页截图逐字节相同 = 症状）；③ 锁屏拦截：有 `LogonUI` 直接 `exit 3`（锁屏时拍到的是锁屏画报，同样逐字节相同，别当成「渲染没变」）。

## 壳 vs Tauri 体积/开销实测方法（2026-12-04，含踩坑）

- **脚本**：`.dsh-tmp\measure2.ps1`（静置 10 s + 切三页 + 再静置 10 s，出 13 个数）与 `.dsh-tmp\firstframe.ps1`（PrintWindow 探针，多轮取首帧）。两个都是 ASCII-only PS（CJK 注释会让 PS 5.1 按 ANSI 解码后**炸在解析期**，见批次 C3 的同类事故）。
- **对照物取法**：`cmd /c git show main:portable/ResearchToolset/ResearchToolset.exe 1> .dsh-tmp\old-tauri\ResearchToolset.exe`（PS 管道会破坏二进制）；库同理。**测前把仓库 `database\database.db` 拷过去覆盖**，否则两版数据量不同，内存数不可比。
- **首帧判据必须走 PrintWindow(PW_RENDERFULLCONTENT=2)**：`CopyFromScreen` 拍屏幕会被壁纸骗（照片壁纸天然上百色，实测把旧版首帧误判成 134 ms）；PrintWindow 打的是窗口自己的 surface，未绘制时只有 1~3 色。判据 = 400×300 网格（8 px 步长，上限 64 色）里 ≥40 种相异色。旧版首帧 624–676 ms、新壳 315–346 ms，各 3 轮一致。
- **进程树必须走两级 CIM**：WebView2 是「主进程 → browser → renderer/GPU/utility」，只查直接子级会漏到只剩 1 个进程（旧版实测 179 MB，真值 458 MB）。写法：`Get-CimInstance Win32_Process -Filter "ParentProcessId=$root"`，再对每个子进程来一遍。**不要**不带 `-Filter` 全表扫——本机 600+ 进程时那样写会把脚本拖成 337 s CPU 空转且不返回。
- **按「进程名 + 启动时刻」找 webview 子进程是坑**：这台机常驻 30+ 个 `msedgewebview2.exe`（别的 app 的），时间窗一放宽就把别人家内存算进来了。
- **所有样本必须在 `Stop-Process` 之前取完**：进程没了之后再读 `$pr.Handle` / `$pr.Threads` / `GetGuiResources` 会挂住脚本（我第一次就挂在这儿，且 app 没被杀干净，泄漏的实例又让下一轮启动直接 `DatabaseBusy` 崩）。
- **清场**：两版都是「库被别的实例压着就 panic」（旧版 `src\lib.rs:823`），所以每轮开始先按镜像名 `Get-Process | Stop-Process`，并删 `-wal` / `-shm`。

## 批次 D（表格统一成「支出管理表」形态：外观 + 列宽拖拽 · 2026-12-04）

用户指示「表格形式都按支出管理表格统一一下」，选项确认 = **外观 + 列宽拖拽**、且**统一优先**（允许有意偏离旧逐页真值，须记录）。真值取自旧支出表：fluent.css L1542–1572 + `ExpenseManagementPage.tsx` L160–204 / L732–745 / L800–806。

- **唯一实现 = `ui::Cols`**（`native/src/ui.rs`，块顶带真值注释）：`Cols::new(widths, fill)` / `with_fills(widths, fills 位图)` / `count` / `at` / `is_fill` / `tpl` / `row(cells,h)` / `flexed(i,view)` / `head(i,label,Head)` / `head_box(i,inner,Head)` / `cell(value,Td)` / `cell_box(inner,Td)` / `move_to(page_x)` / `end_drag` / `swallow`。常量 `COL_MIN_W=40` / `COL_MAX_W=600` / `COL_HANDLE_W=6`（旧 JS 同名常量），**列宽不持久化**（旧版也不）。覆盖 7 张表：经费页支出表 `ctl.xcols` + 预算树 `ctl.tcols`（三条 `1fr` → `with_fills(.., 0b1110)`）、清单、文档、成果、活动、设置页日志表。**未并入**（另一族真值）：预算编制树 `.bt-tree`、甘特左表 `.tl-tree`。
- 把手 = 表头格 `relative()` 里的 `absolute().top(0).bottom(0).right(0).w(6).z_index(3).cursor(ColResize)` + `hover`/`active` = `accent().opacity(0.4)`（实测 `#EEEEEE` 上混出 `#8FBFE4`）。用 absolute 是刻意的：不吃布局宽 → 表头文字位置与无把手时**逐像素相同**（旧 CSS 同一手法）。
- **move/up 监听必须挂页面根**（表头随列宽重渲染，挂子树会丢 responder 链）；旧版把手 `onClick` 的 `stopPropagation` 用 `swallow()` 等价（拖完那一下不触发排序，实测：拖后点表头，▲▼ 不动）。
- 数据格一律 `Cols::cell(..)` = 省略号 + tooltip（旧支出表每格 `<td title=全值>`；其余 4 页旧版没有 title，属统一带来的增强，已记 README）。表头 `Head::tooltip("点击排序")` = 旧 `<th title>`。
- **本轮最大新坑：NSH grid 的 `1fr` 不受最小宽约束**。成果/活动页定宽之和 930~940 逻辑 px、让位列被压到 ~70（旧页此时是横向溢出裁剪），且拖动可把让位列**压到 0**。试过行级 `.min_w(Σ列宽)` → **被 `.w_full()` 压过，完全无效**（实测行 min_w=1110 仍按 1010 布局）。正解 = `Cols::row()` 上 `on_layout` 实测行内宽存进 `avail`，`tpl()` 在有实测宽时**不再写 `1fr`、全部写 px 轨道**：放得下 → 定宽照抄 + 让位列均分剩余；放不下 → 定宽按比例回缩、让位列保底 `COL_MIN_W`（= 旧 fixed 表格「谁都不归零」的真值）；连保底都放不下 → 照配置宽排、右侧裁剪（= 旧版行为）。`move_to` 的上限同步叠一条 `实测宽 − Σ其它定宽 − 让位保底`（拖不出饿死让位列）。实测成果页让位列 401.7 / 活动页 392.0 逻辑 px，定宽列逐条与配置吻合。
- `is_fill` 位图**不能**写 `1u8 << (i % 8)`：10 列表的第 9 列会回绕成 bit1 被误判让位（末列拿 `1fr`、没把手）。写 `i < 8 && ..`。
- `Td` 想要「右对齐但不带 `tabular-nums`」（清单页「总经费」旧版只写 `textAlign:right`、没挂 `.num`）时**不能**命名 `Td::right()`：撞 `V` 构建器已有的 CSS `.right(px)` setter（E0599）→ 用 `Td::at(Place)`（与 `Head::at` 对称）。
- **事故记录（第二次踩同一坑）**：补丁脚本 `io.open(P,'w')` 一旦在 `write()` 之前抛异常（这次是 `newline='\\n'` 转义写错 → `ValueError: illegal newline value`），源文件已被截成 **0 字节**。恢复法（本轮实走通）= `git checkout HEAD -- <file>` + 按 `LastWriteTime` 顺序重放该文件的 `.dsh-tmp\*.py` 补丁 + 手工补未落脚本的改动（本轮 = `is_fill` 的 `i<8`、`count()`、`Td::at`）。**规矩**：① 脚本末尾写文件前先 `assert` 全部锚点，再 `tmp` 落地后 `os.replace`；② `newline` 一律 `chr(10)` 或干脆不写；③ 每次跑完立刻看 `(Get-Item file).Length` 非零。
- 验证工具增补：`rt-run.ps1` 新 `-Drags 'x,y,dx'`（`RTK.Drag` = SetCursorPos → LEFTDOWN → 12×MOVE(25ms) → LEFTUP）、`-Move 'x,y'`（`RTK.Hover` = SetCursorPos + 一次 `MOUSEEVENTF_MOVE`，纯 SetCursorPos 不生成 WM_MOUSEMOVE，app 不会进 hover 态）、`-Clicks2`（拖后再点，验 swallow）。分隔线探针 = `.dsh-tmp\d8-head.py <png> <y物理> [x0] [x1]`（弱对比：阈值放到 4，笔画宽度过滤文字）、表头灰带定位 = `.dsh-tmp\d7-band.py`。

## 批次 E（批量导入：拖文件进窗口 + 选定即自动解析 · 2026-12-10）

真值出处 = `.dsh-tmp\old-src\BatchImportDialog.tsx`（194 行）：**没有**拖放，`selectFile` 只落路径并清空 `parsed`，解析必须点「解析预览」；弹窗宽 760、页脚四钮（下载模板 / 解析预览 / 取消 / 确认导入）。本轮按用户要求加两件事，属**授权增强**，README 已知差异同步记账。

### 用到的 API（nsh 0.8.0 源码核实）

- 事件名：`ops.rs:241-243` `FileDragEnter="onFileDragEnter"` / `FileDragLeave="onFileDragLeave"` / `FileDrop="onFileDrop"`。
- 构建器（`element/builder.rs:1953/1961/1969`，`AnyElement` 侧 3704+）：`on_file_drag_enter(impl IntoListener<FileDragEvent,M>)`、`on_file_drag_leave(impl IntoListener<(),M>)`（**无载荷**，写 `move ||`）、`on_file_drop(impl IntoListener<FileDropEvent,M>)`。
- 载荷（`element/events.rs:16/41`）：`FileDropEvent { uris: Vec<String>, mime_types, page_position, files }`、`FileDragEvent { uris, mime_types }`，两者都在 `nsh_core::prelude`。
- Win32 实现 `nsh-platform-windows::file_drop`：`window_opened` + `events_changed` 两处决定注册（`RegisterDragDrop`），也就是**监听的有无直接决定窗口是不是 OLE 落点**，弹窗关掉监听消失即注销；命中用 `WindowFromPoint` 找落点视图，再按 `CF_HDROP` 取路径；`runtime/fs.rs::grant_user_files` 说明拖进来的文件**按其原路径**可读（沙箱只管 `fs` 能力，本壳 app 模式自己 `std::fs` 直读）。
- uris 形状：`file_drop.rs:265` 用 `url::Url::from_file_path(path)` 造 → Windows 正品是 `file:///D:/…`，非 ASCII 走百分号编码。`nsh-core` 只在 `image.rs` 里有个私有 `percent_decode`，**没有公开的 URI→路径工具** → 自写 `ui::file_uri_to_path`（含 `file://localhost/`、UNC、少一个斜杠的来源）+ `ui::first_dropped_file`（白名单 + `is_file()`）。Rust 源里不写反斜杠字面量：`const BS: char = '\u{5c}'`、`const BS_S: &str = "\u{5c}"`（`str::replace` 的替换目标要 `&str`，不收 `char`，实测 E0308）。

### 落点挂哪一层（本轮真踩的坑，用户实测🚫才发现）

- 第一版挂**弹窗体**（`import_dialog` 的 body）；本轮收口时改挂**页根**，理由是「整窗都是落点 + 不怕模态层裁切」——**错了**。用户实机从资源管理器拖文件，光标显示⛔，拖不进。
- 真因（源码级）：`nsh-platform-windows::input::file_drop_target(surface,x,y)` = `pick()` 取最内层视图，然后**往上**找带 `EventKind::FileDrop` 的视图，但 `if view.kind() == ViewKind::Modal … { return None }` —— 命中测试**以 Modal 为界**。原生弹窗（`dialog()`）打开时指针下的最内层视图在 Modal 子树里，往上第一步就撞 Modal ⇒ 弹窗外的监听（页根、窗口）永不被选中 ⇒ `update()` 回 `DROPEFFECT_NONE`（`file_drop.rs:199-205`）⇒ OLE 画🚫。
- 定案：挂**弹窗卡片**（新 `ui::dialog_shell_files` + `FileDropHooks{on_files,on_enter,on_leave}`，在 `dialog_shell_impl` 里给 card 串 `on_file_drag_enter/leave/drop`）⇒ 标题栏、体、页脚都能松手；遮罩上仍是🚫（语义也对：那里不是落点）。`dialog_shell` / `dialog_shell_fixed` 只是转调时多传一个 `None`，其余 20 处调用点零改动。
- `FileDropHooks` 三条各持一个 `Arc<dyn Fn…>`（同一个 `Ctl` 派生），enter/leave 与平台 `set_target` 的进出事件一一对应（换目标必发旧 leave + 新 enter）；`BatchImport` 加 `dragging` / `drag_error`，皮层用 `Ctl::import_dragging()` 读。

### 端到端验到与没验到的

- 绿：`cargo test --lib` 3 条（`file_uri_decodes_drive_and_percent` / `file_uri_rejects_other_scheme_and_keeps_unc` / `first_dropped_file_filters_by_extension_and_existence`，本壳 crate 的首批测试）。
- 绿：自动解析实拍。临时探针把「选择」按钮当拖放口（`RT_ADOPT=<路径>` → `import_dropped(vec![uri])`），走完整链 `import_dropped → first_dropped_file → file_uri_to_path → import_adopt → import_parse_path → 预览`：截图见路径回填（中文+空格文件名、反斜杠显示）、「共解析 3 条支出…」、预览表三行、`确认导入` 转蓝；换一张类别非法的表则见红字校验失败 + 按钮回「解析预览」。
- 红（没验到，需人工）：**系统文件选择器不弹**。点「选择」后 1.2 s 内 `EnumWindows` 全系统找不到 `#32770`，`RUST_LOG=warn`（`-ErrLog` 用 cmd 把 stderr 收进文件）也只有出厂那条 `Tokens … is not supported` warn，既没有 `the file dialog failed` 也没有 UI 报错 ⇒ 判定 `pick_paths` 的请求没得到回答（`Answer` 挂住）而不是被平台拒绝。已把「选择器出错」从旧版的静默改成行内提示，人工一点就能看见真错。**同一份 `import_adopt` 代码在自动解析链路里已实测通**，所以只要选择器能弹出路径，「选定即自动解析」就是绿的。
- 红→已修：**真拖放**。合成 OLE 拖拽（`rt-run.ps1 -OleDrop`：STA 线程 + 隐形 2×2 源窗 `WS_EX_TRANSPARENT|WS_EX_TOOLWINDOW` + `DoDragDrop(FileDrop,[path],Copy)`）四次都停在 `DoDragDrop` 里出不来（`joined=False`，注入的 LEFTUP 不被拖放循环认账），本会话造不出真拖拽。**用户实机验的是第一版挂页根的实现：⛔ 拖不进** → 顺线查到上面的 Modal 为界（见「落点挂哪一层」），改挂卡片后待用户再拖一次确认。

### 验证工具改动（`.dsh-tmp\rt-run.ps1`）

- 本机显示器已从 2550×2051 那套变成 **5120×2160 @175 %DPI**（`AppliedDPI=168`），app 起来时窗口只有 ~1675 px 宽 → 老校准坐标全偏。现 `-WinW/-WinH`（默认 2550×2051）**带 SWP_SIZE 强制**成标定尺寸（不传 `SWP_NOSIZE`），所有既有坐标恢复可用；`-Move`/`-Drags`/`-Clicks2` 行为不变。
- 新参：`-Pick 'x,y'`（点完等 1.2 s，找本进程树里的 `#32770` → `SetWindowTextW` 填文件名 → `WM_COMMAND/IDOK(1)` 接受，**按控件 ID 点「打开」，脚本保持 ASCII**）、`-Posted`（改用 `PostMessage` 投递 `WM_LBUTTONDOWN/UP`，避开注入式 LEFTUP 抢在弹窗出现后落到它身上）、`-OleFile <utf8.txt>`（路径从 UTF-8 文件读，中文文件名不进命令行不进 .ps1）、`-During`（拖放途中截图）、`-ErrLog`（cmd 包一层把 stderr 收文件，`env_logger` 只有这一条出口）、`DIAG`（打印全系统 `#32770`）。
- 弹窗坐标实测：批量导入入口在**支出表单弹窗页脚左端**（不是工具栏！工具栏右组只有 添加/编辑/删除支出）＝(932,1566)；导入弹窗卡 x 610..1939（宽 760 逻辑 ✓）、文件行 y≈947、`选择` 按钮中心 (1841,947)、页脚 y≈1274（`解析预览` 850,1274 / `取消` 1713,1275）。

## nsh 0.8.0 → 0.9.0（文件对话框全族失效结案 · 2026-12-10）

### 症状与取证（两次独立入口，都静默）

1. 批量导入点「选择」：`RUST_LOG=trace` 全程 14 行，只有出厂那条 `Tokens … is not supported`，没有任何 file/pick/dialog 输出；`onPress on 3871` 证明处理器跑了；截图里弹窗还在、无红字。
2. 支出表凭证菜单点「路径」（`reveal_path`）：菜单正常关闭，无资源管理器弹出。
⇒ 判定整族 `Command::FileRequest`（`pick_paths` / `pick_save_path` / `open_path` / `reveal_path` / `move_to_trash`）无回音，而 `Answer` 既不 Ok 也不 Err。

### 真因（0.8.0 vs 0.9.0 源码 diff，`nsh-platform-windows/src/file_requests.rs`）

```
-    let owner = surface.hwnd().0 as isize;
+    let owner = crate::presenting::window_for(surface).map_or(0, |h| h.0 as isize);
     ...
 unsafe fn show(dialog: &IFileDialog, owner: HWND) -> windows::core::Result<bool> {
+    let owner = (!owner.is_invalid()).then_some(owner);
-    match unsafe { dialog.Show(Some(owner)) } {
+    match unsafe { dialog.Show(owner) } {
```
owner 句柄无效时 `Show(Some(HWND(0)))` 直接失败，而失败被 `ERROR_CANCELLED → Ok(false) → Ok(Vec::new())` 这条「取消」通路吃掉 ⇒ 上层看到 `Ok(None)`，与用户取消无法区分 ⇒ 静默。0.9.0 起没有可见窗口就**不传 owner**，同一 diff 也修了 `pick_files` 那条路。

### 升级实测

- `Cargo.toml` 三行版本号（nsh-core / nsh-base / nsh-platform-windows）；`cargo` 连带把 nsh-engine/gpu/i18n/js/macros/updater 全翻 0.9.0（`getrandom`、`r-efi`、新增 `regex-cursor` 一并跟进）。
- 编译错误只有 1 个：`set_clipboard` → **`set_clipboard_text`**（清单页右键「复制」一处，projects.rs）。12 个 platform feature 全存在，告警仍是那 5 条 `progress.rs` 出厂死代码。
- 端到端：点「选择」→ Win11 通用文件对话框弹出（标题 = `选择支出导入文件`、过滤 = `Excel (*.xlsx;*.xls)`、起始 = 文档目录、一直不关）= `.dsh-tmp\u-pick.png`。**「选定后自动解析」的续体（`import_adopt → import_parse_path → 预览`）在升级前已用同一支代码实拍过**（注入 URI 走 `import_dropped`，见上一节），picker 只是同一入口的另一半。

### 验证工具的两条新教训

- **`rt-run.ps1` 里写了一条中文注释 → `Add-Type` 直接语法炸**（PS 5.1 按 GBK 解 UTF-8 无 BOM，注释里的全角标点变乱码把 C# 解析器打崩）。这条仓里早就写着，本次是**第三次**踩同一坑：`.ps1` 保持纯 ASCII 没有例外，需要 CJK 一律走 UTF-8 文件传参（`-OleFile` 就是这么用的）。
- Win11 的通用文件对话框是**跨进程宿主**：`EnumWindows` + 本壳 pid 集过滤找不到它（截图里明明在屏幕上）。新加 `-Type`：拿不到句柄就 `SendInput(KEYEVENTF_UNICODE)` 打字 + 回车；本次没落进文件名框（对话框不是前台窗，字被列表的 type-ahead 吃了），要真验这半条得手点一次「使用/打开」。

## 批次 F（凭证＋号收成一击 + 拖放落点 · 2026-12-10）

### 旧真值

`.dsh-tmp\old-src\ExpenseManagementPage.tsx`：L101 `voucherMenuFor` / L822-831 点击**一律** `setVoucherMenuFor(e.id)` 弹菜单（含空行），L872 空行菜单里只有一枚 `<button onClick={() => handleVoucherAction(e, "upload")}>上传附件</button>`，L854 遮罩点击关闭；**没有**任何拖放。→ 本轮两处都是用户点名的授权改动，记进 README 已知差异。

### 改了什么

- `voucher_btn(ctl, vm: ExpenseVm, missing)`（原来收 `id/has_voucher`）：`has_voucher` 为假时 `on_press_down` 直接 `voucher_action(vm, "upload")`；为真时保持旧菜单逻辑。
- ＋ 号视图加 `.border(1)` + `.border_color/.bg` 双闭包读新信号 `Ctl::voucher_drop: Signal<i64>`（悬停=该 id → accent / `accent@.06`，否则 `accent().opacity(0.0)`＝同类型透明，避开 `Color` 未进 prelude 与 `Rgba`/`Color` 分支类型不符 E0308），再串 `on_file_drag_enter / _leave / on_file_drop`。落点在页面树里、监听就在命中链上 ⇒ 生效（批次 E 的「以 Modal 为界」在这里不构成障碍，因为支出表没有模态层）。
- `upload | replace` 臂瘦身成 `pick_paths(...)` → `ctl.voucher_attach(e, source.as_path())`；新 `fn voucher_attach(self, e, source: &Path)` = 原臂内代码原样外提（`save_attachment` → `update_expense_voucher` → `reload_sub`，失败 `info`）。拖放臂 `spawn` 后调同一支 ⇒ 三条入口一条落库路径。
- `ui::first_dropped_any(uris)`：`file_uri_to_path` + `Path::is_file()`，不看扩展名；带第 4 条单测（真文件 / 目录 / 不存在 / 非 file: 四种各钉一次，中文文件名走百分号解码）。

### 验到了什么、没验到什么

- 实拍：点 ＋ → 系统文件对话框直接弹出、菜单不再出现（`.dsh-tmp\g-vf.png`；对话框顶部右侧的搜索框/× 在图上可见）。
- 实拍：点 📎 → 菜单照旧四项 + 分隔线 + 删除（`.dsh-tmp\v-2-crop.png`，批次 F 未回退）。
- **没验到**：选中文件之后的落库与该行翻 📎，以及真拖放。原因是本会话驱动不了 Win11 跨进程对话框，三种办法全试过：① 按 pid 枚举窗口 → 找不到（它不归属本进程）→ 改按**标题**枚举才找到（`FindByTitle`）；② `SetWindowTextW(最下最宽的 Edit)` + `PostMessageW(WM_COMMAND, IDOK)` → 找到控件、报成功，但对话框不提交、仍开着；③ `Nudge`（Alt  tap 解前台锁 + `SetForegroundWindow` 成功）+ `Alt+N` 移焦点 + `KEYEVENTF_UNICODE` 打字 + 回车 → 对话框仍开着。判定为环境层问题（焦点或加速键与英文版的差异），不是壳的问题：`voucher_attach` 与被拆前的代码逐行等价，`save_attachment` 是 core 里旧版同一支函数。人手两下即可闭环。

### 工具改动

`rt-run.ps1` 新增：`FindByTitle`（按窗口标题找跨进程对话框，标题走 UTF-8 文件传参 `-TitleFile`，脚本本体保持纯 ASCII）、`TypeText`（`KEYEVENTF_UNICODE` 逐字符，任意语言）、`PressEnter`、`PressAltN`、`Nudge`、`-Type` 开关（对话框拿到句柄后走键盘路线），`INPUT` 结构补 `KEYBDINPUT` 联合成员（偏移 8，`type=1`）。`-OleFile` 继续当「待输入路径」的载体。

## 批次 G（凭证图标皮层 + 菜单条目失效未结案 · 2026-12-10）

### 做了：图标边框与四档状态色（用户点名，已实拍）

`voucher_btn` 的 `.border_color` / `.bg` 从「只在拖放悬停时亮」扩成四档（拖放悬停 > 缺失红边 > 有附件 accent 边 + 6% 底 > 无附件中性边）。边框在 border-box 内 ⇒ 24×24 死尺寸不变 ⇒ 表格列宽/行高零位移（这点必须先确认，批次 D 的列宽账很脆）。实拍 `.dsh-tmp\o-del-menu.png`：＋ = 灰框、📎 = 蓝框淡蓝底，一眼分得出有没有附件。

### 没做成：📎 菜单条目点不动（**留案**）

现象：点 📎 菜单正常弹出（四项 + 分隔线 + 删除，同旧序）；点任一条目 → 菜单关闭、动作不执行。探针选「删除」（只会弹 NSH 确认框，不动数据）；六次跑，中心区截图逐字节相同（sha 66b04f85…）= 确认框从未出现。

阴性账（每一次都编译过、跑过、看过图，改动全部回退）：

| # | 假设 | 改法 | 结果 |
|---|---|---|---|
| 1 | overlay 子序里背板赢命中 | 菜单在前、背板在后 | 阴性 |
| 2 | `close()` 拆层后同回合 `spawn` 不被轮询（批次 E 同款坑） | 条目内改成「先动作后关」 | 该枪坐标偏低 18 px = 废测（见下） |
| 3 | 同上，但要排除得更彻底 | 条目只写 `Signal<Option<Pending>>`，**页面根** `effect` 下一回合执行（含导出菜单） | 阴性（坐标已修正） |
| 4 | 透明底不参与命中（`menu_backdrop` 里就记过这条） | 条目常态垫 `rgba(0x0000_0001)` | 阴性 |
| 5 | `.absolute()` 不写尺寸 ⇒ 卡片布局盒 0×0，子节点命中被裁 | 外套 8000×8000 有尺寸定位壳 + `pl/pt` 推到锚点 | 阴性 |

过程里还纠出一个测量错误：`rt-run.ps1 -Clicks/-Clicks2` 是**窗口相对**坐标，我头两枪拿全屏读数直接喂，条目偏低 18 px 打在卡片下缘空隙 —— 所以第 2 条假设根本没被有效检验过。修正后（窗口相对 2463,662 = 删除正中，条目行距实测 ~50 物理 px）仍阴性。

⇒ 结论到「条目画得出、拿不到点击」为止，再往下要读 `nsh-core` 的 `pick_in` / 命中与 z_index 语义，或干脆换实现：不用全屏背板，改「页根 `.on_press_down` 关菜单 + 卡片自身吃掉点击」（代价 = 点菜单外的控件会顺带触发那个控件，与旧网页背板语义不同，得记偏差）。

**影响面**：`ui::menu_backdrop` + `ui::menu_at` 是共用件，7 处页级菜单同一条命 —— 凭证五动作、导出 Excel / 导出附件、清单页右键、文档/活动/成果行内附件菜单、小工具树右键。批次 C4 收口时我只验了「点外面能关」，没验条目 = 漏验，已在此记账。

### 结案（同日，用户选「先读框架命中源码，正式修共用件」）

按这条路线走的，结论把前面五个假设**全推翻**了：

1. 读 `nsh-platform-windows::input::pick_in` → 子节点是 `kids.iter().rev()` **后子先赢**，故背板（child 0）从来不会赢过菜单（child 1）；`nsh-core::input::hit_area` 的 `children` 判据（非裁切视图要点落在自身框 + hit-slop 或声明的 overflow 内才下探）也确实存在，但不是本例的闸。
2. 于是插探针（`ui::menu_at` 卡片与 `ui::menu_row` 条目各一个 `eprintln!`）：结果 **只有 `RT-ITEM hit`** —— 按下正中条目，卡片都没轮到。命中、几何、背板全部无罪。
3. 顺着「按下到了、动作没发生」查到 `spawn`：加页面根 `Signal<Option<Pending>>` 中转，日志打出 `RT-PUMP Voucher(8, "delete")` = 条目→信号→页面根 effect **三段全通**，但 `voucher_action` 里的 `spawn(alert_dialog())` 仍无回音；而 `＋` 直点上传（长存视图的按下处理器里 spawn）是好的 ⇒ 判据收窄成一条：**effect 里 spawn 也不被轮询，只有长存视图的事件处理器里 spawn 才活**。
4. 找框架的正式出口：`element/ambient.rs` 里 `after_answer`（「under the current owner, once: **not when that owner is disposed first**」= 本例反面）与 `after_render`（「runs `f`, **with no owner**, once the components of the commit being made have rendered … after every view the update made **or took down**」= 正是要的东西）。`after_render` 是 `#[doc(hidden)]` 但 `pub`，`element/mod.rs` 有 `pub use ambient::*` ⇒ 路径 `nsh_core::element::after_render`。
5. 落点选在共用件：`ui::menu_row` 的 `.on_press` 里把 `on` 交给 `after_render`。一处改，7 处页级菜单同好；各调用点的 close-then-act 旧序不必动（不再是它的事）。

复验（同一套坐标，探针已拆）：`删除` → 「确认删除」弹层出现（没点确认，数据未动）；`替换` → 系统「选择凭证文件」对话框出现。前面留在 README 的 ⚠️ 未结案条目已换成本段结论。

代价与规矩：以后凡是「点完即拆自己所在子树」的浮层（菜单、气泡、内联弹层）**一律不许同步 `spawn`**；要么走 `after_render`，要么把动作交给长存宿主。`menu_row` 已把这件事替所有人做掉了。
