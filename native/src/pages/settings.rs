//! 设置：主题、数据库查看与切换、系统维护、操作日志、简介帮助。
use nsh_core::prelude::*;

#[component]
pub fn Page() -> impl IntoElement {
    view().flex_1().child(crate::ui::empty_state("设置 · 待实现"))
}
