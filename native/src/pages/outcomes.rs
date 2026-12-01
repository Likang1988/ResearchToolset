//! 项目成果：列表、筛选、附件、导出。
use nsh_core::prelude::*;

#[component]
pub fn Page() -> impl IntoElement {
    view().flex_1().child(crate::ui::empty_state("项目成果 · 待实现"))
}
