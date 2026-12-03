//! 共享 UI 积木：卡片、页头、按钮、徽章、表单行、空状态。
//!
//! NSH 的基础组件是无样式皮层，样式在本模块统一——改一处全站生效。

use nsh_base::{button, theme, tooltip, TooltipElement};
use nsh_core::prelude::*;

/// 浮层（select 弹层 / tooltip 气泡）的统一 class。
///
/// ⚠️ 纯 Rust 组件模式下 NSH 的浮层**没有任何默认底色**：不给 class 就是透明的，
/// 会和下面的表格叠在一起（实测：经费页项目下拉、侧栏折叠提示）。
/// class 字符串由 nsh-core 的 tailwind 子集解析（`bg-popover` 等取 theme token）；
/// 所有 `select()` 一律串上 `.popup_class(crate::ui::POPUP_CLASS)`。
pub const POPUP_CLASS: &str = "bg-popover text-popover-foreground border shadow-md";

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
