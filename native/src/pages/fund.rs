//! 项目经费：三级预算树、执行率、饼图、支出管理。
use nsh_core::prelude::*;

#[component]
pub fn Page() -> impl IntoElement {
    view().flex_1().child(crate::ui::empty_state("项目经费 · 待实现"))
}
