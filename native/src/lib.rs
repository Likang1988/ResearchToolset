//! ResearchToolset · Native Shell 壳：根组件、侧栏导航与页面装配。

use nsh_base::{button, theme};
use nsh_core::element::desktop::window as app_window;
use nsh_core::prelude::*;

mod pages;
pub mod state;
pub mod ui;

use state::{AppCtx, PageId};

/// TSX 侧可导入的本 crate UI 集（当前壳不载 TSX，留注册口）。
#[native_module("research-toolset/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// 侧栏：品牌行 + 页面列表（选中态高亮）。
fn sidebar(page: Signal<PageId>) -> impl IntoElement {
    let pages = [
        PageId::Home,
        PageId::Projects,
        PageId::Fund,
        PageId::Progress,
        PageId::Documents,
        PageId::Outcomes,
        PageId::Activity,
        PageId::Budgeting,
        PageId::Tools,
        PageId::Settings,
    ];
    view()
        .w(px(208.0))
        .flex_shrink(0.0)
        .bg(move || theme().sidebar)
        .text_color(move || theme().sidebar_foreground)
        .border_r(px(1.0))
        .border_color(move || theme().sidebar_border)
        .pt_4()
        .child(
            view()
                .px_5()
                .pb_3()
                .child(text("科研工具集").text_size(px(17.0)).font_weight(FontWeight::SEMIBOLD)),
        )
        .child(pages.iter().map(move |item| nav_item(page, *item)))
}

fn nav_item(page: Signal<PageId>, item: PageId) -> impl IntoElement {
    let selected = move || page.get() == item;
    button()
        .h(px(38.0))
        .px_4()
        .mx(px(8.0))
        .my(px(2.0))
        .rounded(move || theme().radius)
        .w(px(192.0))
        .flex_row()
        .items_center()
        .bg(move || if selected() { theme().sidebar_primary } else { theme().sidebar })
        .hover(|s| {
            s.bg(move || if selected() { theme().sidebar_primary } else { theme().sidebar_accent })
        })
        .on_press(move || page.set(item))
        .child(text(item.label()).text_size(px(14.0)).text_color(move || {
            if selected() { theme().sidebar_primary_foreground } else { theme().sidebar_foreground }
        }))
}

/// 顶部错误横幅（`state::report_error` 落点）。
fn error_banner(error: Signal<Option<SharedString>>) -> impl IntoElement {
    dynamic(move || match error.get() {
        None => vec![],
        Some(msg) => vec![view()
            .flex_row()
            .items_center()
            .px_4()
            .py_2()
            .bg(move || theme().destructive.opacity(0.12))
            .border_b(px(1.0))
            .border_color(move || theme().destructive.opacity(0.4))
            .gap_3()
            .child(
                text(msg)
                    .flex_1()
                    .text_size(px(13.0))
                    .text_color(move || theme().destructive),
            )
            .child(
                button()
                    .px_2()
                    .py_1()
                    .rounded(move || theme().radius)
                    .on_press(move || error.set(None))
                    .child(text("关闭").text_size(px(12.5))),
            )
            .into_element()],
    })
}

/// 页面内容：按当前 `PageId` 挂载对应页面组件。
fn page_body(page: Signal<PageId>) -> impl IntoElement {
    dynamic(move || match page.get() {
        PageId::Home => pages::home::page().into_element(),
        PageId::Projects => pages::projects::page().into_element(),
        PageId::Fund => pages::fund::page().into_element(),
        PageId::Progress => pages::progress::page().into_element(),
        PageId::Documents => pages::documents::page().into_element(),
        PageId::Outcomes => pages::outcomes::page().into_element(),
        PageId::Activity => pages::activity::page().into_element(),
        PageId::Budgeting => pages::budgeting::page().into_element(),
        PageId::Tools => pages::tools::page().into_element(),
        PageId::Settings => pages::settings::page().into_element(),
    })
}

/// 启动失败（数据库无法打开）时的全屏错误页。
fn db_error_page(message: SharedString) -> impl IntoElement {
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .child(
            view()
                .gap_2()
                .items_center()
                .child(text("数据库初始化失败").text_size(px(18.0)).font_weight(FontWeight::SEMIBOLD))
                .child(
                    text(message)
                        .text_size(px(13.5))
                        .text_color(move || theme().muted_foreground),
                ),
        )
}

/// 启动时套用持久化主题偏好（settings 页写 database/nsh_theme.txt）。
fn apply_saved_theme() {
    use nsh_core::prelude::{Appearance, set_color_scheme};
    let Some(root) = state::db().default_path().parent() else { return };
    match std::fs::read_to_string(root.join("nsh_theme.txt")).ok().as_deref().map(str::trim) {
        Some("light") => set_color_scheme(Appearance::Light),
        Some("dark") => set_color_scheme(Appearance::Dark),
        _ => {}
    }
}

/// 冒烟/截图钩子：RT_START_PAGE 指定初始页（home|projects|fund|progress|documents|outcomes|activity|budgeting|tools|settings）。
fn start_page() -> PageId {
    match std::env::var("RT_START_PAGE").ok().map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("projects") => PageId::Projects,
        Some("fund") => PageId::Fund,
        Some("progress") => PageId::Progress,
        Some("documents") => PageId::Documents,
        Some("outcomes") => PageId::Outcomes,
        Some("activity") => PageId::Activity,
        Some("budgeting") => PageId::Budgeting,
        Some("tools") => PageId::Tools,
        Some("settings") => PageId::Settings,
        _ => PageId::Home,
    }
}

/// 根组件。
#[component]
pub fn App() -> impl IntoElement {
    apply_saved_theme();
    let ctx = AppCtx {
        page: signal(start_page()),
        version: signal(0_u64),
        error: signal(None),
        pending_project: signal(None),
        fund_project: signal(None),
    };
    provide_context(ctx.clone());
    let page = ctx.page;
    let error = ctx.error;

    let content = move || match state::db_error() {
        Some(message) => db_error_page(message.into()).into_element(),
        None => view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(error_banner(error))
            .child(
                view()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(sidebar(page))
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .p_5()
                            .overflow_hidden()
                            .child(page_body(page)),
                    ),
            )
            .into_element(),
    };
    app_window().id("main").content(content)
}
