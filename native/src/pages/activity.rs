//! 学术活动：列表、筛选、附件、导出。
use nsh_core::prelude::*;

#[component]
pub fn Page() -> impl IntoElement {
    view().flex_1().child(crate::ui::empty_state("学术活动 · 待实现"))
}
