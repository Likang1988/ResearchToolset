//! 共享 UI 积木：卡片、页头、按钮、徽章、表单行、空状态。
//!
//! NSH 的基础组件是无样式皮层，样式在本模块统一——改一处全站生效。

use chrono::NaiveDate;
use nsh_base::{
    button, date_picker, theme, tooltip, DatePickerValue, DateTime, PickedDate, TooltipElement,
};
use nsh_core::prelude::*;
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

/// select 弹层每一行的 class（`focus:`=悬停/键盘高亮，`selected:`=选中项）。
pub const ITEM_CLASS: &str = "rounded-md px-2 py-1.5 text-sm focus:bg-accent selected:font-medium";

/// 日期弹层 class。**不套用 POPUP_CLASS**：`max-h-80`(320px) 会把约 340px 的月历截掉一角，
/// `p-1` 又和日历自带的内衬叠成双份留白。
pub const DATE_POPUP_CLASS: &str =
    "rounded-lg border border-border bg-popover text-popover-foreground shadow-md";

/// select 条目自绘（全站唯一实现，配 `ITEM_CLASS` 用）：单行 13px 文本、左右 8px、上下 6px。
/// 不给 `render_item` 时默认行按 `item_style` 的字号画（比参考页大一号），所以每一处都要给。
pub fn sel_item(item: &nsh_base::SelectEntry) -> View {
    view()
        .flex_row()
        .items_center()
        .px_2()
        .py(px(6.0))
        .child(text(item.title.clone()).text_size(px(13.0)))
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
        view()
            .h(px(height))
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .flex_shrink(0.0)
            .rounded(move || theme().radius)
            .border(px(1.0))
            .border_color(move || theme().input)
            .bg(move || theme().background)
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
                .text_size(px(13.0))
                .flex_1()
                .min_w(px(0.0))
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

/// 主按钮（primary 底色）。
///
/// 一律 `flex_row + items_center + justify_center`：调用方给固定高度时文字垂直居中
/// （旧页 button 都是 `padding:6px 14px` 的行内盒，浏览器天然居中）。
pub fn primary_button(label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(14.0))
        .py(px(8.0))
        .rounded(move || theme().radius)
        .bg(move || theme().primary)
        .active(|s| s.opacity(0.85))
        .on_press(move || on_press())
        .child(
            text(label)
                .text_size(px(13.5))
                .text_color(move || theme().primary_foreground),
        )
}

/// 次级按钮（muted 底）。
pub fn ghost_button(label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(14.0))
        .py(px(8.0))
        .rounded(move || theme().radius)
        .bg(move || theme().secondary)
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .active(|s| s.opacity(0.8))
        .on_press(move || on_press())
        .child(
            text(label)
                .text_size(px(13.5))
                .text_color(move || theme().secondary_foreground),
        )
}

/// 危险按钮（destructive）。
pub fn danger_button(label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .flex_row()
        .items_center()
        .justify_center()
        .px(px(14.0))
        .py(px(8.0))
        .rounded(move || theme().radius)
        .bg(move || theme().destructive)
        .active(|s| s.opacity(0.85))
        .on_press(move || on_press())
        .child(text(label).text_size(px(13.5)).text_color(hsla(1.0, 1.0, 1.0, 1.0)))
}

/// 小徽章（状态标签）。
pub fn badge(label: impl IntoReactive<SharedString>, bg: impl IntoReactive<AdaptiveColor>) -> View {
    view()
        .px_2()
        .py(px(2.0))
        .rounded(px(999.0))
        .bg(bg)
        .child(
            text(label)
                .text_size(px(12.0))
                .text_color(move || theme().secondary_foreground),
        )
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
        .py(px(48.0))
        .child(
            text(msg)
                .text_size(px(14.0))
                .text_color(move || theme().muted_foreground),
        )
}

/// 单元格文本（表格行内）。
pub fn cell_text(value: impl IntoReactive<SharedString>) -> View {
    view().child(
        text(value)
            .text_size(px(13.5))
            .text_color(move || theme().foreground),
    )
}
