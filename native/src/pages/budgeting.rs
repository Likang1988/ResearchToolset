//! 预算编制：三级可编辑预算树、导出。
use nsh_core::prelude::*;

#[component]
pub fn Page() -> impl IntoElement {
    view().flex_1().child(crate::ui::empty_state("预算编制 · 待实现"))
}
