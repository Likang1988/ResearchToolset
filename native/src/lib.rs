//! ResearchToolset · Native Shell 壳：根组件、侧栏导航与页面装配。

use nsh_base::{button, theme};
use nsh_core::desktop::{TitleBarOptions, TitleBarStyle, WindowAttributes};
use nsh_core::element::desktop::window as app_window;
use nsh_core::prelude::*;

mod pages;
pub mod state;
pub mod ui;

mod assets_home;
mod icons;

use state::{AppCtx, PageId};

/// TSX 侧可导入的本 crate UI 集（当前壳不载 TSX，留注册口）。
#[native_module("research-toolset/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

// ─────────────────────────────────────────────────────────────────────────────
// 侧栏（旧 src/components/Sidebar.tsx + fluent.css 的 .sidebar/.nav-item 规则）
// ─────────────────────────────────────────────────────────────────────────────

/// 旧 `.sidebar{width:var(--sidebar-width)}` = 150px。
const SIDEBAR_W: f32 = 150.0;
/// 旧 `.sidebar.collapsed{width:52px}`。
const SIDEBAR_W_COLLAPSED: f32 = 52.0;
/// 旧 `.nav-item{padding:8px 12px}` + 18px 图标 = 34px 行高。
const NAV_H: f32 = 34.0;
/// 旧 `.nav-item .nav-icon{width:18px;height:18px}`。
const NAV_ICON: f32 = 18.0;
/// 旧 `--font-size`（侧栏标签）。
const NAV_FONT: f32 = 12.0;

/// 上段 9 项（旧 `NAV_ITEMS` 中 `position: "top"`，顺序照抄）。
const NAV_TOP: [PageId; 9] = [
    PageId::Home,
    PageId::Projects,
    PageId::Fund,
    PageId::Progress,
    PageId::Documents,
    PageId::Outcomes,
    PageId::Activity,
    PageId::Budgeting,
    PageId::Tools,
];

/// 该页的旧内联 SVG 图标 key（`icons.tsx` / `Sidebar.tsx` 的 `InlineIcon`）。
fn nav_icon_key(item: PageId) -> &'static str {
    match item {
        PageId::Home => "home",
        PageId::Projects => "tab_project",
        PageId::Fund => "tab_fund",
        PageId::Progress => "tab_progress",
        PageId::Documents => "tab_document",
        PageId::Outcomes => "tab_outcome",
        PageId::Activity => "tab_activity",
        PageId::Budgeting => "tab_budget",
        PageId::Tools => "tools",
        PageId::Settings => "settings",
    }
}

/// 成对配色（浅 / 深），对应旧 `fluent.css` 的 `:root` 与 `html[data-theme="dark"]`。
fn pal(light: u32, dark: u32) -> AdaptiveColor {
    AdaptiveColor::new(rgb(light).to_hsla(), rgb(dark).to_hsla())
}

/// 成对配色 + 各自透明度（`la`/`da` 取 0..1）。
fn pal_a(light: u32, la: f32, dark: u32, da: f32) -> AdaptiveColor {
    AdaptiveColor::new(
        rgb(light).to_hsla().opacity(la),
        rgb(dark).to_hsla().opacity(da),
    )
}

/// 旧 `--bg`（页面底：浅 #f5f5f5 / 深 #1f2123）。
fn app_bg() -> AdaptiveColor {
    pal(0xF5F5F5, 0x1F2123)
}

/// 旧 `--sidebar-bg`（浅 #fafafa / 深 #26282b）。
fn side_bg() -> AdaptiveColor {
    pal(0xFAFAFA, 0x26282B)
}

/// 旧 `--border`。
fn side_border() -> AdaptiveColor {
    pal_a(0x000000, 0.10, 0xFFFFFF, 0.14)
}

/// 旧 `--text`。
fn side_text() -> AdaptiveColor {
    pal(0x1A1A1A, 0xE6E6E6)
}

/// 旧 `--hover`。
fn side_hover() -> AdaptiveColor {
    pal_a(0x000000, 0.03, 0xFFFFFF, 0.055)
}

/// 旧 `--selected`（选中项淡蓝底）。
fn side_selected() -> AdaptiveColor {
    pal_a(0x0078D4, 0.10, 0x4CC2FF, 0.16)
}

/// 旧 `--accent`（Fluent 蓝）。
fn side_accent() -> AdaptiveColor {
    pal(0x0078D4, 0x4CC2FF)
}

/// 侧栏：中段 9 项 + 下段「设置」+ 最底折叠按钮（与旧页同序）。
/// 旧页默认折叠，只显图标，hover 出名称提示。
fn sidebar(page: Signal<PageId>, collapsed: Signal<bool>) -> View {
    view()
        .w(move || {
            px(if collapsed.get() { SIDEBAR_W_COLLAPSED } else { SIDEBAR_W })
        })
        .flex_shrink(0.0)
        .flex_col()
        .py(px(8.0))
        .bg(move || side_bg())
        .text_color(move || side_text())
        .border_r(px(1.0))
        .border_color(move || side_border())
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .child(dynamic(move || {
                    let collapsed_now = collapsed.get();
                    view()
                        .flex_1()
                        .min_h(px(0.0))
                        .flex_col()
                        .child(
                            // 旧 `.sidebar-section{flex:1;gap:2px;padding:0 6px}`
                            view()
                                .flex_1()
                                .min_h(px(0.0))
                                .flex_col()
                                .px(px(6.0))
                                .gap(px(2.0))
                                .child(NAV_TOP.into_iter().map(|item| nav_item(page, collapsed_now, item))),
                        )
                        .child(
                            // 旧 `.sidebar-section.bottom{flex:0;margin-top:auto;border-top;padding-top:6px}`
                            view()
                                .flex_shrink(0.0)
                                .flex_col()
                                .px(px(6.0))
                                .gap(px(2.0))
                                .pt(px(6.0))
                                .border_t(px(1.0))
                                .border_color(move || side_border())
                                .child(nav_item(page, collapsed_now, PageId::Settings)),
                        )
                        // 折叠按钮在「设置」之下（与旧页同序；用户 2026-12-03 先要上移、又要回到底部）
                        .child(collapse_btn(collapsed, collapsed_now))
                })),
        )
}

/// 自绘标题条（批次 I · 用户点名把返回放标题栏）：系统标题栏改 `Hidden` 后由 app 铺顶条；
/// 系统最小化/最大化/关闭按钮仍在右上，右侧让位按 `title_bar()` 反应式读数。
/// 拖动 = 绝对定位底版 `window_drag(true)`；按钮与文字浮在其后（兄弟序盖其上），点击不被拖拽吞。
fn title_strip() -> AnyElement {
    view()
        .relative()
        .flex_row()
        .items_center()
        .h(px(36.0))
        .flex_shrink(0.0)
        .bg(move || app_bg())
        .border_b(px(1.0))
        .border_color(move || side_border())
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .w_full()
                .h_full()
                .window_drag(true),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .pl(px(8.0))
                .child(back_chip())
                .child(
                    text(WINDOW_TITLE)
                        .text_size(px(13.0))
                        .text_color(move || side_text()),
                ),
        )
        .child(view().flex_1())
        .child(dynamic(|| {
            // 系统按钮区（Hidden 态由平台上报）：留宽 + 8pt 缝。
            let right = nsh_core::element::desktop::title_bar().right.0 + 8.0;
            view().w(px(right)).flex_shrink(0.0).into_element()
        }))
        .into_element()
}

/// 标题条上的返回芯片：弹全局导航栈；历史深度 < 2 灰禁（28×28，圆角 6，同导航项 hover 皮）。
fn back_chip() -> AnyElement {
    let enabled = move || state::nav_depth().is_some_and(|d| d.get() >= 2);
    let ink = move || {
        if enabled() {
            side_text()
        } else {
            side_text().opacity(0.35)
        }
    };
    view()
        .w(px(28.0))
        .h(px(28.0))
        .flex_shrink(0.0)
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .bg(AdaptiveColor::TRANSPARENT)
        .hover(|s| s.bg(move || side_hover()))
        .active(|s| s.opacity(crate::ui::PRESS_OPACITY))
        .tooltip(crate::ui::tip(text("返回上一个界面").text_size(px(NAV_FONT))))
        .on_press(move || {
            if enabled() {
                state::nav_back();
            }
        })
        .child(text("←").text_size(px(15.0)).text_color(ink))
        .into_element()
}

/// 标题栏属性：Hidden + 36pt 高（系统按钮在其中垂直居中）；`window()` 元素 `.attributes` 下发。
fn hidden_title_bar() -> WindowAttributes {
    let mut attrs = WindowAttributes::default();
    let mut tb = TitleBarOptions::default();
    tb.style = TitleBarStyle::Hidden;
    tb.height = Some(px(36.0));
    attrs.title_bar = Some(tb);
    attrs
}

/// 一条导航项（旧 `.nav-item`：图标 + 标签，选中=淡蓝底+蓝字+左 3px 竖条）。
fn nav_item(page: Signal<PageId>, collapsed: bool, item: PageId) -> View {
    let selected = move || page.get() == item;
    let mut row = view()
        .relative()
        .w_full()
        .h(px(NAV_H))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .rounded(px(6.0))
        .flex_shrink(0.0)
        .bg(move || if selected() { side_selected() } else { AdaptiveColor::TRANSPARENT })
        .hover(|s| {
            s.bg(move || if selected() { side_selected() } else { side_hover() })
        })
        .on_press(move || {
            state::nav_push(state::NavFrame::Page(item));
            page.set(item);
        })
        .child(icons::icon(
            nav_icon_key(item),
            NAV_ICON,
            move || if selected() { side_accent() } else { side_text() },
        ));
    if collapsed {
        // 旧 `.sidebar.collapsed .nav-item{justify-content:center;padding:8px 0}`
        // + `title={item.label}`（折叠时才出提示）
        row = row
            .justify_center()
            .tooltip(crate::ui::tip(text(item.label()).text_size(px(NAV_FONT))));
    } else {
        // 旧 `.nav-item{padding:8px 12px}`：图标 x = 段内衬 6 + 12 = 18pt
        row = row.px(px(12.0)).child(
            text(item.label())
                .text_size(px(NAV_FONT))
                .text_color(move || if selected() { side_accent() } else { side_text() }),
        );
    }
    // 旧 `.nav-item.active::before`：宽 3、上下各内缩 8、圆角 2 的强调条。
    // 旧 CSS 展开态 `left:-6px`（贴侧栏左缘）、折叠态 `left:4px`；用户 2026-12-03 要求
    // **两态同位**（展开时竖条不许跑到按钮外面），故一律 4（= 折叠态原值，落在圆角胶囊内）。
    row.child(
        view()
            .absolute()
            .top(px(8.0))
            .left(px(4.0))
            .w(px(3.0))
            .h(px(NAV_H - 16.0))
            .rounded(px(2.0))
            .bg(move || if selected() { side_accent() } else { AdaptiveColor::TRANSPARENT }),
    )
}

/// 折叠/展开按钮（旧 `.sidebar-collapse-btn`：chevron + 「折叠」，`margin:6px`，在「设置」之下）。
///
/// ⚠️ 两个对齐点：① 它挂在两个 `.px(6)` section **之外**，所以自己要有 `mx(6)` 才能和
/// 导航项同宽（少了就更宽一档，多了就内缩错位）；② 折叠态必须 `justify_center` —— 旧 CSS
/// `.sidebar.collapsed .sidebar-collapse-btn{justify-content:center;padding:0}`，
/// 少了这条 chevron 会顶在左边，和上面居中的图标列错开（用户报的「偏移」真因）。
fn collapse_btn(collapsed: Signal<bool>, is_collapsed: bool) -> View {
    view()
        .h(px(NAV_H))
        .flex_row()
        .items_center()
        .gap(px(12.0))
        .rounded(px(6.0))
        .flex_shrink(0.0)
        .mx(px(6.0))
        .my(px(6.0))
        .bg(AdaptiveColor::TRANSPARENT)
        .hover(|s| s.bg(move || side_hover()))
        .on_press(move || collapsed.set(!collapsed.get()))
        .tooltip(crate::ui::tip(
            text(if is_collapsed { "展开侧边栏" } else { "折叠侧边栏" }).text_size(px(NAV_FONT)),
        ))
        .child(icons::icon(
            if is_collapsed { "chevron_right" } else { "chevron_left" },
            NAV_ICON,
            move || side_text(),
        ))
        .when(is_collapsed, |v| v.justify_center())
        .when(!is_collapsed, |v| {
            // 展开态与 `.nav-item{padding:8px 12px}` 同内衬 → 图标 x = 6 + 12 = 18
            v.pl(px(12.0)).child(
                text("折叠")
                    .text_size(px(NAV_FONT))
                    .text_color(move || side_text()),
            )
        })
}


/// 内容区（旧 `<main class="content">`：非 home 页有 `.content-header`，
/// `.content-body{padding:8px 28px 28px}`，home 页 `--flush` 无内边距）。
/// 内容区（旧 `<main class="content">`：非 home 页有 `.content-header`，
/// `.content-body{padding:8px 28px 28px}`，home 页 `--flush` 无内边距）。
fn content_area(page: Signal<PageId>) -> View {
    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_col()
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .child(dynamic(move || {
                    let item = page.get();
                    let flush = item == PageId::Home;
                    let mut col = view()
                        .flex_1()
                        .min_h(px(0.0))
                        .flex_col()
                        .overflow_hidden();
                    if !flush {
                        // 旧 `.content-header{padding:18px 28px 12px;gap:12px}` + `h1{20px/600}`
                        col = col.child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(12.0))
                                .pt(px(18.0))
                                .px(px(28.0))
                                .pb(px(12.0))
                                .flex_shrink(0.0)
                                .child(
                                    text(item.label())
                                        .text_size(px(20.0))
                                        .font_weight(FontWeight::SEMIBOLD),
                                ),
                        );
                    }
                    // 旧 `.content-body{padding:8px 28px 28px;flex:1;min-height:0}`；
                    // home 页 `--flush{padding:0;overflow:hidden}`
                    let mut body = view().flex_1().min_h(px(0.0)).overflow_hidden();
                    if !flush {
                        body = body.pt(px(8.0)).px(px(28.0)).pb(px(28.0));
                    }
                    col.child(body.child(page_body(page)))
                })),
        )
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

/// 窗口标题：逐字对齐旧 `src-tauri/tauri.conf.json → app.windows[0].title`。
///
/// ⚠️ 必须在**这里**（`window()` 元素的 `.title(...)`）给：纯 Rust 模式下平台先用
/// `AppOptions.title` 建窗，随后本元素把属性 diff 下发（`shell.rs:571 SetWindowTextW`），
/// 只给 AppOptions 会被 diff 里的空标题清掉（实测 GetWindowText 返回空串）；
/// 走 `Root::main_window(...)` 虽然也能设标题，但平台会改按声明的 default_size +
/// 根布局固有最小尺寸开窗（实测 client 1320×860 pt → 1444×1136 pt，同值也拉不回），
/// 首屏尺寸就偏离旧版了。
pub const WINDOW_TITLE: &str = "科研工具集";

/// 首屏内容尺寸（点）：壳一直用它，`window()` 元素与 `AppOptions.size` 必须同值 ——
/// 只要窗口元素下发了任何属性（比如标题），平台就改按「声明的尺寸 + 根布局固有尺寸」开窗，
/// `AppOptions.size` 不再说话（实测少给这一条，client 从 1320×860 pt 变成 1444×1136 pt）。
pub const WINDOW_W: f32 = 1320.0;
pub const WINDOW_H: f32 = 860.0;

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
    // 旧 Sidebar.tsx：折叠状态是侧栏组件内 state（每次启动都回到「折叠」）
    let sidebar_collapsed = signal(true);
    provide_context(ctx.clone());
    let page = ctx.page;
    let error = ctx.error;
    let collapsed = sidebar_collapsed;
    // 批次 I：全局导航历史播初始帧（侧栏「返回」据此判可用）。
    state::nav_init(page, page.get_untracked());

    let content = move || match state::db_error() {
        Some(message) => view()
            .flex_1()
            .bg(move || app_bg())
            .child(title_strip())
            .child(db_error_page(message.into()))
            .into_element(),
        None => view()
            .flex_1()
            .bg(move || app_bg())
            .text_color(move || side_text())
            .child(title_strip())
            .child(error_banner(error))
            .child(
                view()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(sidebar(page, collapsed))
                    .child(content_area(page)),
            )
            .into_element(),
    };
    app_window()
        .id("main")
        .title(WINDOW_TITLE)
        .attributes(hidden_title_bar())
        .default_size(nsh_core::geometry::Size::new(px(WINDOW_W), px(WINDOW_H)))
        .content(content)
}
