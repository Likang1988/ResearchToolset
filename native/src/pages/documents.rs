//! 项目文档：列表、筛选、附件管理、导出。
use nsh_core::prelude::*;

#[component]
pub fn Page() -> impl IntoElement {
    view().flex_1().child(crate::ui::empty_state("项目文档 · 待实现"))
}
