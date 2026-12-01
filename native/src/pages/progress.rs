//! 项目进度：甘特图。
use nsh_core::prelude::*;

#[component]
pub fn Page() -> impl IntoElement {
    view().flex_1().child(crate::ui::empty_state("项目进度 · 待实现"))
}
