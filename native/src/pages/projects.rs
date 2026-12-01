//! 项目清单：列表 CRUD、导入导出、级联删除。
use nsh_core::prelude::*;

#[component]
pub fn Page() -> impl IntoElement {
    view().flex_1().child(crate::ui::empty_state("项目清单 · 待实现"))
}
