//! 共享 UI 积木：卡片、页头、按钮、徽章、表单行、空状态。
//!
//! NSH 的基础组件是无样式皮层，样式在本模块统一——改一处全站生效。

use std::rc::Rc;

use chrono::NaiveDate;
use nsh_base::{
    alert_dialog, button, date_picker, dialog, theme, tooltip, DatePickerValue, DateTime,
    PickedDate, TooltipElement,
};
use nsh_core::prelude::*;
use nsh_core::LineHeight;
/// 浮层（select 弹层 / tooltip 气泡）的统一 class。
///
/// ⚠️ 纯 Rust 组件模式下 NSH 的浮层**没有任何默认底色**：不给 class 就是透明的，
/// 会和下面的表格叠在一起（实测：经费页项目下拉、侧栏折叠提示）。
/// class 字符串由 nsh-core 的 tailwind 子集解析（`bg-popover` 等取 theme token）；
/// 所有 `select()` 一律串上 `.popup_class(crate::ui::POPUP_CLASS)`。
///
/// 全站以**项目文档页**的下拉为准（用户 2026-12-03 指示「下拉选框各个界面不一致，都按项目文档页那样来」）：
/// `rounded-lg` + `border-border`（不是裸 `border`，裸的会渲染成黑框）+ `p-1` 内衬 + `shadow-md`。
/// 光有 popup_class 还不够一致 —— 行内衬/字号/圆角/悬停底色在 `ITEM_CLASS` + `sel_item()`，
/// 三者必须成对出现，缺 item_class 的下拉就是「挤成一坨、字大、无悬停高亮」那副样子。
pub const POPUP_CLASS: &str =
    "max-h-80 rounded-lg border border-border bg-popover p-1 text-popover-foreground shadow-md";

/// select 弹层每一行的 class（`focus:`=悬停/键盘高亮）。
///
/// 批次 L 撤掉尾部的 `selected:font-medium`：选中项加粗 500 而其余 400，在用户眼里就是「选中态那一行字更粗更大」，
/// 与本轮「下拉选项字号要与选中状态时字号一致」正面冲突；选中位置仍由 `sel_item` 的行底高亮 + 顺序表达。
pub const ITEM_CLASS: &str = "rounded-md px-2 py-1.5 text-sm focus:bg-accent";

/// 日期弹层 class。**不套用 POPUP_CLASS**：`max-h-80`(320px) 会把约 340px 的月历截掉一角，
/// `p-1` 又和日历自带的内衬叠成双份留白。
pub const DATE_POPUP_CLASS: &str =
    "rounded-lg border border-border bg-popover text-popover-foreground shadow-md";

/// select 条目自绘（全站唯一实现，配 `ITEM_CLASS` 用）：单行 **`FS_FIELD`(12)** 文本、左右 8px、上下 6px。
///
/// 字号批次 L 由 13 降到 12 = 与触发框里当前值的字号对齐（用户点名「下拉选项字号要与选中状态时字号一致」；
/// 差 1px 就“看着不一样”，同 `FS_BTN` 那条教训）。
/// 不给 `render_item` 时默认行按 `item_style` 的字号画（比参考页大一号），所以每一处都要给。
pub fn sel_item(item: &nsh_base::SelectEntry) -> View {
    view()
        .flex_row()
        .items_center()
        .px_2()
        .py(px(6.0))
        .child(text(item.title.clone()).text_size(px(FS_FIELD)))
}

/// 不透明气泡提示：`tooltip()` 本体就是气泡（无默认皮），这里统一补上
/// popover 底 / 前景 / 1px 边框 / 6px 圆角 / 内衬，调用方只给内容。
pub fn tip(content: impl IntoElement) -> TooltipElement {
    tooltip().child(
        view()
            .bg(move || theme().popover)
            .text_color(move || theme().popover_foreground)
            .border_b(px(1.0))
            .border_color(move || theme().border)
            .rounded(px(6.0))
            .px_2()
            .py_1()
            .child(content),
    )
}

/// 解析 `YYYY-MM-DD`（容错 `/`），失败 None。
pub fn parse_ymd(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim().replace('/', "-").as_str(), "%Y-%m-%d").ok()
}

/// 弹层日历的中文星期名（`first_day_of_week` 默认 0=周日，与旧页 date.js 同）。
const WEEKDAYS_ZH: [&str; 7] = ["日", "一", "二", "三", "四", "五", "六"];

/// 日历弹层皮 class 串（`Calendar` 完全无自身样式，分部 class 给齐才成月历）。
///
/// 日历本体定宽 280；行=星期头+5 周（weekdays 行+5 周=6 行，flex-1 均分）；
/// 格=7 列 flex-1（≈40px）+ h-9；`selected:`=primary 底白字，`data-outside:`（上下月
/// 尾巴）40% 透明。类名用连字符（`flex-1`/`gap-2`，nsh tailwind 子集语法）。
const CAL_ROW: &str = "flex-1";
const CAL_ITEM: &str = "flex-1 h-9 justify-center items-center rounded-md selected:bg-primary selected:text-primary-foreground data-outside:opacity-40 disabled:opacity-40";

/// 日期输入：日历弹层（nsh_base DatePicker），取代旧 `<input type="date">`。
///
/// 受控：`get`/`set` 走 `YYYY-MM-DD` 字符串（与旧页 input 值同格式，core 层零改动）；
/// 空串=未选（占位灰字）。`width < 0` → `w_full`（跟随父格，表单用）；
/// 弹层串上 POPUP_CLASS + 全套日历皮（纯 Rust 模式浮层/日历**都没有默认样式**）。
/// `on_set` 在每次选/清后回调（设置页筛选即时重查用，无则传 `||{}`）。
pub fn date_field(
    get: impl Fn() -> String + Clone + 'static,
    set: impl Fn(String) + Clone + 'static,
    placeholder: &'static str,
    height: f32,
    width: f32,
    on_set: impl Fn() + 'static,
) -> AnyElement {
    use nsh_base::{CalendarEntry, CalendarItemKind};
    let dp = date_picker()
        .value({
            let get = get.clone();
            move || {
                match parse_ymd(&get()) {
                    Some(d) => DatePickerValue::Controlled(DateTime::from(d)),
                    None => DatePickerValue::Controlled(DateTime::default()),
                }
            }
        })
        .date_format(Some(SharedString::from("%Y-%m-%d")))
        .popup_class(DATE_POPUP_CLASS)
        .cleanable(true)
        // —— 日历皮：Calendar 无默认样式，分部 class + 中文 render_item 给齐 —— //
        .content_class(Some(SharedString::from("gap-2")))
        .calendar_class(Some(SharedString::from("flex-col w-[20rem] gap-1")))
        .header_class(Some(SharedString::from("h-9 px-2 items-center")))
        .body_class(Some(SharedString::from("gap-2")))
        .month_class(Some(SharedString::from("flex-col flex-1")))
        .row_class(Some(SharedString::from(CAL_ROW)))
        .item_class(Some(SharedString::from(CAL_ITEM)))
        .render_item(|e: &CalendarEntry| {
            let label: SharedString = match e.kind {
                CalendarItemKind::Previous => "‹".into(),
                CalendarItemKind::Next => "›".into(),
                CalendarItemKind::Weekday => WEEKDAYS_ZH[e.value as usize & 7].into(),
                CalendarItemKind::MonthToggle => format!("{}年{}月", e.year, e.month).into(),
                CalendarItemKind::YearToggle => "".into(),
                CalendarItemKind::Month => format!("{}月", e.value).into(),
                CalendarItemKind::Year => e.value.to_string().into(),
                CalendarItemKind::Day => e.value.to_string().into(),
            };
            view().child(text(label)).into_element()
        });
    dp.trigger(
        field_box(height)
            .flex_shrink_0()
            .when(width >= 0.0, |v| v.w(px(width)))
            .when(width < 0.0, |v| v.w_full().min_w(px(0.0)))
            .child(
                text({
                    let get = get.clone();
                    move || {
                        let s = get();
                        if s.is_empty() {
                            placeholder.to_string()
                        } else {
                            s
                        }
                    }
                })
                .text_size(px(crate::ui::FS_FIELD))
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_color({
                    let get = get.clone();
                    move || {
                        if get().is_empty() {
                            theme().muted_foreground
                        } else {
                            theme().foreground
                        }
                    }
                }),
            )
            .child(
                text("▾")
                    .text_size(px(11.0))
                    .text_color(move || theme().muted_foreground),
            ),
    )
    .on_change(move |p: &PickedDate| {
        let s = match p.value.start() {
            Some(dt) => dt.format("%Y-%m-%d").to_string(),
            None => String::new(),
        };
        set(s);
        on_set();
    })
    .into_element()
}

/// [`date_field`] 的 Signal 简形（28 高、定宽，筛选行用）。
pub fn date_input(sig: Signal<String>, placeholder: &'static str, width: f32) -> AnyElement {
    date_field(
        move || sig.get(),
        move |v| sig.set(v),
        placeholder,
        28.0,
        width,
        || {},
    )
}


// ───────────────────────── 强调色 / 状态色（全站唯一 · 旧 CSS 令牌直取） ─────────────────────────
//
// ⚠️ 根因备忘：`native/nsh.json` 没有 `theme` 段 → 用 NSH 出厂皮（shadcn **neutral**）：
// `accent()` = oklch(0.205 0 0) ≈ **近黑**、`theme().accent` ≈ **近白灰**、
// `theme().input` ≈ 中灰。旧页所有「强调」都是 Fluent 蓝 `--accent:#0078d4`，
// 所以凡是要表达「选中 / 强调 / 可点」的地方一律用下面的常量，**不要**再写 `accent()`；
// 要表达「hover 浅灰」的不要再写 `theme().accent`。
// （日期格 `selected:bg-primary`、下拉行 `focus:bg-accent` 这类 class 里的 token 由
//  `DATE_POPUP_CLASS` / `ITEM_CLASS` 自己声明，若要跟蓝走需改成显式色，见 NOTES。）

/// 旧 `--accent`（浅 `#0078d4` / 深 `#4cc2ff`）：勾选块、单选点、选中条、排序列、焦点描边。
pub fn accent() -> AdaptiveColor {
    adaptive(0x0078_D4, 0x4C_C2FF)
}

/// 强调底上的字色（旧页蓝底配白字；深色主题下蓝变亮，字改深）。
pub fn accent_foreground() -> AdaptiveColor {
    adaptive(0xFF_FF_FF, 0x0A_0A_0A)
}

/// 行 / 条目 / 按钮 hover 底（旧 `--hover:rgba(0,0,0,.03)` 压在白卡上 ≈ `#f7f7f7`）。
pub fn hover_bg() -> AdaptiveColor {
    adaptive(0xF7_F7_F7, 0x2A_2A_2A)
}

/// 选中行底（旧 `--row-selected-bg`）。**hover 不得覆盖选中**：行皮里选中分支要排在 hover 前/后都用它。
pub fn row_selected() -> AdaptiveColor {
    adaptive(0xCF_E3_F5, 0x1D_3A_55)
}

/// 选中行的淡蓝底（旧 `.data-table tr.selected-row{background:var(--selected)}`：浅 rgba(0,120,212,.10)）。
/// ⚠️ 与 `row_selected()`（旧 `--row-selected-bg` #cfe3f5 实色 + 左 3px 条，预算树 / 预算编制用）是**两个档**，别合并。
/// 深色档旧值是 rgba(76,194,255,.16)；`.opacity()` 是乘算，拿不到分档透明度 → 深浅都取 .10（差 0.06，肉眼一档内）。
pub fn selected_tint() -> AdaptiveColor {
    accent().opacity(0.1)
}

/// 预算树折叠箭头 hover 底（旧 `.tree-toggle:hover{background:rgba(26,115,232,.1)}` —— 注意这是**另一支蓝** #1a73e8，
/// 不是 `--accent` #0078d4；深浅同值）。
pub fn tree_toggle_hover() -> AdaptiveColor {
    adaptive(0x1A_73E8, 0x1A_73E8).opacity(0.1)
}

/// 页面/筛选条底色（旧 `--bg`：浅 #f5f5f5 / 深 #1f2123）。⚠️ 不是 `theme().background`（NSH neutral 是白），
/// 也不是 `theme().muted.opacity(x)`（此前 4 页各调一档，全是自创）。
pub fn page_bg() -> AdaptiveColor {
    adaptive(0xF5_F5F5, 0x1F_2123)
}

/// 筛选条内控件高度（旧条内 input/select **没写 height**，UA 字号 13.33 + padding 4·6 + 边框 ≈ 自然高 27–28
/// → 全站钉 28；此前 28/30/32 三档混用，30/32 是表单档/自创档被抄进了筛选条）。
pub const FILTER_FIELD_H: f32 = 28.0;

/// 筛选条容器（旧 `.expense-filter` 全站唯一一套：`--bg` 底 / gap 6 / padding 8·12 / 1px --border / radius 8 / 可换行）。
/// 条内控件 = `FILTER_FIELD_H` 高、圆角随全站控件 4；条内按钮 = `Kind::Filter`（旧 `4px 10px`，`.filter-actions` 区 `4px 12px`）。
pub fn filter_bar() -> View {
    view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(6.0))
        .px(px(12.0))
        .py(px(8.0))
        .flex_shrink_0()
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || page_bg())
}

/// 表头底（旧 `--header-bg`）。
pub fn head_bg() -> AdaptiveColor {
    adaptive(0xEE_EEEE, 0x2E_30_33)
}

/// 表单内信息条底（旧 `.form-info{background:#f0f6ff}`；旧值只有浅色档，深色按 `--selected` 同族近似）。
pub fn info_bg() -> AdaptiveColor {
    adaptive(0xF0_F6_FF, 0x1D_3A_50)
}

/// 禁用态透明度（旧 `button:disabled{opacity:.5}`）。⚠️ `.disabled(f)` 只挡点击不给视觉，必须自己配 `.opacity(DISABLED_OPACITY)`。
pub const DISABLED_OPACITY: f32 = 0.5;
/// 按下态透明度（全站按钮皮统一 `.active(|s| s.opacity(PRESS_OPACITY))`）。
pub const PRESS_OPACITY: f32 = 0.85;
/// 输入类字号（旧 `--font-size` = 12px，与按钮 `FS_BTN` 同大小；表内单元格字号另说）。
pub const FS_FIELD: f32 = 12.0;

/// 内容区卡片：card 底、1px 边框、theme 圆角。
pub fn card() -> View {
    view()
        .bg(move || theme().card)
        .text_color(move || theme().card_foreground)
        .rounded(move || theme().radius)
        .border_b(px(1.0))
        .border_color(move || theme().border)
}

/// 页面标题行：左侧标题+副题，右侧动作区。
pub fn page_header(title: &'static str, subtitle: &'static str) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(text(title).text_size(px(20.0)).font_weight(FontWeight::SEMIBOLD))
        .child(
            text(subtitle)
                .text_size(px(13.0))
                .text_color(move || theme().muted_foreground),
        )
}

// ─────────────── 批次 K/L · 工具条（副题）与下拉盒（全站唯一皮） ───────────────
//
// 批次 K（用户 2026-12-11 带四张截图点名「这些页面的副标题+下拉选框的样式不一致，统一起来」）。现场清点：
// 工具条标题有 16 / 18 两档；副题有 12px 正文色（成果）、13.5px 次级色（文档）、13.5px 正文色（进度）
// 三种；下拉盒更散——`fund` / `outcomes` / `progress` / `activity` / `documents`×2 / `projects` /
// `settings` 共 7 份私有实现，差别落在 **内衬 px_2|px_3、高 28|30|32、边框 `theme().border`|`theme().input`、
// 有无 hover、有无 truncate、定宽用 `w` 还是 `min_w`、有没有 `flex_shrink_0`** —— 每处「差一点」，
// 拼到截图上就是「不一样」。当时取值以**学术活动页**为基准（沿用 2026-12-03 按钮那轮的裁定「各页面都按学术
// 活动页的来」），并把「页面标题永远最左」定成版式。
//
// 批次 L（同日，用户拿进度页那一行点名「都按这个来，不要副标题了，只写“选择项目：”；下拉框加宽一些，下拉选项
// 字号要与选中状态时字号一致」）——**这一轮把批次 K 的「标题最左」裁定整体推翻**，理由现场可见：壳层顶部已经有
// 一条页面大标题（`lib.rs` 页头 = 侧栏项名），页内再来一枚 16px 粗体 = 同一句话讲两遍（经费页「项目经费」+
// 「经费预算」、文档页「项目文档」+「文档管理」+「项目文档 -」三连）。于是：
// * **工具条不放页面标题**（`page_title()` 公共件撤下，别再加回来）；四页项目下拉的副题一律「选择项目：」；
//   学术活动 / 预算编制两页的粗体页名同样撤下；小工具页那枚「间接经费计算器 / 树形列表工具」= 子工具真名，
//   不是与页头重复的页名，保留；
// * 下拉加宽：`TOOLBAR_SELECT_W` 280 → **360**（12px 字约容 26 个汉字，实测库内两条 20 字长名不再截断）；
// * 弹层条目字号 = 框内当前值字号：`sel_item` 13 → `FS_FIELD`(12)，并撤 `ITEM_CLASS` 的
//   `selected:font-medium`（选中项加粗就是「选项比选中态大一号」那个观感的来源）。
//
// 下拉盒本体不变（`field_box` + `sel_trigger`：`px_3` + radius 4 + 1px `theme().border` + focus 描 accent
// + `field_bg()` 底 + hover 换 `hover_bg()` + 当前值 `truncate`），高度仍 `FILTER_FIELD_H`(28)。
//
// ⚠️ `progress`（任务进度）页的工具条本来就是「副题 + 下拉」，正好就是这一轮的基准行。

/// 工具条项目下拉的统一宽度（逻辑像素；批次 L 由 280 加宽到 360）。
pub const TOOLBAR_SELECT_W: f32 = 360.0;

/// 工具条容器（旧 `.expense-toolbar` / `.fund-toolbar` / `.list-toolbar` 全站收成一档）：
/// 横排、垂直居中、可换行、gap 8、不让位。右侧动作组前插 `view().flex_1()` 当弹簧。
pub fn toolbar() -> View {
    view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap_2()
        .flex_shrink_0()
}

/// 工具条副题（下拉左侧的「X：」）：13px / 次级色 / 不让位。
///
/// 批次 L 起项目下拉一律写「选择项目：」（页名归壳层页头，不在此重复）。
pub fn toolbar_label(label: impl IntoReactive<SharedString> + 'static) -> impl IntoElement {
    text(label)
        .text_size(px(13.0))
        .flex_shrink_0()
        .text_color(move || ink_secondary())
}

/// **输入类控件盒（全站唯一外壳）**：下拉触发框与日期触发框共用同一副皮。
///
/// 定高 `height` + 内衬 `px_3` + 圆角 `FIELD_RADIUS`(4，与按钮同弧) + 1px `theme().border`
/// + focus 描 accent + `field_bg()` 底 + hover 换 `hover_bg()` + `gap_2`（文本与 ▾ 分居两端）。
/// 宽度这里不给：定宽还是撑满由调用方二选一。
pub fn field_box(height: f32) -> View {
    view()
        .h(px(height))
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .rounded(px(FIELD_RADIUS))
        .border(px(1.0))
        .border_color(move || theme().border)
        .focus(|s| s.border_color(accent()))
        .cursor_pointer()
        .bg(field_bg())
        .hover(|s| s.bg(move || hover_bg()))
}

/// select 自绘触发器（NSH select 默认触发器不显示当前值 → 全站一律自绘）：`field_box` + 当前值 + ▾。
///
/// `width = Some(w)` → 定宽 `w` 且 `flex_shrink_0`；`None` → 撑满父行（`flex_1` + `min_w 0`）。
/// 当前值一律 `truncate`（中文项目名可 20+ 字，不截断会把整条工具条撑破）。
pub fn sel_trigger(
    label: impl IntoReactive<SharedString> + Clone + 'static,
    width: Option<f32>,
    height: f32,
) -> View {
    let v = field_box(height);
    let v = match width {
        Some(w) => v.w(px(w)).flex_shrink_0(),
        None => v.flex_1().min_w(px(0.0)),
    };
    v.child(
        text(label)
            .text_size(px(FS_FIELD))
            .flex_1()
            .min_w(px(0.0))
            .truncate()
            .text_color(move || theme().foreground),
    )
    .child(
        text("▾")
            .text_size(px(11.0))
            .text_color(move || theme().muted_foreground),
    )
}

// ───────────────────────── 按钮（全站唯一皮 · 基准＝学术活动页） ─────────────────────────
//
// 用户 2026-12-03 指示「各页面按钮的体验也不一致，都按学术活动页的来」。基准规格取自旧页
// `button{padding:6px 14px;border-radius:4px;font-size:12px}`，活动页那套皮就是它的忠实复刻：
// 固定高 30（Filter 26 / File 28）+ `flex_row + items_center + justify_center`（定高必垂直居中）
// + `cursor_pointer` + hover 换底 + active `opacity .85` + disabled 半透。
//
// ⚠️ 三条踩过的坑：
// 1. `.disabled(f)` **只挡点击，不给视觉**（`nsh_core\element\builder.rs:2478`），要自己补
//    `.opacity()`，否则禁用态和可用态长得一样（活动页原来就缺这条，本轮一起补上，各页同权）；
// 2. 圆角一律 `px(FIELD_RADIUS)`（＝4），**不要用 `theme().radius`**（那是 8，会变成另一副样子）；
// 3. 字号一律 `FS_BTN`(12)，不要用 13/13.5——差 1px 就“看着不一样”。

/// 按钮语气（全站唯一枚举）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 旧 `button` 默认（卡底 + 描边，hover `--accent` 底）
    Normal,
    /// 旧 `.primary-btn`：`#0078d4` 底白字，hover `#005a9e`（深色主题 `#4cc2ff`）
    Primary,
    /// 旧 `.danger-btn`：`#d13438` 底白字，hover `#a4262c`
    Danger,
    /// 旧 `.expense-filter button`：灰底、26 高、10 内衬（筛选条用）
    Filter,
    /// 旧 `.file-select-btn`：描边、28 高、hover 不变底
    File,
}

/// 危险色（浅/深同值）。
pub const DANGER_BG: u32 = 0xD134_38;
/// 危险色 hover。
pub const DANGER_HOVER: u32 = 0xA426_2C;
/// 按钮字号（旧页 12px）。
pub const FS_BTN: f32 = 12.0;

/// **控件圆角（全站唯一值）＝ 4**。
///
/// 用户 2026-12-04 指示「各页面这些框的圆角弧度与新增、编辑、删除这些按钮的弧度一致起来」。
/// 旧页 CSS 里所有可交互控件本来就同一弧度：`button{border-radius:4px}`、
/// `.form-group input{…4px}`、`.project-selector{…4px}`、`.file-select-btn{…4px}`、
/// `.form-error{…4px}`、`.context-menu-item{…4px}`、`.tl-multi-input{…4px}`。
/// （旧 `.expense-filter select/input/button` 写的是 `var(--radius)`=8，属旧页自相矛盾，按本轮指示一并取 4。）
/// 于是：输入框 / 下拉触发框 / 日期触发框 / 弹窗与右键菜单里的按钮全部 `px(FIELD_RADIUS)`；
/// **面板类容器不动**（卡片、弹窗外壳、菜单外壳、表格外框仍是 `theme().radius`=8，
/// 对应旧 `.card` / `.dialog-container` / `.context-menu` / `.table-frame`）。
pub const FIELD_RADIUS: f32 = 4.0;

/// **控件底（全站唯一）**：输入框 / 下拉触发框 / 日期触发框 / 多行框的填充色。
///
/// 用户 2026-12-04 指示「有些框的底色是灰的，有的是白的，有点又是透明的，给他们统一起来」。
/// 旧页 CSS 把这些框一律钉成 `--surface`（浅 `#ffffff` / 深 `#2c2e31`）：
/// `.form-group input{background-color:var(--surface)}`、`.project-selector{…}`、
/// `.file-select-btn{…}`；`.expense-filter` 里的 select/input 与行内格（`.bt-input`/`.tl-input`）
/// 没写底色 = 透明，露出它所在容器的灰底，所以旧页本身也是三种观感。全站取 `--surface`。
pub fn field_bg() -> AdaptiveColor {
    adaptive(0xFF_FF_FF, 0x2C_2E_31)
}

/// **只读 / 禁用控件底**：旧 `input.disabled-input{background-color:var(--header-bg)}`
/// 与 `.export-spin:disabled{background-color:var(--hover)}`（浅 `#eeeeee` / 深 `#2e3033`）。
/// 只读框仍可点选复制，只是灰一档 —— 这是旧页本来的区分，别拿它当「不统一」。
pub fn field_bg_readonly() -> AdaptiveColor {
    adaptive(0xEE_EEEE, 0x2E_30_33)
}

/// 浅/深主题成对色（旧 CSS 硬编码色在深色主题下按文末 dark 变量近似）。
pub fn adaptive(light: u32, dark: u32) -> AdaptiveColor {
    AdaptiveColor::rgb(light, dark)
}

/// 通用按钮：`label`/`disabled` 都是闭包（受控），`on` 是点击动作。
pub fn btn<L, D, F>(label: L, kind: Kind, disabled: D, on: F) -> AnyElement
where
    L: Fn() -> SharedString + 'static,
    D: Fn() -> bool + 'static,
    F: Fn() + 'static,
{
    let (h, padx) = match kind {
        Kind::Filter => (26.0, 10.0),
        Kind::File => (28.0, 12.0),
        _ => (30.0, 14.0),
    };
    // `disabled` 要用两处（挡点击 + 半透视觉），装进 Rc 免得给调用方强加 Clone 约束
    let dis: Rc<dyn Fn() -> bool> = Rc::new(disabled);
    button()
        .h(px(h))
        .px(px(padx))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(FIELD_RADIUS))
        .flex_shrink_0()
        .disabled({
            let dis = dis.clone();
            move || dis()
        })
        .opacity(move || if dis() { DISABLED_OPACITY } else { 1.0_f32 })
        .cursor_pointer()
        .bg(move || match kind {
            Kind::Primary => accent(),
            Kind::Danger => adaptive(DANGER_BG, DANGER_BG),
            Kind::Filter => adaptive(0xF5F5F5, 0x1F2123),
            Kind::Normal | Kind::File => theme().card,
        })
        .border(px(1.0))
        .border_color(move || match kind {
            Kind::Primary => accent(),
            Kind::Danger => adaptive(DANGER_BG, DANGER_BG),
            _ => theme().border,
        })
        .hover(|s| {
            s.bg(move || match kind {
                Kind::Primary => adaptive(0x005A_9E, 0x4C_C2FF),
                Kind::Danger => adaptive(DANGER_HOVER, DANGER_HOVER),
                Kind::File => theme().card,
                _ => hover_bg(),
            })
        })
        .active(|s| s.opacity(PRESS_OPACITY))
        .on_press(move || on())
        .child(
            text(label)
                .text_size(px(FS_BTN))
                .text_color(move || match kind {
                    Kind::Primary | Kind::Danger => AdaptiveColor::rgb(0xFF_FF_FF, 0xFF_FF_FF),
                    _ => theme().foreground,
                }),
        )
        .into_element()
}

/// 固定文案按钮（绝大多数工具栏/弹窗底按钮用这个）。
pub fn btn_str(
    label: &'static str,
    kind: Kind,
    disabled: impl Fn() -> bool + 'static,
    on: impl Fn() + 'static,
) -> AnyElement {
    btn(move || SharedString::from(label), kind, disabled, on)
}

/// 方形图标按钮（`size` 见方、字形居中、带 tooltip）：表格里「附件/凭据」这类小按钮的统一皮，
/// 与 `btn` 同一套 hover/active/disabled 语义（圆角 4、描边、hover `--accent`）。
pub fn icon_btn(
    size: f32,
    glyph: &'static str,
    title: &'static str,
    active: impl Fn() -> bool + 'static,
    disabled: impl Fn() -> bool + 'static,
    on: impl Fn() + 'static,
) -> AnyElement {
    let act: Rc<dyn Fn() -> bool> = Rc::new(active);
    let dis: Rc<dyn Fn() -> bool> = Rc::new(disabled);
    let border = {
        let act = act.clone();
        move || {
            if act() {
                accent().opacity(0.4)
            } else {
                theme().border
            }
        }
    };
    view()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(FIELD_RADIUS))
        .tooltip(tip(text(title.to_string()).text_size(px(12.0))))
        .cursor_pointer()
        .border(px(1.0))
        .border_color(border)
        // 批次 I（用户点名统一）：图标按钮与凭证按钮同皮 —— 常态无底色。
        .bg(move || accent().opacity(0.0))
        .opacity({
            let dis = dis.clone();
            move || if dis() { 0.5_f32 } else { 1.0_f32 }
        })
        .hover(|s| {
            s.border_color(accent()).bg(move || accent().opacity(0.08))
        })
        .active(|s| s.opacity(PRESS_OPACITY))
        .on_press(move || {
            if !dis() {
                on();
            }
        })
        .child(
            text(SharedString::from(glyph.to_string()))
                .text_size(px(size * 0.58))
                .text_color({
                    let act = act.clone();
                    move || {
                        if act() {
                            accent()
                        } else {
                            theme().muted_foreground
                        }
                    }
                }),
        )
        .into_element()
}

/// 主按钮（旧名保留，转调唯一皮）。
pub fn primary_button(label: &'static str, on_press: impl Fn() + 'static) -> AnyElement {
    btn_str(label, Kind::Primary, || false, on_press)
}

/// 次级按钮（旧名保留，转调唯一皮；旧 `ghost`＝默认描边）。
pub fn ghost_button(label: &'static str, on_press: impl Fn() + 'static) -> AnyElement {
    btn_str(label, Kind::Normal, || false, on_press)
}

/// 危险按钮（旧名保留，转调唯一皮）。
pub fn danger_button(label: &'static str, on_press: impl Fn() + 'static) -> AnyElement {
    btn_str(label, Kind::Danger, || false, on_press)
}

/// 表单行：上标签下控件。
pub fn form_row(label: &'static str, field: impl IntoElement) -> View {
    view()
        .gap_1()
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(field)
}

/// 空状态占位。
pub fn empty_state(msg: &'static str) -> View {
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .py(px(40.0))
        .child(
            text(msg).text_size(px(FS_CELL)).text_color(ink_muted),
        )
}

// ───────────────────── 弹窗外壳 / 菜单 / 表单横幅（全站唯一实现 · 批次 B） ─────────────────────
//
// 全部数字取自旧 `fluent.css`：
//   `.dialog-overlay{background:rgba(0,0,0,.4)}`；`.dialog-container{background:var(--surface);
//    border-radius:8px;max-width:90%;max-height:90vh;box-shadow:0 4px 16px rgba(0,0,0,.12)}`（**没有 border**）；
//   `.dialog-header{padding:16px 20px;border-bottom:1px solid var(--border)}`、`h2{16px/600}`；
//   `.dialog-body{padding:20px;flex:1;overflow-y:auto}`（`.dialog-body-fixed-table` = 体不滚、滚在表体里）；
//   `.dialog-footer{padding:12px 20px;border-top:1px solid var(--border);display:flex;justify-content:flex-end;gap:8px}`；
//   `.close-btn{background:transparent;border:none;font-size:20px;padding:0 4px;cursor:pointer}`；
//   `.context-menu{min-width:120px;padding:4px;border-radius:8px;box-shadow:0 4px 16px}` +
//     `.context-menu-item{padding:6px 12px;font-size:12px;border-radius:4px}` +
//     `.voucher-menu{min-width:110px;padding:4px}` + `.voucher-menu button{padding:6px 10px;font-size:13px}` +
//     `.tl-menu{border-radius:6px}` + `.tl-menu button{padding:6px 10px}`(继承 12) +
//     `.voucher-menu-divider{height:1px;margin:4px 6px}`；
//   `.form-error{padding:8px 12px;background:#ffebee;border:1px solid #ef9a9a;border-radius:4px;font-size:12px;color:#c62828}`；
//   `.form-info{padding:8px 12px;background:#f0f6ff;border-radius:8px;font-size:12px}`。
// 弹层一律挂在**页面根**（不在表格的 `overflow_hidden()+scroll()` 里），否则被裁；层级用 `.z_index`。

/// 弹窗遮罩色（旧 `rgba(0,0,0,.4)`）。深色主题同一支（旧 CSS 也是同一值）。
pub fn dialog_mask() -> Rgba {
    rgba(0x0000_0066)
}

/// 弹窗里的 × 关闭键（旧 `.close-btn`：透明底、无边框、20px、`0 4px` 内衬、手型）。
/// 全站 7 个弹窗共用一支，之前是 6 种实现（24×24/22×22/26 方/仅 px_1…）。
pub fn close_x(on: impl Fn() + 'static) -> AnyElement {
    button()
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(4.0))
        .rounded(px(FIELD_RADIUS))
        .cursor_pointer()
        .text_color(move || theme().muted_foreground)
        .hover(|s| s.bg(move || hover_bg()))
        .active(|s| s.opacity(PRESS_OPACITY))
        .on_press(move || on())
        .child(
            text("×")
                .text_size(px(20.0))
                .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

/// 页脚两枚按钮（旧 `.dialog-footer`：右贴、gap 8、取消在左确定在右）。
pub fn footer_pair(
    cancel: &'static str,
    ok: &'static str,
    ok_kind: Kind,
    disabled: impl Fn() -> bool + Clone + 'static,
    on_cancel: impl Fn() + Clone + 'static,
    on_ok: impl Fn() + 'static,
) -> Vec<AnyElement> {
    vec![
        btn_str(cancel, Kind::Normal, {
            let d = disabled.clone();
            move || d()
        }, {
            let c = on_cancel.clone();
            move || c()
        }),
        btn_str(ok, ok_kind, {
            let d = disabled;
            move || d()
        }, on_ok),
    ]
}

/// 页脚多按钮通用容器内容（右贴那串的宽度自适应，`justify_end + gap_2` 由外壳负责）。
pub fn footer_btns(btns: Vec<AnyElement>) -> Vec<AnyElement> {
    btns
}

/// 弹窗外壳（三段式）。`body` 放进可滚的 `.dialog-body`；要「体不滚、滚在表体里」用 [`dialog_shell_fixed`]。
///
/// 调用方负责「开没开」：`when(open, move || dialog_shell(…))`；
/// ESC 与遮罩点击都走 `on_close`（旧页两种都能关，新壳 `dialog()` 自带 ESC）。
pub fn dialog_shell(
    title: impl IntoReactive<SharedString> + Clone + 'static,
    width: f32,
    on_close: impl Fn() + Clone + 'static,
    body: impl IntoElement,
    footer: Vec<AnyElement>,
) -> AnyElement {
    dialog_shell_impl(title, width, on_close, body, footer, false, None)
}

/// [`dialog_shell`] 的「整卡可接文件拖放」变体（批次 E）。
///
/// NSH 的文件拖放命中**以 Modal 为界**（`nsh-platform-windows::input::file_drop_target`
/// 从最内层视图往上找 `onFileDrop` 监听，撞见 `ViewKind::Modal` 即返回 None），所以原生
/// 弹窗打开期间，监听挂在弹窗外（页根、窗口）永远不会被选中，OLE 只能回
/// `DROPEFFECT_NONE` = 拖动时那个🚫光标。要整个弹窗当落点，就得把监听挂到卡片本身：
/// 标题栏、体、页脚任意位置松手都算，弹窗以外（遮罩）照旧🚫。
pub fn dialog_shell_files(
    title: impl IntoReactive<SharedString> + Clone + 'static,
    width: f32,
    on_close: impl Fn() + Clone + 'static,
    body: impl IntoElement,
    footer: Vec<AnyElement>,
    drop: FileDropHooks,
) -> AnyElement {
    dialog_shell_impl(title, width, on_close, body, footer, false, Some(drop))
}

/// [`dialog_shell_files`] 的三个回调。三条都在**卡片**这一个视图上，enter/leave 与
/// `set_target` 的进出判定一一对应（离开旧目标必发 leave、进新目标必发 enter）。
#[derive(Clone)]
pub struct FileDropHooks {
    /// 松手：`file:` uri 列表（原样未解码，用 [`first_dropped_file`] 挑路径）。
    pub on_files: std::sync::Arc<dyn Fn(Vec<String>)>,
    /// 有文件被拖到弹窗上方。
    pub on_enter: std::sync::Arc<dyn Fn()>,
    /// 拖离弹窗或已松手。
    pub on_leave: std::sync::Arc<dyn Fn()>,
}

/// [`dialog_shell`] 的「体不滚」变体（旧 `.dialog-body-fixed-table`：提示条常驻、滚动交表体）。
pub fn dialog_shell_fixed(
    title: impl IntoReactive<SharedString> + Clone + 'static,
    width: f32,
    on_close: impl Fn() + Clone + 'static,
    body: impl IntoElement,
    footer: Vec<AnyElement>,
) -> AnyElement {
    dialog_shell_impl(title, width, on_close, body, footer, true, None)
}

fn dialog_shell_impl(
    title: impl IntoReactive<SharedString> + Clone + 'static,
    width: f32,
    on_close: impl Fn() + Clone + 'static,
    body: impl IntoElement,
    footer: Vec<AnyElement>,
    fixed_table: bool,
    drop: Option<FileDropHooks>,
) -> AnyElement {
    let close_cancel = on_close.clone();
    let close_backdrop = on_close.clone();
    let card = view()
        .w(px(width))
        .max_w(percentage(0.9))
        .max_h(percentage(0.9))
        .rounded(move || theme().radius)
        .bg(move || field_bg())
        .text_color(move || theme().foreground)
        .shadow_md()
        .overflow_hidden()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(20.0))
                .py(px(16.0))
                .flex_shrink_0()
                .border_b(px(1.0))
                .border_color(move || theme().border)
                .child(
                    text(title)
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(close_x(move || on_close())),
        )
        .child({
            let inner = view().gap(px(12.0)).child(body);
            if fixed_table {
                // 旧 `.dialog-body-fixed-table`：体不滚（min-height:0 + overflow:hidden），
                // 滚动交给表体 —— 提示条常驻、sticky 表头吸附容器顶边。
                view()
                    .flex_auto()
                    .min_h(px(0.0))
                    .overflow_hidden()
                    .px(px(20.0))
                    .py(px(20.0))
                    .child(inner)
                    .into_element()
            } else {
                // 旧 `.dialog-body{flex:1;overflow-y:auto;padding:20px}`
                scroll()
                    .flex_auto()
                    .min_h(px(0.0))
                    .px(px(20.0))
                    .py(px(20.0))
                    .child(inner)
                    .into_element()
            }
        });
    let card = if footer.is_empty() {
        card
    } else {
        card.child(
            view()
                .flex_row()
                .items_center()
                .justify_end()
                .gap_2()
                .px(px(20.0))
                .py(px(12.0))
                .flex_shrink_0()
                .border_t(px(1.0))
                .border_color(move || theme().border)
                .child(footer),
        )
    };
    // 落点 = 卡片本身（理由见 [`dialog_shell_files`]）。
    let card = match drop {
        Some(h) => {
            let h_enter = h.clone();
            let h_leave = h.clone();
            card.on_file_drag_enter(move |_: &FileDragEvent| (h_enter.on_enter)())
                .on_file_drag_leave(move || (h_leave.on_leave)())
                .on_file_drop(move |e: &FileDropEvent| (h.on_files)(e.uris.clone()))
        }
        None => card,
    };
    dialog()
        .animation(ModalAnimation::Fade)
        .on_cancel(move || close_cancel())
        .flex_row()
        .items_center()
        .justify_center()
        .child(
            view()
                .absolute()
                .inset(px(0.0))
                .bg(dialog_mask())
                .on_press(move || close_backdrop()),
        )
        .child(card)
        .into_element()
}

/// 表单内错误条（旧 `.form-error`：#ffebee 底 + 1px #ef9a9a + 4 圆角 + 12px #c62828）。
pub fn form_error(msg: impl Fn() -> String + 'static) -> AnyElement {
    dynamic(move || {
        let m = msg();
        if m.is_empty() {
            None
        } else {
            Some(
                view()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(FIELD_RADIUS))
                    .bg(adaptive(0xFF_EBEE, 0x3A_2224))
                    .border(px(1.0))
                    .border_color(adaptive(0xEF_9A9A, 0x5C_2A2A))
                    .child(
                        text(m)
                            .text_size(px(12.0))
                            .text_color(adaptive(0xC6_2828, 0xF2_B8B8)),
                    )
                    .into_element(),
            )
        }
    })
    .into_element()
}

/// 表单内信息条（旧 `.form-info`：#f0f6ff 底 + 8 圆角 + 12px）。
pub fn form_info(shown: impl Fn() -> bool + 'static, msg: &'static str) -> AnyElement {
    dynamic(move || {
        if shown() {
            Some(
                view()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(move || theme().radius)
                    .bg(info_bg())
                    .child(
                        text(msg)
                            .text_size(px(12.0))
                            .text_color(move || theme().foreground),
                    )
                    .into_element(),
            )
        } else {
            None
        }
    })
    .into_element()
}

/// 菜单族（旧 CSS 三套：右键菜单 / 凭证·附件菜单 / 树工具菜单）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    /// 旧 `.context-menu`：min-w 120、内衬 4、圆角 8、条目 6/12、字号 12
    Context,
    /// 旧 `.voucher-menu`：min-w 110、内衬 4、圆角 8、条目 6/10、字号 13
    Voucher,
    /// 旧 `.tl-menu`：min-w 100、内衬 4、圆角 6、条目 6/10、字号 12
    Timeline,
}

impl MenuKind {
    fn min_w(self) -> f32 {
        match self {
            MenuKind::Context => 120.0,
            MenuKind::Voucher => 110.0,
            MenuKind::Timeline => 100.0,
        }
    }
    fn radius(self) -> f32 {
        // 旧 `.tl-menu{border-radius:6px}`；另两套是 `var(--radius)`=8
        match self {
            MenuKind::Timeline => 6.0,
            _ => 8.0,
        }
    }
    fn item_pad(self) -> (f32, f32) {
        match self {
            MenuKind::Context => (6.0, 12.0),
            _ => (6.0, 10.0),
        }
    }
    fn item_fs(self) -> f32 {
        match self {
            MenuKind::Voucher => 13.0,
            _ => FS_FIELD,
        }
    }
}

/// 菜单背板（旧 `.voucher-menu-backdrop`/`.dropdown-overlay`：全屏透明层，点哪都关）。
/// 右键再点一次也算「点外面」，所以 `on_context_menu` 一并关掉。
pub fn menu_backdrop(on_close: impl Fn() + 'static) -> AnyElement {
    let close: Rc<dyn Fn()> = Rc::new(on_close);
    let close2 = close.clone();
    let close3 = close.clone();
    view()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        // 不写尺寸就没有面积：overlay 里「absolute + inset(0)」实测撑不开（背板完全不显示），
        // 改成显式大盒、由窗口裁边（旧 `.dropdown-overlay` = fixed 全屏透明层，同一意图）。
        .w(px(8000.0))
        .h(px(8000.0))
        // ⚠️ 底色不能是纯 `TRANSPARENT`（不参与命中测试）→ 给千分之一黑：肉眼无感、照样吃点击。
        .bg(rgba(0x0000_0001))
        // 抬起 / 按下 / 右键三种都挂：菜单是在背板自己触发的回调里被 `when` 拆掉的，
        // 少挂一种就可能出现「点了但没关」的窗口（按下即关最稳，抬起留给按住拖动后松手的情况）。
        .on_press(move || close())
        .on_press_down(move |_: &PressEvent| close2())
        .on_context_menu(move |_: &ContextMenuEvent| close3())
        .into_element()
}

/// 菜单外壳：挂在**页面根**的绝对浮层（不进表格滚动区，否则被 `overflow_hidden` 裁掉）。
/// `x/y` 用事件里的 `page_position`（旧页是 `position:fixed` 的点击坐标）。
pub fn menu_at(kind: MenuKind, x: f32, y: f32, items: Vec<AnyElement>) -> AnyElement {
    // 批次 H（用户报：右缘行的凭证菜单、导出下拉都被窗口裁掉）：菜单盒尺寸定位前拿不到，
    // ⇒ 按 kind 估一个宽/高（宽 = min-w + 富余字形；高 = 行高×条目数 + 衬/边/分隔线富余），
    // 用视口尺寸把锚点夹回来；宁多算一点让菜单偏左偏上，也不出裁切。
    let (est_w, item_h) = match kind {
        MenuKind::Context => (150.0, 30.0),
        MenuKind::Voucher => (130.0, 32.0),
        MenuKind::Timeline => (130.0, 30.0),
    };
    let win = nsh_core::element::window();
    let est_h = 12.0 + item_h * items.len() as f32 + 10.0;
    let x = x.min(win.width.0 - est_w - 8.0).max(8.0);
    let y = y.min(win.height.0 - est_h - 8.0).max(8.0);
    view()
        .absolute()
        .left(px(x))
        .top(px(y))
        .min_w(px(kind.min_w()))
        .p_1()
        .z_index(1100)
        .rounded(px(kind.radius()))
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || field_bg())
        .text_color(move || theme().foreground)
        .shadow_md()
        .child(items)
        .into_element()
}

/// 菜单条目（整行宽、左对齐；`danger` = 旧 `.danger` 红字 + 淡红 hover）。
pub fn menu_row(
    kind: MenuKind,
    label: impl IntoReactive<SharedString> + Clone + 'static,
    danger: bool,
    on: impl Fn() + 'static,
) -> AnyElement {
    let (py, px_) = kind.item_pad();
    let fs = kind.item_fs();
    // 菜单条目都在「点一下就整层拆掉」的那棵子树里：按下处理器里同步 `spawn` 出来的任务
    // 随本回合一起作废（owner 被 dispose，实测：菜单弹得出、点任何一项都不执行 —— 用户报的
    // 「凭证附件菜单不起作用」真因，与 close 在动作前还是在动作后无关）。NSH 给的正经出口是
    // `element::after_render`：以 **detached owner** 在本次更新的视图全部做出/拆掉之后跑一次，
    // 不受条目自身生死影响。⇒ 动作统一延到那一刻，7 处页级菜单一处修好，且 close-then-act
    // 的旧序照抄不变。
    let run = std::rc::Rc::new(on);
    button()
        .w_full()
        .flex_row()
        .items_center()
        .justify_start()
        .px(px(px_))
        .py(px(py))
        .rounded(px(FIELD_RADIUS))
        .cursor_pointer()
        .text_color(move || {
            if danger {
                adaptive(DANGER_BG, DANGER_BG)
            } else {
                theme().foreground
            }
        })
        .hover(move |s| {
            s.bg(if danger {
                adaptive(0xFF_EBEE, 0x3A_2224)
            } else {
                hover_bg()
            })
        })
        .active(|s| s.opacity(PRESS_OPACITY))
        .on_press(move || {
            let run = run.clone();
            nsh_core::element::after_render(move || run());
        })
        .child(text(label).text_size(px(fs)))
        .into_element()
}

/// 菜单分隔线（旧 `.voucher-menu-divider`：1px、`margin:4px 6px`）。
pub fn menu_divider() -> AnyElement {
    view()
        .h(px(1.0))
        .flex_shrink_0()
        .mx(px(6.0))
        .my(px(4.0))
        .bg(move || theme().border)
        .into_element()
}

// ───────────────── 表格：外壳 / 表头 / 数据格 / 空态（全站唯一实现 · 批次 C1） ─────────────────
//
// 旧版**没有**元素级 `table` / `th` / `td` 规则，全部外观在 fluent.css 的类上；本块数值逐条取自：
//   `.table-frame`(L529) = `flex:1;min-height:0;border:1px solid var(--border);border-radius:var(--radius);overflow:auto`
//       —— **无底色**（`--card-bg` = transparent）；`.bt-tree`(L1613) / `.tl-tree`(L1891) 是同外壳 **+ `--surface` 白底**；
//       `.help-log-wrap`(L2080) 是**无 border 无圆角**的第三种（设置页日志表保留页内写法，不走 `table_frame`）。
//   `.data-table thead th`(L569–585) = 底 `--header-bg` / 字 `--text-secondary` / **font-weight:500** / `padding:8px`
//       / `font-size:12px` / `white-space:nowrap` / `border-right:1px solid var(--border)`（列间竖线）/ `border-bottom`
//       / `position:sticky;top:0;z-index:2`；`th:last-child`(L587) 去右线；`th.sortable`(L591) `cursor:pointer`；
//       `th.sortable:hover`(L596) 字色 = `--accent`。
//       ⚠️ 旧 th **没写 text-align** → 浏览器默认**居中**；唯一显式左对齐 = `.fund-tree th:first-child`(L1029) `text-align:left;padding-left:12px`。
//   `.data-table tbody td`(L600–606) = `padding:4px 8px` / `height:32px` / `border-bottom:1px solid rgba(0,0,0,.04)`
//       / `color:var(--text)`，**没有 font-size → 继承 `--font-size`=12**；`td.num`(L609) 右对齐 + `tabular-nums`；
//       `tbody tr:hover td`(L614) = `--hover`；`tbody tr:last-child td`(L618) 去下边线；`tbody tr.selected-row`(L622) = `--selected`。
//   空态（旧无统一类）：表内空行 = `<td colSpan>` 上的内联 `{textAlign:"center",padding:"24px 0"}` + `.hint`
//       （`color:var(--text-muted)` / `line-height:1.8`，字号继承 12）→ `empty_row`；块级 `.empty-state`(L359) = `padding:40px 0` 居中 `--text-muted` → `empty_state`。
//
// 两条**有意偏差**（README 已知差异同步记了）：
//   ① 旧 `th.sortable:hover` 变 accent 做不到 —— hover 样式改不了子文本色，改为「当前排序列常亮 accent」；
//   ② 旧表头 `position:sticky` 在 NSH 没有 builder 等价物（NOTES-API 已录证据）→ 全站按「表头不进滚动区」实现，滚动只包表体。
// 另：旧 CSS 里没有 `.badge` / `.status-badge` / `.tag` / `.pill`（`ui::badge` 已删），也没有 `.table-container` / `.doc-table` 之类（旧版表格类只有 `.data-table` 家族）。

/// 旧 `--text-secondary`（浅 #555 / 深 #b0b3b8）：表头字、科目子行字、进度百分比。
pub fn ink_secondary() -> AdaptiveColor {
    adaptive(0x55_5555, 0xB0_B3B8)
}

/// 旧 `--text-muted`（浅 #888 / 深 #8b8f96）：空态、提示、占位文案。
pub fn ink_muted() -> AdaptiveColor {
    adaptive(0x88_8888, 0x8B_8F96)
}

/// 数据行最小高（旧 `tbody td{height:32px}`；表格里 height 是**下限**语义 → 用 `min_h`，两行中文不被压死）。
pub const ROW_MIN_H: f32 = 32.0;
/// 表格字号（旧 `tbody td` 不写 font-size → 继承 `--font-size` = 12；此前各页 12/13/13.5 三档混用）。
pub const FS_CELL: f32 = 12.0;

/// 行分隔线（旧 `rgba(0,0,0,.04)`，正好是 `--border` 的 0.4 倍；`.bt-row` 用的整 `--border` 是预算编制页自己的真值，别混）。
pub fn row_line() -> AdaptiveColor {
    theme().border.opacity(0.4)
}

/// 总预算行底色（旧 `--total-row-bg` #e8eef5 / #2f3b47）。
pub fn total_row_bg() -> AdaptiveColor {
    adaptive(0xE8_EEF5, 0x2F_3B47)
}

/// 进度条底槽（旧 `--track-bg` #e0e0e0 / #3a3d41；此前用 `theme().muted` 是近似）。
pub fn track_bg() -> AdaptiveColor {
    adaptive(0xE0_E0E0, 0x3A_3D41)
}

// ═════════════ 可拖宽表格列组（批次 D · 全站表格 = 旧支出管理页那一套） ═════════════
//
// 真值：fluent.css L1542–1572 + old-src\ExpenseManagementPage.tsx L160–204 / L732–745 / L800–806
//   `.expense-table{table-layout:fixed}` + `<colgroup><col style={{width:w}}>` = 每列**像素定宽**；
//   表头右缘一个 `.th-resizer`：`position:absolute;top:0;right:0;width:6px;height:100%;
//     cursor:col-resize;z-index:3`，`:hover` 与 `.active`（拖中）= `background:var(--accent);opacity:.4`；
//   `th,td{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}` + 每个 `<td title=全值>`；
//   JS 侧 `COL_MIN_W=40` / `COL_MAX_W=600` / 初值 `[40,100,180,100,100,110,100,140,80]` /
//     按下记 `(startX,startW)`，move = `clamp(startW+dx,40,600)`，**宽度不持久化**，
//     把手 `onClick` 阻止冒泡（拖完不触发排序）；旧注释还写明「拖动某列时其余列自动让位」=
//     fixed 布局把剩余空间按比例摊给各列 → 本壳用一列 `1fr`（让位列）等价。
// 推广范围（用户 2026-12-04 指示「表格形式都按支出管理表格统一」）：清单 / 文档 / 成果 / 活动 /
//   经费两表（预算树 + 支出表）/ 设置页日志表。预算编制树与甘特左表是另一族真源，未并入。

/// 列宽下限 / 上限（旧 `COL_MIN_W` / `COL_MAX_W`）。
pub const COL_MIN_W: f32 = 40.0;
pub const COL_MAX_W: f32 = 600.0;
/// 把手宽（旧 `.th-resizer{width:6px}`）。
pub const COL_HANDLE_W: f32 = 6.0;

/// 一组列宽：与 `Ctl` 里其它信号同规格（`Copy`，渲染期读 = 订阅）。
#[derive(Clone, Copy)]
pub struct Cols {
    widths: Signal<Vec<f32>>,
    /// 让位列位图（bit i = 第 i 列吃剩余空间：grid 页 `1fr`、flex 页 `flex_1`；
    /// 让位列伸缩没有稳定语义 → **不给它把手**）
    fills: u8,
    /// (列下标, 按下时指针 page x, 按下时该列宽)
    drag: Signal<Option<(usize, f32, f32)>>,
    /// 本次按下期间真的拖动过 → 吞掉随后的表头点击（旧把手的 stopPropagation）
    moved: Signal<bool>,
    /// 行 `on_layout` 实测到的容器内宽（0 = 还没测到 → 让位列退回 `1fr` 语义）
    avail: Signal<f32>,
}

impl Cols {
    /// 单让位列（旧支出表：只有「内容」一列吃剩余）。
    pub fn new(widths: &[f32], fill: usize) -> Self {
        Self::with_fills(widths, if fill < 8 { 1u8 << fill } else { 0 })
    }

    /// 多让位列（预算树：三个数值列一起吃剩余 = 旧页那三条 `1fr`）。
    pub fn with_fills(widths: &[f32], fills: u8) -> Self {
        Self {
            widths: signal(widths.to_vec()),
            fills,
            drag: signal(None),
            moved: signal(false),
            avail: signal(0.0_f32),
        }
    }

    /// 第 `i` 列是不是让位列。
    pub fn is_fill(self, i: usize) -> bool {
        i < 8 && self.fills & (1u8 << i) != 0
    }

    /// 列数。
    pub fn count(self) -> usize {
        self.widths.get().len()
    }

    /// 第 `i` 列当前宽。
    pub fn at(self, i: usize) -> f32 {
        self.widths.get().get(i).copied().unwrap_or(100.0)
    }

    /// 实际轨道宽：`None` = 还没实测到容器宽（用 `1fr`）；`Some(v)` = 每列 px 轨道。
    ///
    /// NSH grid 的 `1fr` 只按**剩余空间**分配、不受最小宽约束 → 定宽列一多（成果 / 活动页
    /// 定宽之和 930~940）让位列能被压到 0（内容消失）。旧 `<table>` fixed 布局的真值是
    /// 「定宽列放不下时按比例回缩，谁都不归零」（fluent.css `.data-table{table-layout:fixed}`），
    /// 这里用实测宽把那条真值显式做出来。
    fn tracks(self) -> Option<Vec<f32>> {
        let ws = self.widths.get();
        let n_fill = ws.iter().enumerate().filter(|(i, _)| self.is_fill(*i)).count();
        if n_fill == 0 {
            return Some(ws.clone());
        }
        let avail = self.avail.get();
        if avail <= 0.0 {
            return None;
        }
        let fixed_sum: f32 = ws
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.is_fill(*i))
            .map(|(_, w)| *w)
            .sum();
        let floor = n_fill as f32 * COL_MIN_W;
        if fixed_sum + floor <= avail {
            // 放得下：定宽照抄，让位列均分剩余
            let per = (avail - fixed_sum) / n_fill as f32;
            Some(
                ws.iter()
                    .enumerate()
                    .map(|(j, w)| if self.is_fill(j) { per } else { *w })
                    .collect(),
            )
        } else if avail > floor {
            // 放不下：定宽按比例回缩到 `avail − 让位保底`，让位列取保底（旧页右侧裁剪的等价）
            let scale = (avail - floor) / fixed_sum;
            Some(
                ws.iter()
                    .enumerate()
                    .map(|(j, w)| if self.is_fill(j) { COL_MIN_W } else { *w * scale })
                    .collect(),
            )
        } else {
            // 窗口窄到连保底都放不下：照配置宽排，右侧溢出裁剪（= 旧版行为）
            Some(ws.clone())
        }
    }

    /// grid 模板串（旧 fixed + colgroup 的等价）：定宽列 `Wpx`，让位列吃剩余。
    /// 未实测到容器宽的首帧让位列写 `1fr`，之后一律 px。
    pub fn tpl(self) -> SharedString {
        let Some(tracks) = self.tracks() else {
            let ws = self.widths.get();
            let mut out = String::new();
            for (i, w) in ws.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                if self.is_fill(i) {
                    out.push_str("1fr");
                } else {
                    out.push_str(&format!("{:.0}px", w));
                }
            }
            return SharedString::from(out);
        };
        SharedString::from(
            tracks
                .iter()
                .map(|w| format!("{:.1}px", w))
                .collect::<Vec<_>>()
                .join(" "),
        )
    }

    /// grid 行（旧 `<tr>`）：一行一个 grid，列模板随列宽信号走。
    pub fn row(self, cells: Vec<AnyElement>, height: f32) -> View {
        view()
            .grid()
            .grid_template_columns(move || self.tpl())
            .items_center()
            .gap_0()
            .w_full()
            .min_h(px(height))
            .flex_shrink_0()
            .on_layout(move |b: &Bounds<Points>| {
                // 实测行内宽（减左右各 1px 边框，与旧页 flex 可用宽一致）
                let w = (b.size.width.0 - 2.0).round();
                if w > 0.0 && self.avail.get_untracked() != w {
                    self.avail.set(w);
                }
            })
            .child(cells)
    }

    /// flex 行的定宽格（清单 / 文档页不是 grid，用这条）：
    /// 非让位列定宽不可缩；让位列 `flex_1` + `min_w`（保底 `COL_MIN_W`）。
    pub fn flexed(self, i: usize, v: View) -> View {
        if self.is_fill(i) {
            v.flex_1().min_w(px(self.at(i).max(COL_MIN_W)))
        } else {
            v.w(px(self.at(i))).min_w(px(self.at(i))).flex_shrink_0()
        }
    }

    /// 把手（旧 `.th-resizer`）。用 absolute 贴在表头格右缘：不吃布局宽度，
    /// 所以表头文字的居中/右贴与无把手时**逐像素相同**（与旧版同一手法）。
    fn handle(self, i: usize) -> AnyElement {
        view()
            .absolute()
            .top(px(0.0))
            .bottom(px(0.0))
            .right(px(0.0))
            .w(px(COL_HANDLE_W))
            .z_index(3)
            .cursor(Cursor::ColResize)
            .hover(|s| s.bg(accent().opacity(0.4)))
            .active(|s| s.bg(accent().opacity(0.4)))
            .on_press_down(move |e: &PressEvent| {
                if self.is_fill(i) {
                    return;
                }
                let w = self.at(i);
                self.drag.set(Some((i, e.page_position.x.0, w)));
                self.moved.set(false);
            })
            .into_element()
    }

    /// 表头格（文本 + 把手）；让位列不给把手。
    pub fn head(self, i: usize, label: impl IntoReactive<SharedString> + 'static, h: Head) -> View {
        self.head_box(i, text(label).truncate().into_element(), h)
    }

    /// 表头格（任意内容：全选框 / 带 ▲▼ 的排序标题串），带把手。
    pub fn head_box(self, i: usize, inner: AnyElement, h: Head) -> View {
        let cell = head_box(inner, h);
        if self.is_fill(i) {
            cell
        } else {
            cell.relative().child(self.handle(i))
        }
    }

    /// 拖动中：按 page x 增量改宽（挂在**页面根**的 `on_mouse_move`，挂子树会因重渲染丢链）。
    /// 上限除了旧 `COL_MAX_W`，再叠一条「不把让位列饿死」：`实测宽 − Σ其它定宽 − 让位保底`。
    pub fn move_to(self, x: f32) {
        let Some((i, x0, w0)) = self.drag.get() else {
            return;
        };
        let mut hi = COL_MAX_W;
        let avail = self.avail.get();
        if avail > 0.0 {
            let ws = self.widths.get();
            let n_fill = ws.iter().enumerate().filter(|(j, _)| self.is_fill(*j)).count();
            if n_fill > 0 {
                let other_fixed: f32 = ws
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| !self.is_fill(*j) && *j != i)
                    .map(|(_, w)| *w)
                    .sum();
                hi = hi.min(avail - n_fill as f32 * COL_MIN_W - other_fixed);
            }
        }
        let w = (w0 + (x - x0)).clamp(COL_MIN_W, hi.max(COL_MIN_W));
        if (w - self.at(i)).abs() >= 0.5 {
            self.widths.update(|vs| {
                if let Some(slot) = vs.get_mut(i) {
                    *slot = w;
                }
            });
            self.moved.set(true);
        }
    }

    /// 松手（挂在页面根的 `on_press_up`）。
    pub fn end_drag(self) {
        self.drag.set(None);
    }

    /// 刚才是不是「拖了一下」？表头排序回调开头 `if cols.swallow() { return; }`。
    pub fn swallow(self) -> bool {
        let m = self.moved.get();
        if m {
            self.moved.set(false);
        }
        m
    }

    /// 文本数据格（定宽由行模板决定）：省略号 + `title` 全值（旧 `<td title={…}>`）。
    pub fn cell(
        self,
        value: impl IntoReactive<SharedString> + Clone + 'static,
        t: Td,
    ) -> View {
        let label = value.clone();
        cell(value, t).tooltip(tip(text(label)))
    }

    /// 容器数据格（勾选框 / 按钮 / 进度条：自己有交互，不代加 tooltip）。
    pub fn cell_box(self, inner: AnyElement, t: Td) -> View {
        cell_box(inner, t)
    }
}

/// 表格外壳（旧 `.table-frame`；`filled` = `.bt-tree` / `.tl-tree` 的白底版）。
/// ⚠️ 圆角裁切在外壳，**滚动在调用方的 `scroll()` 里**（旧版是同一个元素既裁又滚，等价）。
pub fn table_frame(filled: bool) -> View {
    let v = view()
        .flex_1()
        .min_h(px(0.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .rounded(move || theme().radius)
        .overflow_hidden();
    if filled {
        v.bg(move || field_bg())
    } else {
        v
    }
}

/// 表头行（整行上 `--header-bg` + 1px 下边线；旧版是逐格 `th` 上色 + `box-shadow: inset 0 -1px 0`，等价）。
/// 行的排布（grid template / flex）由调用方决定，这里只给皮。
pub fn head_row(row: View) -> View {
    row.bg(move || head_bg())
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .flex_shrink_0()
}

/// 表内水平位置（对应旧 th/td 的 `text-align`；旧 th 不写 = 居中）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Left,
    Center,
    Right,
}

/// 表内文字色档（旧 `--text` / `--text-secondary` / `--text-muted` / `--accent`）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Text,
    Secondary,
    Muted,
    Accent,
}

impl Tone {
    fn color(self) -> AdaptiveColor {
        match self {
            // 旧 `--text` = #1a1a1a，这里沿用全站移植约定的 theme 前景（差 1 档，见 README）
            Tone::Text => theme().foreground,
            Tone::Secondary => ink_secondary(),
            Tone::Muted => ink_muted(),
            Tone::Accent => accent(),
        }
    }
}

/// 表头格选项（默认 = 旧 `.data-table thead th` 全量：居中 / 500 / pad 8 / 右竖线 / `--text-secondary`）。
#[derive(Clone)]
pub struct Head {
    place: Place,
    weight: u16,
    divider: bool,
    pad_x: f32,
    pad_y: f32,
    pad_l: Option<f32>,
    bg: Option<AdaptiveColor>,
    tone: Tone,
    press: Option<Rc<dyn Fn()>>,
    /// 旧 `<th title="…">`（排序列 = 「点击排序」；NSH 的 title 等价物就是 tooltip）
    tip: Option<SharedString>,
}

impl Default for Head {
    fn default() -> Self {
        Self {
            place: Place::Center,
            weight: 500,
            divider: true,
            pad_x: 8.0,
            pad_y: 8.0,
            pad_l: None,
            bg: None,
            tone: Tone::Secondary,
            press: None,
            tip: None,
        }
    }
}

impl Head {
    pub fn at(place: Place) -> Self {
        Self {
            place,
            ..Self::default()
        }
    }
    pub fn left() -> Self {
        Self::at(Place::Left)
    }
    /// 末列（旧 `th:last-child{border-right:none}`）
    pub fn last(self) -> Self {
        self.divider(false)
    }
    /// 列间竖线：`.bt-header` / `.tl-header` / `.expense-stats` / `.budget-table-header` 旧版都没有 → 传 false
    pub fn divider(mut self, on: bool) -> Self {
        self.divider = on;
        self
    }
    /// 字重（旧 500；`.bt-header` 的 600 是唯一例外）
    pub fn weight(mut self, w: u16) -> Self {
        self.weight = w;
        self
    }
    pub fn pad(mut self, x: f32, y: f32) -> Self {
        self.pad_x = x;
        self.pad_y = y;
        self
    }
    /// 左内衬单列（旧 `.fund-tree th:first-child{padding-left:12px}`）
    pub fn pad_left(mut self, x: f32) -> Self {
        self.pad_l = Some(x);
        self
    }
    /// 自定底色（`.tl-header` 的 #f3f3f3 真值例外）
    pub fn bg(mut self, c: AdaptiveColor) -> Self {
        self.bg = Some(c);
        self
    }
    /// 当前排序列（旧版靠 `:hover` 变蓝，NSH 做不到 → 常亮，见块顶偏差①）
    pub fn sorted(mut self) -> Self {
        self.tone = Tone::Accent;
        self
    }
    /// 可排序（旧 `th.sortable{cursor:pointer}`；排序箭头是文本后缀 ▲▼，旧版无图标类）
    pub fn sortable(mut self, on: impl Fn() + 'static) -> Self {
        self.press = Some(Rc::new(on));
        self
    }
    /// 旧 `<th title=…>`：悬停提示
    pub fn tooltip(mut self, t: impl Into<SharedString>) -> Self {
        self.tip = Some(t.into());
        self
    }

    fn apply(self, child: impl IntoElement) -> View {
        let Self {
            place,
            weight: _,
            divider,
            pad_x,
            pad_y,
            pad_l,
            bg,
            tone: _,
            press,
            tip: hint,
        } = self;
        let v = view()
            .flex_row()
            .items_center()
            .when(place == Place::Center, |v| v.justify_center())
            .when(place == Place::Right, |v| v.justify_end())
            .px(px(pad_x))
            .py(px(pad_y))
            .when(pad_l.is_some(), move |v| v.pl(px(pad_l.unwrap_or(8.0))))
            .min_h(px(ROW_MIN_H))
            .min_w(px(0.0))
            .overflow_hidden()
            .when(divider, |v| {
                v.border_r(px(1.0)).border_color(move || theme().border)
            });
        let v = match bg {
            Some(c) => v.bg(move || c.clone()),
            None => v.bg(move || head_bg()),
        };
        let v = match press {
            Some(f) => v.cursor_pointer().on_press(move || f()),
            None => v,
        };
        let v = match hint {
            Some(t) => v.tooltip(tip(text(t))),
            None => v,
        };
        v.child(child)
    }
}

/// 文本表头格。排序列的箭头后缀由调用方拼在 label 里（旧版就是文本后缀）。
pub fn head_cell(label: impl IntoReactive<SharedString> + 'static, h: Head) -> View {
    let weight = h.weight;
    let tone = h.tone;
    h.apply(
        text(label)
            .truncate()
            .text_size(px(FS_CELL))
            .font_weight(FontWeight(weight))
            .whitespace_nowrap()
            .text_color(move || tone.color()),
    )
}

/// 放控件的表头格（全选勾选框等）。
pub fn head_box(inner: AnyElement, h: Head) -> View {
    h.apply(inner)
}

/// 数据格选项（默认 = 旧 `tbody td`：左对齐 / 12px / pad 4·8 / 下行分隔线 / min_h 32）。
#[derive(Clone, Copy)]
pub struct Td {
    place: Place,
    line: bool,
    nums: bool,
    strong: bool,
    tone: Tone,
}

impl Default for Td {
    fn default() -> Self {
        Self {
            place: Place::Left,
            line: true,
            nums: false,
            strong: false,
            tone: Tone::Text,
        }
    }
}

impl Td {
    pub fn left() -> Self {
        Self::default()
    }
    pub fn center() -> Self {
        Self {
            place: Place::Center,
            ..Self::default()
        }
    }
    /// 任意对齐、**不带** `tabular-nums`（与 `Head::at` 对称）：旧页只写 `text-align`、没挂
    /// `.num` 类的列（如清单页「总经费」的 `<td style={{textAlign:"right"}}>`）。
    pub fn at(place: Place) -> Self {
        Self {
            place,
            ..Self::default()
        }
    }
    /// 旧 `td.num`：右对齐 + `tabular-nums`
    pub fn num() -> Self {
        Self {
            place: Place::Right,
            nums: true,
            ..Self::default()
        }
    }
    /// 末行（旧 `tbody tr:last-child td{border-bottom:none}`）
    pub fn last(self) -> Self {
        self.line(false)
    }
    pub fn line(mut self, on: bool) -> Self {
        self.line = on;
        self
    }
    /// 加粗 600（旧 `tr.tree-parent td` / 合计行 `<strong>`）
    pub fn strong(mut self) -> Self {
        self.strong = true;
        self
    }
    pub fn nums(mut self) -> Self {
        self.nums = true;
        self
    }
    pub fn tone(mut self, t: Tone) -> Self {
        self.tone = t;
        self
    }
    pub fn secondary(self) -> Self {
        self.tone(Tone::Secondary)
    }
    pub fn muted(self) -> Self {
        self.tone(Tone::Muted)
    }
    pub fn accent(self) -> Self {
        self.tone(Tone::Accent)
    }

    fn apply(self, child: impl IntoElement) -> View {
        let mut v = view()
            .flex_row()
            .items_center()
            .when(self.place == Place::Center, |v| v.justify_center())
            .when(self.place == Place::Right, |v| v.justify_end())
            .px_2()
            .py_1()
            .min_h(px(ROW_MIN_H))
            .min_w(px(0.0))
            .overflow_hidden();
        if self.line {
            v = v.border_b(px(1.0)).border_color(move || row_line());
        }
        v.child(child)
    }
}

/// 文本数据格。
pub fn cell(value: impl IntoReactive<SharedString> + 'static, t: Td) -> View {
    let tone = t.tone;
    let mut x = text(value)
        .truncate()
        .text_size(px(FS_CELL))
        .text_color(move || tone.color());
    if t.strong {
        x = x.font_weight(FontWeight(600));
    }
    if t.nums {
        x = x.tabular_nums();
    }
    t.apply(x)
}

/// 容器数据格（勾选框 / 附件按钮 / 进度条等非文本内容）。
pub fn cell_box(inner: AnyElement, t: Td) -> View {
    t.apply(inner)
}

/// 表内空态一行（旧 `<td colSpan>` 内联 `{textAlign:center,padding:24}` + `.hint`：`--text-muted` / 行高 1.8 / 字号继承 12）。
pub fn empty_row(msg: impl IntoReactive<SharedString> + 'static) -> View {
    view()
        .w_full()
        .flex_row()
        .justify_center()
        .items_center()
        .py(px(24.0))
        .child(
            text(msg)
                .text_size(px(FS_CELL))
                .line_height(LineHeight::Multiple(1.8))
                .text_color(move || ink_muted()),
        )
}

/// 勾选框（全站唯一实现）。旧版 = 浏览器原生框、CSS 零声明 → 皮由本版统一自绘：
/// 16×16、radius `FIELD_RADIUS`(4)、1px `--border`、未选 `field_bg()`、选中 `accent()` + ✓ 12px `accent_foreground()`。
/// ⚠️ 不要退回 18×18 / `theme().background` / `theme().card` / `theme().input`（那四种正是此前 5 页各自手绘的分歧点）。
pub fn check_box(checked: impl Fn() -> bool + Clone + 'static, on_toggle: impl Fn() + 'static) -> AnyElement {
    check_box_mix(checked, || false, on_toggle)
}

/// 带**半选**的勾选框（旧版全选格靠原生 `indeterminate`：部分选中时显示横杠，此前手绘版一直缺）。
/// `mixed` 为真且未全选 → 横杠 + accent 底；真选中 → ✓。
pub fn check_box_mix(
    checked: impl Fn() -> bool + Clone + 'static,
    mixed: impl Fn() -> bool + Clone + 'static,
    on_toggle: impl Fn() + 'static,
) -> AnyElement {
    button()
        .size(px(16.0))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(FIELD_RADIUS))
        .border(px(1.0))
        .border_color(move || theme().border)
        .cursor_pointer()
        .bg({
            let checked = checked.clone();
            let mixed = mixed.clone();
            move || {
                if checked() || mixed() {
                    accent()
                } else {
                    field_bg()
                }
            }
        })
        .on_press(move || on_toggle())
        .child({
            let checked = checked.clone();
            let mixed = mixed;
            text(move || {
                if checked() {
                    "✓"
                } else if mixed() {
                    "−"
                } else {
                    ""
                }
            })
            .text_size(px(12.0))
            .text_color(move || accent_foreground())
        })
        .into_element()
}

/// 单选圆点（全站唯一实现；旧版同样是原生控件无 CSS）。16×16、radius 999、
/// 未选 1px `--border` + `field_bg()`，选中 accent 描边 + 内点 8px accent。
pub fn radio(on: impl Fn() -> bool + Clone + 'static, pick: impl Fn() + 'static) -> AnyElement {
    view()
        .size(px(16.0))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(999.0))
        .border(px(1.0))
        .border_color({
            let on = on.clone();
            move || {
                if on() {
                    accent()
                } else {
                    theme().border
                }
            }
        })
        .bg(move || field_bg())
        .cursor_pointer()
        .on_press(move || pick())
        .child(dynamic({
            let on = on.clone();
            move || {
                on().then(|| {
                    view()
                        .size(px(8.0))
                        .rounded(px(999.0))
                        .bg(move || accent())
                        .into_element()
                })
            }
        }))
        .into_element()
}

// ═════════════ 文件拖放（批次 E：批量导入支持拖文件 + 选定即自动解析）
//
// NSH 侧三个事件：`onFileDragEnter` / `onFileDragLeave` / `onFileDrop`（`nsh-core`
// 0.8.0 `ops.rs:241–243`；载荷 `FileDragEvent` / `FileDropEvent` 都在 `nsh_core::prelude`）。
// Win32 实现 = `nsh-platform-windows::file_drop`（OLE `IDropTarget` + `CF_HDROP`，
// **只有子树里有视图监听才 `RegisterDragDrop`** → 监听随弹窗挂载/注销自动注册/注销，
// 不需要 nsh.json 声明）。uris 由 `url::Url::from_file_path` 造
// → 形如 `file:///D:/x/%E4%B8%AD%E6%96%87.xlsx`。
// 旧 Tauri 版**没有**拖放（`BatchImportDialog.tsx` 只有 `open()` 选择器，且选完不自动解析），
// 属本轮按用户要求加的增强；偏差记 README「批次 E」+ NOTES-API.md。

/// 反斜杠：源里不写字面量（本仓的源码补丁一律走 python 脚本，少一处转义就少一次事故）。
const BS: char = '\u{5c}';
/// 同一个反斜杠的 `&str` 形（`str::replace` 的替换目标是 `&str`，不收 `char`）。
const BS_S: &str = "\u{5c}";

/// `file:` URL → 本地路径。覆盖 `onFileDrop` 会给出的形状：Windows 本机
/// （`file:///D:/…`，还原 `Url` 加在盘符前的那个 `/`；也容忍少一个斜杠的 `file://D:/…`）、
/// `file://localhost/…` 变体、UNC（`file://主机/共享/…`）；百分号编码按 UTF-8 还原；
/// 其余协议或解码失败返回 `None`。
pub fn file_uri_to_path(uri: &str) -> Option<String> {
    let rest = uri.trim().strip_prefix("file://")?;
    let rest = match rest.strip_prefix("localhost/") {
        Some(tail) => format!("/{}", tail),
        None => rest.to_string(),
    };
    let body = match rest.find('#') {
        Some(i) => &rest[..i],
        None => &rest[..],
    };
    let bytes = body.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&body[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let decoded = String::from_utf8(out).ok()?;
    // 盘符形态（正品 `/D:/x` 与少一斜杠的 `D:/x`）→ 本机路径
    let probe = decoded.strip_prefix('/').unwrap_or(&decoded);
    let pc: Vec<char> = probe.chars().collect();
    if pc.len() >= 2 && pc[0].is_ascii_alphabetic() && pc[1] == ':' {
        let p = probe.to_string();
        return Some(if cfg!(windows) {
            p.replace('/', BS_S)
        } else {
            p
        });
    }
    if decoded.starts_with('/') {
        // *nix 绝对路径；来源偶尔多给斜杠（`file:////tmp/x`）→ 收敛成一条
        return Some(format!("/{}", decoded.trim_start_matches('/')));
    }
    // UNC：`主机/共享/…` → 两个反斜杠领头
    Some(format!("{}{}{}", BS, BS, decoded.replace('/', BS_S)))
}

/// 从 `onFileDrop` 的 uris 里挑第一个「扩展名在 `exts` 白名单里、且真的是文件」的路径。
/// 拖进来的是文件夹 / 别的类型 / 已消失的文件 → 一律跳过（与旧选择器的 filters 同口径）。
pub fn first_dropped_file(uris: &[String], exts: &[&str]) -> Option<String> {
    uris.iter()
        .filter_map(|uri| file_uri_to_path(uri))
        .find(|path| {
            let p = std::path::Path::new(path);
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| exts.iter().any(|x| x.eq_ignore_ascii_case(e)))
        })
}

/// 拖放里挑第一个**确为文件**的路径（不看扩展名）：凭证附件的旧版选择器 `open()` 就没有
/// 过滤（见 old-src/ExpenseManagementPage.tsx 的 handleVoucherAction），拖放保持一致。
pub fn first_dropped_any(uris: &[String]) -> Option<String> {
    uris.iter()
        .filter_map(|u| file_uri_to_path(u))
        .find(|p| std::path::Path::new(p).is_file())
}

#[cfg(test)]
mod file_drop_tests {
    use super::{file_uri_to_path, first_dropped_any, first_dropped_file, BS};

    /// Windows 真值路径（其它平台用正斜杠；解码器在非 Windows 分支不换算）
    fn want(parts: &[&str]) -> String {
        if cfg!(windows) {
            parts.join(&BS.to_string())
        } else {
            parts.join("/")
        }
    }

    fn uri_of(p: &std::path::Path) -> String {
        format!("file:///{}", p.display().to_string().replace(BS, "/"))
    }

    #[test]
    fn file_uri_decodes_drive_and_percent() {
        assert_eq!(
            file_uri_to_path("file:///D:/tmp/%E4%B8%AD%E6%96%87.xlsx").as_deref(),
            Some(want(&["D:", "tmp", "中文.xlsx"]).as_str())
        );
        assert_eq!(
            file_uri_to_path("file:///C:/a/b%20c.xls").as_deref(),
            Some(want(&["C:", "a", "b c.xls"]).as_str())
        );
        assert_eq!(
            file_uri_to_path("file://localhost/D:/x.csv").as_deref(),
            Some(want(&["D:", "x.csv"]).as_str())
        );
        // 少一个斜杠的来源也认
        assert_eq!(
            file_uri_to_path("file://D:/y.xlsx").as_deref(),
            Some(want(&["D:", "y.xlsx"]).as_str())
        );
    }

    #[test]
    fn file_uri_rejects_other_scheme_and_keeps_unc() {
        assert_eq!(file_uri_to_path("https://example.com/a.xlsx"), None);
        assert_eq!(
            file_uri_to_path("file://nas/share/%E8%A1%A8.csv").as_deref(),
            Some(
                format!("{}{}{}", BS, BS, want(&["nas", "share", "表.csv"]).as_str()).as_str()
            )
        );
    }

    #[test]
    fn first_dropped_file_filters_by_extension_and_existence() {
        let dir = std::env::temp_dir();
        let hit = dir.join("rt-drop 用例.xlsx");
        std::fs::write(&hit, b"x").unwrap();
        let miss = dir.join("rt-drop-missing.xlsx");
        let _ = std::fs::remove_file(&miss);
        let uris = vec![
            uri_of(&dir),                                  // 目录 → 跳过
            uri_of(&miss),                                 // 不存在 → 跳过
            format!("file:///C:/Windows/win.ini"),         // 扩展名不在白名单 → 跳过
            uri_of(&hit),
        ];
        assert_eq!(
            first_dropped_file(&uris, &["xlsx", "xls", "csv"]),
            Some(hit.to_str().unwrap().to_string())
        );
        assert_eq!(first_dropped_file(&uris[..3], &["xlsx", "xls", "csv"]), None);
        std::fs::remove_file(&hit).unwrap();
    }

    /// 批次 F：凭证＋号的落点**不收扩展名白名单**（旧版选择器就没过滤），但仍要求是个真文件。
    #[test]
    fn first_dropped_any_ignores_extension_not_existence() {
        let dir = std::env::temp_dir().join("rt-drop-any");
        std::fs::create_dir_all(&dir).unwrap();
        let hit = dir.join("凭证.pdf");
        std::fs::write(&hit, b"x").unwrap();
        assert_eq!(
            first_dropped_any(&[String::from("http://x/y"), uri_of(&hit)]).as_deref(),
            Some(hit.to_str().unwrap())
        );
        assert!(first_dropped_any(&[
            uri_of(&dir),                              // 目录 → 不算
            String::from("file:///Z:/没有.pdf"),        // 不存在 → 不算
            String::from("http://x/y"),                 // 不是 file: → 不算
        ])
        .is_none());
        std::fs::remove_file(&hit).unwrap();
    }
}

// ─────────────────── 批次 K/L · 工具条与下拉盒的源码级回归钉 ───────────────────

#[cfg(test)]
mod toolbar_skin_tests {
    //! 「统一起来」这件事最容易反弹：下一个人图省事又抄一份私有皮、或往工具条塞回一枚粗体页名，
    //! 肉眼只在渲染里看得出来。这里用源码级断言（不启动窗口）把结构钉住——皮的差别全在 builder 链
    //! 的常量上，行为测试要真渲染才有意义；而「又抄了一份 / 又塞了个标题」本身就写在文件里。

    fn page_srcs() -> Vec<(String, String)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("pages");
        let mut out = Vec::new();
        for e in std::fs::read_dir(&dir).expect("缺 src/pages") {
            let p = e.expect("读目录项").path();
            let stem = match p.file_stem().and_then(|s| s.to_str()) {
                Some(s) if s != "mod" && p.extension().and_then(|x| x.to_str()) == Some("rs") => {
                    s.to_string()
                }
                _ => continue,
            };
            out.push((stem, std::fs::read_to_string(&p).expect("读页源码")));
        }
        assert!(out.len() >= 8, "只读到 {} 个页文件", out.len());
        out
    }

    fn src_of(name: &str) -> String {
        page_srcs()
            .into_iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("缺页 {name}"))
            .1
    }

    /// 本文件（皮层）自己的文本——钉字号同源用。
    fn skin_src() -> String {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src")
                .join("ui.rs"),
        )
        .expect("读 ui.rs")
    }

    /// 触发器箭头的字面量（拆开拼，防本测试文件自指）。
    fn glyph_marker() -> String {
        format!("{}({})", "text", "\"\u{25be}\"")
    }

    /// 页内不许再长出自绘触发器的皮：`fn sel_trigger` 只许是转调 `ui::sel_trigger` 的空壳。
    #[test]
    fn pages_only_delegate_sel_trigger() {
        let marker = glyph_marker();
        for (name, src) in page_srcs() {
            if src.contains("fn sel_trigger(") {
                assert!(
                    src.contains("crate::ui::sel_trigger(label, width, height)"),
                    "{name}.rs 的 sel_trigger 不是转调壳——私有皮又长回来了"
                );
            }
            assert!(
                !src.contains(&marker),
                "{name}.rs 里有自绘触发器残留（自己画 ▾ = 又一份私有皮）"
            );
        }
    }

    /// 四条带项目下拉的工具条：统一宽常量 + 副题一律「选择项目：」+ 工具条里不许再放页名。
    #[test]
    fn toolbars_share_label_width_and_no_page_title() {
        for name in ["fund", "progress", "documents", "outcomes"] {
            let src = src_of(name);
            assert!(
                src.contains("TOOLBAR_SELECT_W"),
                "{name}.rs 的工具条下拉没走 ui::TOOLBAR_SELECT_W（宽度又开始各写各的了）"
            );
            assert!(
                src.contains("ui::toolbar_label(\"选择项目：\")")
                    || src.contains("ui::toolbar_label(text_value)"),
                "{name}.rs 的工具条副题不是「选择项目：」或没走 ui::toolbar_label"
            );
            assert!(
                !src.contains("ui::page_title("),
                "{name}.rs 往工具条塞回了页名——批次 L 已裁定：页名归壳层页头"
            );
        }
        // 学术活动 / 预算编制两页同样不许有页名粗体（它们的工具条只剩弹簧 + 动作组）
        for name in ["activity", "budgeting"] {
            assert!(
                !src_of(name).contains("ui::page_title("),
                "{name}.rs 塞回了页名"
            );
        }
        // 公共件本体也不许再存在（撤下的东西不该留在皮层里等人复用；marker 拆开拼 = 防撞本行自指）
        let gone = ["pub fn page", "_title("].concat();
        assert!(
            !skin_src().contains(&gone),
            "ui.rs 还留着 page_title 公共件——批次 L 撤下的东西不要复活"
        );
    }

    /// 弹层条目字号 = 框内当前值字号；且选中态不加粗（加粗=看着更大，正是用户点名要抹掉的差）。
    #[test]
    fn popup_items_match_field_font_size() {
        let skin = skin_src();
        // sel_item 函数体（到它的收尾 `}` 为止）：只准吃 FS_FIELD，不准再写 13 的字面量
        let at = skin.find(&["fn sel", "_item("].concat()).expect("皮层里找不到 sel_item");
        let end = skin[at..].find("\n}").expect("sel_item 收尾") + at + 2;
        let body = &skin[at..end];
        assert!(
            body.contains("px(FS_FIELD)"),
            "弹层条目字号没吃 FS_FIELD（写回 13 就又是一大一小的现场）"
        );
        assert!(!body.contains("px(13.0)"), "弹层条目又写回 13px 字面量了");
        // ITEM_CLASS 声明行（marker 用拼接，既防撞文档里的同名提及，也防撞本行自指）
        let decl = ["pub const ITEM_CLA", "SS: &str = "].concat();
        let at = skin.find(&decl).expect("皮层里找不到 ITEM_CLASS 声明");
        let line = &skin[at..at + skin[at..].find('\n').unwrap()];
        let bold = ["selected:", "font-medium"].concat();
        assert!(!line.contains(&bold), "弹层选中行又加粗了——批次 L 撤下的东西不要复活");
    }
}

// ─────────────────────────── 批次 J · P0 全站微工具（页内私有副本上提） ───────────────────────────

/// 今天（YYYY-MM-DD）。各页旧私有 `today_str`/`today` 的唯一下落。
pub fn today_str() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// 导出文件名时间戳（YYYYMMDD_HHMMSS）。各页旧 `stamp`/`export_ts` 的唯一下落。
pub fn export_stamp() -> String {
    chrono::Local::now().format("%Y%m%d_%H%M%S").to_string()
}

/// 日期筛选兜底起点（全表为空时；旧 `EMPTY_RANGE_START` 同值）。
pub const EMPTY_RANGE_START: &str = "2020-01-01";

/// 警示红文字档（旧 `.hint`/`.form-error` 用色）。⚠️ 与危险按钮 `DANGER_BG`(#d13438) 是两支有意保留的色，勿合并。
pub const ERROR_FG: u32 = 0xC6_2828;

/// 「附件文件缺失」提示文案模板（noun = 活动/成果/文档/凭证；旧 alert 逐字，含换行）。
pub fn missing_hint(noun: &str) -> String {
    format!("该{noun}附件文件已被删除（可能为程序外操作）。\n可通过「替换」重新上传附件，或「删除」清理此附件记录。")
}

/// 金额千分位 + 两位小数（旧 `fmt` 逐字上提：负号外置、分位四舍五入、无货币符号）。
pub fn fmt_money(v: f64) -> String {
    let cents = (v * 100.0).round();
    let neg = cents < 0.0;
    let cents = cents.abs() as u64;
    let int_part = cents / 100;
    let frac = cents % 100;
    let digits = int_part.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    if neg {
        format!("-{grouped}.{frac:02}")
    } else {
        format!("{grouped}.{frac:02}")
    }
}

/// 平铺两位小数金额（旧 `fmt_plain`；无千分位场景）。
pub fn fmt_money_plain(v: f64) -> String {
    format!("{v:.2}")
}

/// 万元金额（主页概览卡；旧 `fmt_wan`）。
pub fn fmt_wan(yuan: f64) -> String {
    format!("{:.2} 万元", yuan / 10000.0)
}

/// 日期界取 `key` 非空值的最早/最晚；无值给兜底（EMPTY_RANGE_START, 今天）。
/// （旧 dateBounds 系列的唯一下落；projects 页 data_bounds 语义独一份，不并入。）
pub fn date_bounds_or_default<T>(rows: &[T], key: impl Fn(&T) -> Option<&str>) -> (String, String) {
    let (a, b) = date_bounds_opt(rows, key);
    (a.unwrap_or_else(|| EMPTY_RANGE_START.to_string()), b.unwrap_or_else(today_str))
}

/// 同上但无值返回 None（旧页 Option 形态签名用）。
pub fn date_bounds_opt<T>(rows: &[T], key: impl Fn(&T) -> Option<&str>) -> (Option<String>, Option<String>) {
    let mut min: Option<&str> = None;
    let mut max: Option<&str> = None;
    for r in rows {
        let Some(d) = key(r) else { continue };
        if d.is_empty() {
            continue;
        }
        if min.is_none_or(|m| d < m) {
            min = Some(d);
        }
        if max.is_none_or(|m| d > m) {
            max = Some(d);
        }
    }
    (min.map(str::to_string), max.map(str::to_string))
}

// ─────────────────────────── 批次 J · P1：行状态阶梯 / 附件芯片 / 列宽拖拽挂线 ───────────────────────────

/// 四档行状态阶梯（批次 J·P1 统一实现，全站列表唯一出处）：
/// 常态透明 → 悬停 accent 8%（同按钮 hover 一档）→ 选中 14% → 选中+悬停 20%；
/// 附赠 `cursor_pointer` + 整行 `on_press`。选中态永不被悬停「洗白」。
pub trait RowLadder {
    fn ladder(self, selected: impl Fn() -> bool + Clone + 'static, on_press: impl Fn() + 'static) -> View;
    /// 带常态底色版（预算树等分层底色页：base 闭包出未选中时的底色）。
    fn ladder_bg(
        self,
        selected: impl Fn() -> bool + Clone + 'static,
        on_press: impl Fn() + 'static,
        base: impl Fn() -> AdaptiveColor + Clone + 'static,
    ) -> View;
}

impl RowLadder for View {
    fn ladder(
        self,
        selected: impl Fn() -> bool + Clone + 'static,
        on_press: impl Fn() + 'static,
    ) -> View {
        self.ladder_bg(selected, on_press, || AdaptiveColor::TRANSPARENT)
    }
    fn ladder_bg(
        self,
        selected: impl Fn() -> bool + Clone + 'static,
        on_press: impl Fn() + 'static,
        base: impl Fn() -> AdaptiveColor + Clone + 'static,
    ) -> View {
        let hot = selected.clone();
        self.cursor_pointer()
            .bg(move || {
                if selected() {
                    accent().opacity(0.14)
                } else {
                    base()
                }
            })
            .on_press(on_press)
            .hover(|s| {
                s.bg(move || {
                    if hot() {
                        accent().opacity(0.2)
                    } else {
                        accent().opacity(0.08)
                    }
                })
            })
    }
}

/// 列宽拖拽的页根挂线（批次 J·P1）：`on_mouse_move(move_to)` + `on_press_up(end_drag)` 成对出现，
/// 7 处手抄归一。列管理器按值传入（`Cols` 为 Copy 句柄）。
pub trait ColDrag {
    fn col_drag(self, cols: Cols) -> View;
}

impl ColDrag for View {
    fn col_drag(self, cols: Cols) -> View {
        self.on_mouse_move(move |e: &MouseEvent| cols.move_to(e.page_position.x.0))
            .on_press_up(move |_e: &nsh_core::PressEvent| cols.end_drag())
    }
}

/// 附件芯片皮（批次 J·P1，四页统一后的唯一皮肤出处）：24×24、圆角 FIELD_RADIUS、1px 描边；
/// 缺失＝destructive 红边 + hover 淡红；常态灰边 + hover 蓝框 8% 底；按压半透。
/// 页侧只补 `child`（📎/＋/canvas 回形针）、`on_press_down` 与经费页拖放高亮覆写。
pub fn attach_chip(missing: bool, label: &'static str) -> View {
    view()
        .w(px(24.0))
        .h(px(24.0))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(FIELD_RADIUS))
        .border(px(1.0))
        .border_color(move || {
            if missing {
                theme().destructive
            } else {
                theme().border
            }
        })
        .bg(move || accent().opacity(0.0))
        .tooltip(tip(text(label.to_string())))
        .cursor_pointer()
        .hover(|s| {
            if missing {
                s.bg(move || adaptive(0xFDECEA, 0xFDECEA).opacity(0.5))
            } else {
                s.border_color(move || accent())
                    .bg(move || accent().opacity(0.08))
            }
        })
        .active(|s| s.opacity(PRESS_OPACITY))
}

/// 附件芯片文本字形（📎/＋ 三色态）。canvas 版（学术活动页）不用本函数。
pub fn attach_glyph(has: bool, missing: bool) -> Text {
    let glyph = if has { "\u{1F4CE}" } else { "\u{FF0B}" };
    text(glyph)
        .text_size(px(14.0))
        .text_color(move || {
            if missing {
                theme().destructive
            } else if has {
                accent()
            } else {
                theme().muted_foreground
            }
        })
}

// ─────────────────────────── 批次 J · P2：附件动作分发器（四页分发的骨架一次归并） ───────────────────────────

/// 附件动作（页内字符串入口映射到本枚举）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AttachAct {
    View,
    Reveal,
    Download,
    Replace,
    Delete,
}

/// 页侧钩子表：落盘上下文、写库函数、刷新/通知通道、文案名词全部页内注入；
/// 骨架（快照重拉 → 缺失拦截 → 查看/揭示/另存/替换上传 → 确认删除）在本模块唯一实现。
#[derive(Clone)]
pub struct AttachHooks {
    /// 动作前重拉快照：返回（路径, 缺失）；`None` = 记录已不存在。
    pub refetch: Rc<dyn Fn(i64) -> Option<(Option<String>, bool)>>,
    /// 落盘上下文构造（替换/上传时调用）；`None` = 归属信息缺失，静默中止。
    pub save_ctx:
        Rc<dyn Fn(i64) -> Option<(research_toolset_core::attachments::AttachmentKind, research_toolset_core::attachments::AttachmentContext)>>,
    /// 路径回写（Some=上传/替换，None=删除后清空）。
    pub write_path: Rc<dyn Fn(i64, Option<String>) -> Result<(), research_toolset_core::DbError>>,
    /// 写成功后通知页面刷新（各页 reload / state::refresh）。
    pub after_write: Rc<dyn Fn()>,
    /// 提示通道（页内 alert 弹窗 / 顶栏红条）。
    pub notify: Rc<dyn Fn(String)>,
    /// 文案名词：凭证 / 成果 / 活动 / 文档。
    pub noun: &'static str,
    /// 上传/替换文件选择器标题。
    pub picker_title: &'static str,
    /// 删除确认：`None` = 原生 alert（经费/文档页）；`Some` = 页内自绘 modal 开启动作（成果/活动页，
    /// modal 确认后调 `attach_delete_commit`）。
    pub confirm: Option<Rc<dyn Fn(i64)>>,
}

/// 取路径的文件名（另存为默认名）。
pub fn file_name_of(p: &str) -> String {
    std::path::Path::new(p)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "attachment".into())
}

/// 复制并建父目录（旧 activity 版超集语义；documents 旧版不建目录的差异被抹平=修复）。
pub fn copy_with_parent_dir(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    if let Some(par) = dst.parent() {
        std::fs::create_dir_all(par)?;
    }
    std::fs::copy(src, dst).map(|_| ())
}

/// 统一入口：先按 id 重拉快照（批次 I 的即时性修复内建），再分发。
pub fn attach_dispatch(id: i64, act: AttachAct, hooks: &AttachHooks) {
    let Some((path, missing)) = (hooks.refetch)(id) else {
        (hooks.notify)(format!("该{}记录已不存在", hooks.noun));
        return;
    };
    match act {
        AttachAct::View => {
            if missing {
                return (hooks.notify)(missing_hint(hooks.noun));
            }
            let Some(p) = path else {
                (hooks.notify)("没有附件".into());
                return;
            };
            let notify = hooks.notify.clone();
            spawn(async move {
                if let Err(e) = open_path(std::path::Path::new(&p)).await {
                    notify(format!("无法打开附件：{e}"));
                }
            });
        }
        AttachAct::Reveal => {
            if missing {
                return (hooks.notify)(missing_hint(hooks.noun));
            }
            let Some(p) = path else {
                (hooks.notify)("没有附件".into());
                return;
            };
            let notify = hooks.notify.clone();
            spawn(async move {
                if reveal_path(std::path::Path::new(&p)).await.is_ok() {
                    return;
                }
                let dir = std::path::Path::new(&p)
                    .parent()
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or_else(|| std::path::PathBuf::from(&p));
                if let Err(e) = open_path(&dir).await {
                    notify(format!("无法打开附件路径：{e}"));
                }
            });
        }
        AttachAct::Download => {
            if missing {
                return (hooks.notify)(missing_hint(hooks.noun));
            }
            let Some(p) = path else {
                (hooks.notify)("没有附件".into());
                return;
            };
            let notify = hooks.notify.clone();
            spawn(async move {
                let answer = pick_save_path(
                    nsh_core::file_dialog::SaveDialog::new()
                        .title("另存附件")
                        .file_name(file_name_of(&p))
                        .filter(nsh_core::file_dialog::FileFilter::new("所有文件", ["*"])),
                )
                .await;
                let Ok(Some(dest)) = answer else { return };
                match copy_with_parent_dir(std::path::Path::new(&p), &dest) {
                    Ok(()) => notify(format!("附件已保存到：\n{}", dest.display())),
                    Err(e) => notify(format!("保存附件失败：{e}")),
                }
            });
        }
        AttachAct::Replace => {
            attach_pick_and_write(hooks.clone(), id, path);
        }
        AttachAct::Delete => {
            let Some(p) = path else {
                (hooks.notify)("没有可删除的附件".into());
                return;
            };
            match &hooks.confirm {
                Some(open) => open(id),
                None => {
                    let h = hooks.clone();
                    spawn(async move {
                        let answer = alert_dialog()
                            .title("确认删除")
                            .description(format!("确定要删除此{}附件吗？此操作不可恢复！", h.noun))
                            .cancel("cancel", "取消")
                            .destructive("delete", "确认删除")
                            .show()
                            .await;
                        if answer.ok().and_then(|r| r.action).as_deref() != Some("delete") {
                            return;
                        }
                        attach_delete_commit(&h, id, p);
                    });
                }
            }
        }
    }
}

/// 选择文件 → 落盘 → 回写（菜单「上传/替换」入口；拖放直投走 `attach_write`）。
pub fn attach_pick_and_write(hooks: AttachHooks, id: i64, old: Option<String>) {
    spawn(async move {
        let answer =
            pick_paths(nsh_core::file_dialog::OpenDialog::files().title(hooks.picker_title))
                .await;
        let Ok(Some(files)) = answer else { return };
        let Some(src) = files.into_iter().next() else { return };
        attach_write(&hooks, id, &src, old.as_deref().map(std::path::Path::new));
    });
}

/// 落盘 + 回写 + 刷新（无选择器版本：拖放直投、导出前替换等共用）。
pub fn attach_write(hooks: &AttachHooks, id: i64, source: &std::path::Path, old: Option<&std::path::Path>) {
    let Some((kind, ctx)) = (hooks.save_ctx)(id) else {
        (hooks.notify)(format!("无法解析{}的落盘上下文", hooks.noun));
        return;
    };
    let root = crate::state::db().root_dir().to_path_buf();
    match research_toolset_core::attachments::save_attachment(&root, kind, source, &ctx, old) {
        Ok(p) => {
            let text = p.display().to_string();
            match (hooks.write_path)(id, Some(text)) {
                Ok(()) => (hooks.after_write)(),
                Err(e) => (hooks.notify)(format!("更新{}路径失败：{e}", hooks.noun)),
            }
        }
        Err(e) => (hooks.notify)(format!("更新{}附件失败：{e}", hooks.noun)),
    }
}

/// 删文件 + 清路径 + 刷新（原生确认支与页内 modal 确认共用）。
pub fn attach_delete_commit(hooks: &AttachHooks, id: i64, path: String) {
    let notify = hooks.notify.clone();
    let write = hooks.write_path.clone();
    let after = hooks.after_write.clone();
    let noun = hooks.noun;
    spawn(async move {
        if let Err(e) = research_toolset_core::attachments::delete_attachment(std::path::Path::new(&path)) {
            notify(format!("删除{noun}附件失败：{e}"));
            return;
        }
        match write(id, None) {
            Ok(()) => after(),
            Err(e) => notify(format!("更新{}路径失败：{e}", noun)),
        }
    });
}

// ─────────────────────────── 批次 J · P3：选择态三件套（四页 picked 信号同构操作归一） ───────────────────────────

/// 勾选框加减一条（多选）。
pub fn sel_toggle(picked: Signal<Vec<i64>>, id: i64) {
    picked.update(|v| match v.iter().position(|x| *x == id) {
        Some(i) => {
            v.remove(i);
        }
        None => v.push(id),
    });
}

/// 行点击 = 单选切换（只选它；再点同一行取消）。
pub fn sel_only(picked: Signal<Vec<i64>>, id: i64) {
    picked.update(|v| {
        let only = v.len() == 1 && v[0] == id;
        v.clear();
        if !only {
            v.push(id);
        }
    });
}

/// 表头全选：当前数 == 可见数 → 清空；否则全选。
pub fn sel_toggle_all(picked: Signal<Vec<i64>>, ids: &[i64]) {
    let cur = picked.get_untracked();
    // 包含式判定（终审 Important-4）：picked 里的 stale id 不算「已全选」。
    let all_on = !ids.is_empty() && ids.iter().all(|id| cur.contains(id));
    if all_on {
        picked.set(Vec::new());
    } else {
        picked.set(ids.to_vec());
    }
}
