//! 共享 UI 积木：卡片、页头、按钮、徽章、表单行、空状态。
//!
//! NSH 的基础组件是无样式皮层，样式在本模块统一——改一处全站生效。

use std::rc::Rc;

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
            .rounded(px(FIELD_RADIUS))
            .border(px(1.0))
            .border_color(move || theme().input)
            .focus(|s| s.border_color(crate::ui::accent()))
            .cursor_pointer()
            .bg(crate::ui::field_bg())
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
        .bg(move || theme().card)
        .opacity({
            let dis = dis.clone();
            move || if dis() { 0.5_f32 } else { 1.0_f32 }
        })
        .hover(|s| s.bg(move || hover_bg()))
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
