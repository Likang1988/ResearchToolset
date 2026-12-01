//! 主页：经费概览卡片 + 任务进度面板。
use nsh_core::prelude::*;

#[component]
pub fn Page() -> impl IntoElement {
    view().flex_1().child(crate::ui::empty_state("主页 · 待实现"))
}
