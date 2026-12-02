//! 小工具（旧 React `ToolsPage.tsx` 逐条复刻：入口卡片列表 + 两个子视图）。
//!
//! 旧页结构（`.dsh-tmp/old-src/ToolsPage.tsx` / `IndirectCostCalculatorView.tsx` /
//! `TreeListView.tsx` + `fluent.css`「小工具」段）：
//! - 首页 `.tools-home`：纵向间距 12 的 `.tools-list`（两张 `.tools-card`）+ `.tools-author`
//!   「© Likang」（11px 居中 #888、上下 8）。卡片 = 图标 32×32（`--text-secondary`，旧
//!   `SVG_ICONS.calculator|treelist`，这里用同一段 SVG path 数据交 `svg()` 绘制）+ 标题
//!   （14px/600）+ 右端「打开」主按钮；点击「打开」切到对应子视图（子视图状态常驻本组件）。
//! - 子视图外壳 `.expense-mgmt`：纵向间距 12、填满高度、不整页滚动；工具条 `.expense-toolbar`
//!   （「← 返回」+ 16px/600 页名，页名右让位）。
//! - 间接经费计算器：`.calc-form`「输入参数」+ `.form-grid` 两列 6 个输入（总经费/设备费/
//!   外部协作费 + 三段费率 %，默认 20/15/13）→「计算最大间接经费」→ `.calc-result`
//!   （错误：h3「错误」+ #c62828 文字；结果：h3「计算结果」+「最大间接经费：<strong>x.xx</strong> 万元」）。
//!   算法 = core `indirect_cost::calculate_max_indirect_cost`（二分法，费率传小数）。
//! - 树形列表工具：`.tl-toolbar`（左 创建项目/增加同级/增加子级/多个子级/删除该级，右 导入/导出）
//!   → 错误 `.placeholder-card`（#c62828）→ `.tl-tree`（表头「名称」#f3f3f3/#333 + 行）；
//!   行缩进 8+depth×26、折叠钮 22×20（▸/▾，11px #555，悬停变 --accent）、行内 input 改名；
//!   右键「重命名」菜单（#fff 浮层、圆角 6、阴影、最小宽 100）；「多个子级」弹窗
//!   （宽 420、标题「添加多个标题」、提示「键入标题文本，然后针对每个新标题按 Enter 键(T):」、
//!   多行输入、取消/确定）。导入 = JSON 文件选择 → core `parse_tree_list_json`；
//!   导出 = 保存路径 → core `export_tree_list`（扩展名 json/csv，其余按 xlsx）。
//!
//! 与旧页的差异见 `.dsh-tmp/home-tools-checklist.md`（要点：页眉无图资产；折叠钮点击同时选中
//! 所在行（NSH 无事件 stopPropagation）；「重命名」菜单项只选中该行，不抢输入框焦点）。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use nsh_base::{button, dialog, input};
use nsh_core::element::ImageSrc;
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;

use research_toolset_core::services::indirect_cost;
use research_toolset_core::services::tree_list::{self, TreeListNode};

// ─────────────────────── 旧 fluent.css 令牌（:root 浅色值） ───────────────────────

/// `--bg`
const PAGE_BG: AdaptiveColor = AdaptiveColor::rgb(0xF5F5F5, 0x202020);
/// `--surface`
const SURFACE: AdaptiveColor = AdaptiveColor::rgb(0xFFFFFF, 0x232323);
/// `--border` rgba(0,0,0,.1)（压在白/浅灰上 ≈ #E6E6E6）
const BORDER: AdaptiveColor = AdaptiveColor::rgb(0xE6E6E6, 0x3F3F3F);
/// `--text`
const TEXT: AdaptiveColor = AdaptiveColor::rgb(0x1A1A1A, 0xEDEDED);
/// `--text-secondary`
const TEXT2: AdaptiveColor = AdaptiveColor::rgb(0x555555, 0xB5B5B5);
/// `--text-muted`
const MUTED: AdaptiveColor = AdaptiveColor::rgb(0x888888, 0x9A9A9A);
/// `--accent`
const ACCENT: AdaptiveColor = AdaptiveColor::rgb(0x0078D4, 0x4CA6E8);
/// `button.primary-btn:hover` #005a9e
const ACCENT_DARK: AdaptiveColor = AdaptiveColor::rgb(0x005A9E, 0x2A6FA8);
/// `button.danger-btn` #d13438 / hover #a4262c
const DANGER: AdaptiveColor = AdaptiveColor::rgb(0xD13438, 0xB32F33);
const DANGER_DARK: AdaptiveColor = AdaptiveColor::rgb(0xA4262C, 0x8E2124);
/// `--hover` rgba(0,0,0,.03)
const HOVER_BG: AdaptiveColor = AdaptiveColor::rgb(0xF7F7F7, 0x2A2A2A);
/// `--selected` rgba(0,120,212,.1)（压在白上 ≈ #E6F2FA）
const SELECTED_BG: AdaptiveColor = AdaptiveColor::rgb(0xE6F2FA, 0x1E3A50);
/// `.tl-header` #f3f3f3 / #333333
const THEAD_BG: AdaptiveColor = AdaptiveColor::rgb(0xF3F3F3, 0x2A2A2A);
const THEAD_TEXT: AdaptiveColor = AdaptiveColor::rgb(0x333333, 0xDDDDDD);
/// `.tl-input:hover` rgba(0,0,0,.04) / `:focus` rgba(0,120,212,.08)
const INPUT_HOVER: AdaptiveColor = AdaptiveColor::rgb(0xF5F5F5, 0x2E2E2E);
const INPUT_FOCUS: AdaptiveColor = AdaptiveColor::rgb(0xF1F7FC, 0x1E3A50);
/// 旧页报错文字色 #c62828
const ERROR_TEXT: AdaptiveColor = AdaptiveColor::rgb(0xC62828, 0xF28D8D);
/// 白色（主/危险按钮文字）
const WHITE: AdaptiveColor = AdaptiveColor::rgb(0xFFFFFF, 0xFFFFFF);
/// `--font-size`
const FS: f32 = 12.0;
/// `--font-size-small`
const FS_SMALL: f32 = 11.0;

/// 工具卡片图标（`icons.tsx` SVG_ICONS.calculator，viewBox 0 0 1024 1024、fill=currentColor）。
const ICON_CALC: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" fill="currentColor"><path d="M386.7 0H68.2C30.5 0 0 30.5 0 68.2v318.4c0 37.7 30.5 68.2 68.2 68.2h318.4c37.7 0 68.2-30.5 68.2-68.2V68.2C454.9 30.5 424.3 0 386.7 0z m-17.1 255.9H255.9v113.7H199V255.9H85.3V199H199V85.3h56.9V199h113.7v56.9z m0 0M955.3 0H636.8c-37.7 0-68.2 30.5-68.2 68.2v318.4c0 37.7 30.5 68.2 68.2 68.2h318.4c37.7 0 68.2-30.5 68.2-68.2V68.2c0.1-37.7-30.5-68.2-68.1-68.2z m-17.1 255.9H653.9V199h284.3v56.9z m0 0M386.7 568.6H68.2C30.5 568.6 0 599.2 0 636.8v318.4c0 37.7 30.5 68.2 68.2 68.2h318.4c37.7 0 68.2-30.5 68.2-68.2V636.8c0.1-37.6-30.5-68.2-68.1-68.2z m-38.6 307.9l-40.2 40.2-80.4-80.4-80.5 80.4-40.2-40.2 80.4-80.4-80.4-80.4 40.2-40.2 80.4 80.4 80.4-80.4 40.2 40.2-80.4 80.3 80.5 80.5z m0 0M955.3 568.6H636.8c-37.7 0-68.2 30.5-68.2 68.2v318.4c0 37.7 30.5 68.2 68.2 68.2h318.4c37.7 0 68.2-30.5 68.2-68.2V636.8c0.1-37.6-30.5-68.2-68.1-68.2z m-45.5 312.7H682.3v-56.9h227.4v56.9z m0-113.7H682.3v-56.9h227.4v56.9z m0 0" /></svg>"#;

/// 工具卡片图标（`icons.tsx` SVG_ICONS.treelist）。
const ICON_TREELIST: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" fill="currentColor"><path d="M169.2 833.1h218.9c14.5 0 26.3 14.2 26.3 31.8s-11.8 31.8-26.3 31.8H143c-7 0.1-13.7-3.3-18.7-9.2-5-6-7.8-14.1-7.8-22.5V260.8H90.4c-7 0-13.7-3.4-18.7-9.4S64 237.3 64 228.8V101.9c0-17.7 11.9-32 26.4-32h105c14.6 0 26.4 14.3 26.4 32v126.9c0 8.5-2.8 16.6-7.7 22.6-5 6-11.7 9.4-18.7 9.4h-26.2V494h218.9c14.5 0 26.3 14.2 26.3 31.8s-11.8 31.8-26.3 31.8H169.2v275.5zM303.7 99.9c0-17.7 10.8-32 24.1-32h606.6c13.3 0 24.1 14.3 24.1 32v126.9c0 8.5-2.5 16.6-7 22.6s-10.6 9.4-17 9.4H327.8c-6.4 0-12.5-3.4-17-9.4s-7-14.1-7-22.6V99.9z m175.7 360.4c0-17.7 10.7-32 24.1-32h430.9c13.3 0 24.1 14.3 24.1 32v126.9c0 8.5-2.5 16.6-7 22.6s-10.6 9.3-17 9.3h-431c-6.4 0-12.5-3.3-17-9.3-4.5-6-7.1-14.1-7.1-22.6V460.3z m0 339.2c0-17.6 10.7-32 24.1-32h430.9c13.3 0 24.1 14.3 24.1 32v126.9c0 8.5-2.5 16.6-7 22.6s-10.6 9.4-17 9.3h-431c-6.4 0-12.5-3.3-17.1-9.3-4.5-6-7.1-14.1-7.1-22.6V799.5z m0 0" /></svg>"#;

// ─────────────────────────────── 页内视图 ───────────────────────────────

/// 旧 `ToolsView`：首页 / 间接经费计算器 / 树形列表工具。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sub {
    Home,
    Calc,
    Tree,
}

// ─────────────────────────────── 通用零件 ───────────────────────────────

/// 按钮种类（旧 `button` / `button.primary-btn` / `button.danger-btn`）。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Default,
    Primary,
    Danger,
    /// `.back-btn`（--bg 底、圆角 8）
    Back,
}

/// 旧页按钮（`button{padding:6px 14px;border-radius:4px;font-size:12px}`；
/// primary = --accent 底白字、悬停 #005a9e；danger = #d13438 底白字、悬停 #a4262c；
/// disabled = 半透）。固定高按钮文字垂直居中。
fn btn(
    label: &'static str,
    kind: Kind,
    disabled: impl Fn() -> bool + Clone + 'static,
    on: impl Fn() + 'static,
) -> impl IntoElement {
    let bg = {
        let d = disabled.clone();
        move || match kind {
            Kind::Default | Kind::Back if d() => SURFACE.opacity(0.5),
            Kind::Default | Kind::Back => SURFACE,
            Kind::Primary | Kind::Danger if d() => accent_of(kind).opacity(0.5),
            Kind::Primary => accent_of(kind),
            Kind::Danger => accent_of(kind),
        }
    };
    let hover_bg = {
        let d = disabled.clone();
        move || match kind {
            Kind::Default | Kind::Back if d() => SURFACE,
            Kind::Default | Kind::Back => HOVER_BG,
            Kind::Primary => ACCENT_DARK,
            Kind::Danger => DANGER_DARK,
        }
    };
    let fg = move || match kind {
        Kind::Primary | Kind::Danger => WHITE,
        _ => TEXT,
    };
    button()
        .h(px(28.0))
        .px(px(14.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(match kind {
            Kind::Back => px(8.0),
            _ => px(4.0),
        })
        .border(px(1.0))
        .border_color(move || match kind {
            Kind::Primary => ACCENT,
            Kind::Danger => DANGER,
            _ => BORDER,
        })
        .bg(bg)
        .text_color(fg)
        .disabled(move || disabled())
        .cursor_pointer()
        .hover(|s| s.bg(hover_bg.clone()))
        .active(|s| s.opacity(0.85))
        .on_press(move || on())
        .child(
            text(label)
                .text_size(px(FS))
                .text_color(move || match kind {
                    Kind::Primary | Kind::Danger => WHITE,
                    _ => TEXT,
                }),
        )
}

/// primary/danger 的常态底色（供 `btn` 的 bg 闭包用）。
fn accent_of(kind: Kind) -> AdaptiveColor {
    match kind {
        Kind::Danger => DANGER,
        _ => ACCENT,
    }
}

/// `.expense-toolbar` 的「← 返回」。
fn back_btn(on: impl Fn() + 'static) -> impl IntoElement {
    btn("← 返回", Kind::Back, || false, on)
}

/// `.page-title`（16px/600，旧页工具条内 `margin-right:auto` → 右侧无动作时靠左）。
fn page_title(title: &'static str) -> AnyElement {
    view()
        .flex_1()
        .min_w(px(0.0))
        .child(
            text(title)
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || TEXT),
        )
        .into_element()
}

/// `.list-actions`（横排、间距 8）。
fn actions_group(children: Vec<AnyElement>) -> AnyElement {
    view().flex_row().items_center().flex_wrap().gap_2().child(children).into_element()
}

/// 一个 `.form-group`（上 label、下 input，间距 4）。
fn form_group(
    label: &'static str,
    value: Signal<String>,
    on_change: impl Fn(&str) + 'static,
) -> AnyElement {
    view()
        .gap(px(4.0))
        .child(
            text(label)
                .text_size(px(FS))
                .text_color(move || TEXT2),
        )
        .child(
            input()
                .value(move || value.get().clone())
                .on_change(move |t: &str| on_change(t))
                .w_full()
                .px(px(8.0))
                .py(px(6.0))
                .rounded(px(4.0))
                .border(px(1.0))
                .border_color(move || BORDER)
                .bg(move || SURFACE)
                .text_color(move || TEXT)
                .text_size(px(FS))
                .focus(|s| s.border_color(ACCENT)),
        )
        .into_element()
}

// ─────────────────────────── 间接经费计算器 ───────────────────────────

#[derive(Clone)]
struct CalcState {
    total: Signal<String>,
    equip: Signal<String>,
    external: Signal<String>,
    rate1: Signal<String>,
    rate2: Signal<String>,
    rate3: Signal<String>,
    result: Signal<Option<String>>,
    error: Signal<Option<String>>,
}

/// 旧页 `num()`：去空格后空串 / 非数字 / 非有限值 → None。
fn parse_num(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// 旧页 `calculate()`：六输入全合法才调 core，否则「请输入有效的数字」。
fn run_calc(st: &CalcState) {
    st.error.set(None);
    st.result.set(None);
    let parts = [
        parse_num(&st.total.get()),
        parse_num(&st.equip.get()),
        parse_num(&st.external.get()),
        parse_num(&st.rate1.get()),
        parse_num(&st.rate2.get()),
        parse_num(&st.rate3.get()),
    ];
    if parts.iter().any(|p| p.is_none()) {
        st.error.set(Some("请输入有效的数字".to_string()));
        return;
    }
    let [Some(total), Some(equip), Some(external), Some(r1), Some(r2), Some(r3)] = parts else {
        return;
    };
    // 界面输入为百分数，core 收小数（旧页 `rate1: r1 / 100`）
    let value = indirect_cost::calculate_max_indirect_cost(
        total,
        equip,
        external,
        r1 / 100.0,
        r2 / 100.0,
        r3 / 100.0,
    );
    st.result.set(Some(format!("{value:.2}")));
}

/// 一行 `.form-grid`（1fr 1fr 两等分，列间距 16）。
fn grid_row(left: AnyElement, right: AnyElement) -> AnyElement {
    let cell = |c: AnyElement| {
        view()
            .flex_grow(1.0)
            .flex_shrink(1.0)
            .basis(px(0.0))
            .min_w(px(0.0))
            .child(c)
            .into_element()
    };
    view().flex_row().gap_4().child(cell(left)).child(cell(right)).into_element()
}

/// 计算器子视图（旧 `IndirectCostCalculatorView`）。
fn calculator_view(st: CalcState, on_back: impl Fn() + 'static) -> AnyElement {
    let st_fields = st.clone();
    let st_calc = st.clone();
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        .overflow_hidden()
        // .expense-toolbar
        .child(
            view()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap_2()
                .child(back_btn(on_back))
                .child(page_title("间接经费计算器")),
        )
        // .calc-form
        .child(
            view()
                .flex_shrink(0.0)
                .gap(px(12.0))
                .p_4()
                .rounded(px(8.0))
                .border(px(1.0))
                .border_color(move || BORDER)
                .bg(move || SURFACE)
                .child(
                    text("输入参数")
                        .text_size(px(FS))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || TEXT),
                )
                // .form-grid（两列 1fr/1fr，行列间距 16）
                .child(
                    view()
                        .gap(px(16.0))
                        .child(grid_row(
                            form_group("总经费（万元）:", st_fields.total.clone(), {
                                let s = st_fields.clone();
                                move |t: &str| s.total.set(t.to_string())
                            }),
                            form_group("设备费（万元）:", st_fields.equip.clone(), {
                                let s = st_fields.clone();
                                move |t: &str| s.equip.set(t.to_string())
                            }),
                        ))
                        .child(grid_row(
                            form_group("外部协作费（万元）:", st_fields.external.clone(), {
                                let s = st_fields.clone();
                                move |t: &str| s.external.set(t.to_string())
                            }),
                            form_group("500万元以下比例（%）:", st_fields.rate1.clone(), {
                                let s = st_fields.clone();
                                move |t: &str| s.rate1.set(t.to_string())
                            }),
                        ))
                        .child(grid_row(
                            form_group("500-1000万元比例（%）:", st_fields.rate2.clone(), {
                                let s = st_fields.clone();
                                move |t: &str| s.rate2.set(t.to_string())
                            }),
                            form_group("1000万元以上比例（%）:", st_fields.rate3.clone(), {
                                let s = st_fields.clone();
                                move |t: &str| s.rate3.set(t.to_string())
                            }),
                        )),
                ),
        )
        // 「计算最大间接经费」
        .child(
            view()
                .flex_shrink(0.0)
                .child(btn("计算最大间接经费", Kind::Primary, || false, {
                    let s = st_calc.clone();
                    move || run_calc(&s)
                })),
        )
        // .calc-result
        .child(
            view()
                .flex_shrink(0.0)
                .min_h(px(80.0))
                .gap(px(8.0))
                .p_4()
                .rounded(px(8.0))
                .border(px(1.0))
                .border_color(move || BORDER)
                .bg(move || SURFACE)
                .child(dynamic(move || match st.error.get() {
                    Some(msg) => view()
                        .gap(px(8.0))
                        .child(
                            text("错误")
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || TEXT),
                        )
                        .child(
                            text(SharedString::from(msg))
                                .text_size(px(13.0))
                                .text_color(move || ERROR_TEXT),
                        )
                        .into_element(),
                    None => match st.result.get() {
                        Some(value) => view()
                            .gap(px(8.0))
                            .child(
                                text("计算结果")
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || TEXT),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .child(
                                        text("最大间接经费：")
                                            .text_size(px(13.0))
                                            .text_color(move || TEXT),
                                    )
                                    .child(
                                        text(SharedString::from(value))
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(move || TEXT),
                                    )
                                    .child(
                                        text(" 万元")
                                            .text_size(px(13.0))
                                            .text_color(move || TEXT),
                                    )
                                    .into_element(),
                            )
                            .into_element(),
                        None => view().into_element(),
                    },
                })),
        )
        .into_element()
}

// ─────────────────────────── 树形列表工具 ───────────────────────────

/// 树节点（对齐 core `TreeListNode` 的 name/children，另带稳定 id 作行键，
/// 使改名/局部增删不引发整行重建丢焦点）。
#[derive(Clone, PartialEq, Debug)]
struct Node {
    id: u64,
    name: String,
    children: Vec<Node>,
}

/// 树工具状态（信号打包，逐层传递）。
#[derive(Clone)]
struct TreeCtl {
    tree: Signal<Vec<Node>>,
    /// 选中节点（旧页为路径，这里为节点稳定 id；根/非根由 `is_root` 判定）
    selected: Signal<Option<u64>>,
    /// 折叠节点 id 集（默认全展开）
    collapsed: Signal<Vec<u64>>,
    counter: Arc<AtomicU64>,
    /// 导入/导出错误
    error: Signal<Option<String>>,
    /// 「多个子级」弹窗
    multi_open: Signal<bool>,
    multi_text: Signal<String>,
    /// 右键菜单（页面坐标 x, y + 目标节点）
    menu: Signal<Option<(f32, f32, u64)>>,
}

fn next_id(ctl: &TreeCtl) -> u64 {
    ctl.counter.fetch_add(1, Ordering::Relaxed) + 1
}

fn blank_node(ctl: &TreeCtl, name: &str) -> Node {
    Node { id: next_id(ctl), name: name.to_string(), children: Vec::new() }
}

/// 找节点可变引用。
fn find_mut<'a>(nodes: &'a mut Vec<Node>, id: u64) -> Option<&'a mut Node> {
    for n in nodes.iter_mut() {
        if n.id == id {
            return Some(n);
        }
        if let Some(found) = find_mut(&mut n.children, id) {
            return Some(found);
        }
    }
    None
}

fn has_id(nodes: &[Node], id: u64) -> bool {
    nodes.iter().any(|n| n.id == id)
}

/// 找节点所在兄弟数组及其下标（同级插入 / 删除 / 根判定用）。
fn locate<'a>(nodes: &'a mut Vec<Node>, id: u64) -> Option<(usize, &'a mut Vec<Node>)> {
    if let Some(idx) = nodes.iter().position(|n| n.id == id) {
        return Some((idx, nodes));
    }
    for n in nodes.iter_mut() {
        if let Some(found) = locate(&mut n.children, id) {
            return Some(found);
        }
    }
    None
}

fn toggle_collapsed(ctl: &TreeCtl, id: u64) {
    ctl.collapsed.update(|c| match c.contains(&id) {
        true => c.retain(|x| *x != id),
        false => c.push(id),
    });
}

fn expand(ctl: &TreeCtl, id: u64) {
    ctl.collapsed.update(|c| c.retain(|x| *x != id));
}

/// 旧页 `createRoot`：追加一个根「请输入项目名称」。
fn create_root(ctl: &TreeCtl) {
    let node = blank_node(ctl, "请输入项目名称");
    ctl.tree.update(|roots| roots.push(node));
}

/// 旧页 `addSibling`：非根节点的下一位插入同级（根节点时按钮为禁用态）。
fn add_sibling(ctl: &TreeCtl) {
    let Some(id) = ctl.selected.get() else { return };
    if has_id(&ctl.tree.get(), id) {
        return; // 旧页：`selected.length < 2` 直接返回
    }
    let node = blank_node(ctl, "请输入此级名称");
    ctl.tree.update(|roots| {
        if let Some((idx, siblings)) = locate(roots, id) {
            siblings.insert(idx + 1, node);
        }
    });
}

/// 旧页 `addChild`：给选中节点追加子级并展开父节点。
fn add_child(ctl: &TreeCtl) {
    let Some(id) = ctl.selected.get() else { return };
    let node = blank_node(ctl, "请输入此级名称");
    ctl.tree.update(|roots| {
        if let Some(n) = find_mut(roots, id) {
            n.children.push(node);
        }
    });
    expand(ctl, id);
}

/// 旧页 `confirmMulti`：按行拆分标题批量追加子级（并展开父节点）。
fn add_children(ctl: &TreeCtl, titles: Vec<String>) {
    let Some(id) = ctl.selected.get() else { return };
    let nodes: Vec<Node> = titles
        .into_iter()
        .map(|t| Node { id: next_id(ctl), name: t, children: Vec::new() })
        .collect();
    ctl.tree.update(|roots| {
        if let Some(n) = find_mut(roots, id) {
            n.children.extend(nodes);
        }
    });
    expand(ctl, id);
}

/// 旧页 `deleteSelected`：根节点仅在多根时可删；删除后清空选中。
fn delete_selected(ctl: &TreeCtl) {
    let Some(id) = ctl.selected.get() else { return };
    ctl.tree.update(|roots| {
        if roots.iter().any(|n| n.id == id) {
            if roots.len() > 1 {
                roots.retain(|n| n.id != id);
            }
        } else if let Some((idx, siblings)) = locate(roots, id) {
            siblings.remove(idx);
        }
    });
    ctl.selected.set(None);
}

fn rename(ctl: &TreeCtl, id: u64, name: String) {
    ctl.tree.update(|roots| {
        if let Some(n) = find_mut(roots, id) {
            n.name = name;
        }
    });
}

/// core 树 → 本地树（导入：补发稳定 id）。
fn to_nodes(ctl: &TreeCtl, list: Vec<TreeListNode>) -> Vec<Node> {
    list.into_iter()
        .map(|n| Node { id: next_id(ctl), name: n.name, children: to_nodes(ctl, n.children) })
        .collect()
}

/// 本地树 → core 树（导出）。
fn to_core(nodes: Vec<Node>) -> Vec<TreeListNode> {
    nodes
        .into_iter()
        .map(|n| TreeListNode { name: n.name, children: to_core(n.children) })
        .collect()
}

/// 旧页 `importData`：选 JSON → `parse_tree_list_json` → 覆盖整棵树并清空选中/折叠/错误。
fn import_tree(ctl: TreeCtl) {
    spawn(async move {
        match pick_paths(
            OpenDialog::files()
                .title("导入文件")
                .button_label("导入")
                .filter(FileFilter::new("JSON文件", ["json"])),
        )
        .await
        {
            Ok(Some(paths)) => {
                let Some(path): Option<PathBuf> = paths.into_iter().next() else { return };
                match tree_list::parse_tree_list_json(&path) {
                    Ok(list) => {
                        ctl.tree.set(to_nodes(&ctl, list));
                        ctl.selected.set(None);
                        ctl.collapsed.set(Vec::new());
                        ctl.error.set(None);
                    }
                    Err(e) => ctl.error.set(Some(format!("导入文件时发生错误：{e}"))),
                }
            }
            Ok(None) => {}
            Err(e) => ctl.error.set(Some(format!("导入文件时发生错误：{e}"))),
        }
    });
}

/// 旧页 `exportData`：保存路径（默认名 树形列表.xlsx）→ 按扩展名定格式导出。
fn export_tree(ctl: &TreeCtl) {
    let roots = to_core(ctl.tree.get());
    let ctl = ctl.clone();
    spawn(async move {
        let picked = pick_save_path(
            SaveDialog::new()
                .file_name("树形列表.xlsx")
                .filter(FileFilter::new("Excel文件", ["xlsx"]))
                .filter(FileFilter::new("CSV文件", ["csv"]))
                .filter(FileFilter::new("JSON文件", ["json"])),
        )
        .await;
        match picked {
            Ok(Some(path)) => {
                // 扩展名 json/csv 生效，其余（含无扩展名）按 xlsx（对齐旧页）
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                let format = match ext.as_str() {
                    "json" => "json",
                    "csv" => "csv",
                    _ => "xlsx",
                };
                match tree_list::export_tree_list(&path, &roots, format) {
                    Ok(()) => ctl.error.set(None),
                    Err(e) => ctl.error.set(Some(format!("导出失败：{e}"))),
                }
            }
            Ok(None) => {}
            Err(e) => ctl.error.set(Some(format!("导出失败：{e}"))),
        }
    });
}

/// 一行树节点 + 其子树（折叠时子树移出视图）。行键 = 节点稳定 id。
fn node_row(item: ReadSignal<Node>, depth: usize, ctl: TreeCtl) -> AnyElement {
    let selected = ctl.clone();
    let id = item.get().id;

    // 折叠钮 / 占位（旧 `.tl-expand` 22×20、11px、#555、悬停 --accent）
    let ctl_fold = ctl.clone();
    let ctl_fold_tip = ctl.clone();
    let item_fold = item.clone();
    let ctl_sel = ctl.clone();
    let fold = view()
        .w(px(22.0))
        .h(px(20.0))
        .flex_shrink(0.0)
        .flex_row()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.text_color(ACCENT))
        .on_press(move || {
            ctl_sel.selected.set(Some(id));
            toggle_collapsed(&ctl_fold, id);
        })
        .child(
            text(move || {
                if item_fold.get().children.is_empty() {
                    String::new()
                } else if ctl_fold_tip.collapsed.get().contains(&id) {
                    "▸".to_string()
                } else {
                    "▾".to_string()
                }
            })
            .text_size(px(11.0))
            .text_color(move || TEXT2),
        );

    let ctl_rename = ctl.clone();
    let ctl_press = ctl.clone();
    let ctl_menu = ctl.clone();
    let row = view()
        .flex_row()
        .items_center()
        .pl(px(8.0 + depth as f32 * 26.0))
        .pr(px(10.0))
        .py(px(4.0))
        .cursor_pointer()
        .bg(move || SURFACE)
        .hover(|s| s.bg(HOVER_BG))
        .style_when(move || selected.selected.get() == Some(id), |s| {
            s.bg(SELECTED_BG)
        })
        .on_press(move || ctl_press.selected.set(Some(id)))
        .on_context_menu(move |e: &ContextMenuEvent| {
            ctl_menu.menu.set(Some((e.page_position.x.0, e.page_position.y.0, id)));
        })
        .child(fold)
        .child(
            input()
                .value(move || item.get().name.clone())
                .on_change(move |t: &str| rename(&ctl_rename, id, t.to_string()))
                .flex_1()
                .min_w(px(0.0))
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(3.0))
                .bg(SURFACE.opacity(0.0))
                .text_size(px(FS))
                .text_color(move || TEXT)
                .hover(|s| s.bg(INPUT_HOVER))
                .focus(|s| s.bg(INPUT_FOCUS)),
        );

    let ctl_open = ctl.clone();
    let ctl_rows = ctl.clone();
    let child_depth = depth + 1;
    view()
        .child(row)
        .child(when(
            move || !collapsed_of(&ctl_open, id),
            move || {
                let ctl = ctl_rows.clone();
                each(
                    move || item_children(&item),
                    |n: &Node| n.id,
                    move |child: ReadSignal<Node>, _i| node_row(child, child_depth, ctl.clone()),
                )
            },
        ))
        .into_element()
}

fn collapsed_of(ctl: &TreeCtl, id: u64) -> bool {
    ctl.collapsed.get().contains(&id)
}

fn item_children(item: &ReadSignal<Node>) -> Vec<Node> {
    item.get().children.clone()
}

/// 树工具子视图（旧 `TreeListView`）。
fn tree_view(ctl: TreeCtl, on_back: impl Fn() + 'static) -> AnyElement {
    // 按钮禁用态（旧页 canSibling / canChild / canDelete）
    let dis_sibling = {
        let c = ctl.clone();
        move || match c.selected.get() {
            None => true,
            Some(id) => has_id(&c.tree.get(), id),
        }
    };
    let dis_child = {
        let c = ctl.clone();
        move || c.selected.get().is_none()
    };
    let dis_multi = {
        let c = ctl.clone();
        move || c.selected.get().is_none()
    };
    let dis_delete = {
        let c = ctl.clone();
        move || match c.selected.get() {
            None => true,
            Some(id) => {
                let roots = c.tree.get();
                has_id(&roots, id) && roots.len() <= 1
            }
        }
    };

    let ctl_dyn = ctl.clone();
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        .overflow_hidden()
        // .expense-toolbar
        .child(
            view()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap_2()
                .child(back_btn(on_back))
                .child(page_title("树形列表工具")),
        )
        // .tl-toolbar
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap_2()
                .child(actions_group(vec![
                    btn("创建项目", Kind::Primary, || false, {
                        let c = ctl.clone();
                        move || create_root(&c)
                    })
                    .into_element(),
                    btn("增加同级", Kind::Default, dis_sibling, {
                        let c = ctl.clone();
                        move || add_sibling(&c)
                    })
                    .into_element(),
                    btn("增加子级", Kind::Default, dis_child, {
                        let c = ctl.clone();
                        move || add_child(&c)
                    })
                    .into_element(),
                    btn("多个子级", Kind::Default, dis_multi, {
                        let c = ctl.clone();
                        move || {
                            if c.selected.get().is_some() {
                                c.multi_text.set(String::new());
                                c.multi_open.set(true);
                            }
                        }
                    })
                    .into_element(),
                    btn("删除该级", Kind::Danger, dis_delete, {
                        let c = ctl.clone();
                        move || delete_selected(&c)
                    })
                    .into_element(),
                ]))
                .child(actions_group(vec![
                    btn("导入", Kind::Default, || false, {
                        let c = ctl.clone();
                        move || import_tree(c.clone())
                    })
                    .into_element(),
                    btn("导出", Kind::Primary, || false, {
                        let c = ctl.clone();
                        move || export_tree(&c)
                    })
                    .into_element(),
                ])),
        )
        // 导入/导出错误（旧页 placeholder-card + hint 红字）
        .child(when({
            let c = ctl.clone();
            move || c.error.get().is_some()
        }, {
            let c = ctl.clone();
            move || {
                view()
                    .p_6()
                    .mt_2()
                    .rounded(px(8.0))
                    .border(px(1.0))
                    .border_color(move || BORDER)
                    .bg(move || SURFACE)
                    .child(
                        text(SharedString::from(c.error.get().unwrap_or_default()))
                            .text_size(px(FS))
                            .line_height(px(21.6))
                            .text_color(move || ERROR_TEXT),
                    )
            }
        }))
        // .tl-tree
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .rounded(px(8.0))
                .border(px(1.0))
                .border_color(move || BORDER)
                .bg(move || SURFACE)
                .overflow_hidden()
                .child(
                    scroll()
                        .flex_1()
                        .min_h(px(0.0))
                        .child(
                            view()
                                .px(px(14.0))
                                .py(px(8.0))
                                .border_b(px(1.0))
                                .border_color(move || BORDER)
                                .bg(move || THEAD_BG)
                                .child(
                                    text("名称")
                                        .text_size(px(FS))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(move || THEAD_TEXT),
                                ),
                        )
                        .child(dynamic(move || {
                            let c = ctl_dyn.clone();
                            if c.tree.get().is_empty() {
                                return view()
                                    .items_center()
                                    .p_4()
                                    .child(
                                        text("暂无项目，点击「创建项目」开始")
                                            .text_size(px(FS))
                                            .text_color(move || MUTED)
                                            .text_center(),
                                    )
                                    .into_element();
                            }
                            let items_ctl = c.clone();
                            let rows_ctl = c.clone();
                            each(
                                move || items_ctl.tree.get(),
                                |n: &Node| n.id,
                                move |item: ReadSignal<Node>, _i| {
                                    node_row(item, 0, rows_ctl.clone())
                                },
                            )
                        })),
                ),
        )
        // 「多个子级」弹窗 + 右键菜单
        .child(multi_dialog(ctl.clone()))
        .child(context_menu(ctl))
        .into_element()
}

/// 旧页 `MultiChildDialog`（`.dialog-overlay` + `.dialog-container` 宽 420）。
fn multi_dialog(ctl: TreeCtl) -> AnyElement {
    when(move || ctl.multi_open.get(), {
        let ctl = ctl.clone();
        move || {
            let ctl_ok = ctl.clone();
            let ctl_cancel = ctl.clone();
            let ctl_head = ctl.clone();
            let ctl_body = ctl.clone();
            dialog()
                .on_cancel({
                    let c = ctl.clone();
                    move || c.multi_open.set(false)
                })
                .flex_1()
                .items_center()
                .justify_center()
                .child(
                    view()
                        .absolute()
                        .inset(px(0.0))
                        .bg(rgba(0x00000066))
                        .on_press({
                            let c = ctl.clone();
                            move || c.multi_open.set(false)
                        }),
                )
                .child(
                    view()
                        .w(px(420.0))
                        .rounded(px(8.0))
                        .bg(move || SURFACE)
                        .shadow_lg()
                        .child(
                            // .dialog-header
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .px(px(20.0))
                                .py(px(16.0))
                                .border_b(px(1.0))
                                .border_color(move || BORDER)
                                .child(
                                    text("添加多个标题")
                                        .text_size(px(16.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || TEXT),
                                )
                                .child(
                                    button()
                                        .h(px(24.0))
                                        .px(px(4.0))
                                        .flex_row()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(HOVER_BG))
                                        .on_press({
                                            let c = ctl_head.clone();
                                            move || c.multi_open.set(false)
                                        })
                                        .child(
                                            text("×")
                                                .text_size(px(20.0))
                                                .text_color(move || TEXT),
                                        ),
                                ),
                        )
                        .child(
                            // .dialog-body
                            view()
                                .p_5()
                                .gap(px(8.0))
                                .child(
                                    text("键入标题文本，然后针对每个新标题按 Enter 键(T):")
                                        .text_size(px(FS))
                                        .text_color(move || MUTED),
                                )
                                .child(
                                    input()
                                        .value(move || ctl_body.multi_text.get().clone())
                                        .on_change(move |t: &str| {
                                            ctl_body.multi_text.set(t.to_string())
                                        })
                                        .multiline(true)
                                        .placeholder("标题1\n标题2\n标题3")
                                        .w_full()
                                        .h(px(160.0))
                                        .p_2()
                                        .rounded(px(4.0))
                                        .border(px(1.0))
                                        .border_color(move || BORDER)
                                        .bg(move || SURFACE)
                                        .text_color(move || TEXT)
                                        .text_size(px(FS))
                                        .focus(|s| s.border_color(ACCENT)),
                                ),
                        )
                        .child(
                            // .dialog-footer
                            view()
                                .flex_row()
                                .items_center()
                                .justify_end()
                                .px(px(20.0))
                                .py(px(12.0))
                                .gap_2()
                                .border_t(px(1.0))
                                .border_color(move || BORDER)
                                .child(btn("取消", Kind::Default, || false, {
                                    let c = ctl_cancel.clone();
                                    move || c.multi_open.set(false)
                                }))
                                .child(btn("确定", Kind::Primary, || false, move || {
                                    let titles: Vec<String> = ctl_ok
                                        .multi_text
                                        .get()
                                        .split('\n')
                                        .map(|s| s.trim().to_string())
                                        .filter(|s| !s.is_empty())
                                        .collect();
                                    ctl_ok.multi_open.set(false);
                                    if !titles.is_empty() {
                                        add_children(&ctl_ok, titles);
                                    }
                                })),
                        ),
                )
        }
    })
    .into_element()
}

/// 旧页右键「重命名」菜单（`.tl-menu-backdrop` + `.tl-menu`）。
fn context_menu(ctl: TreeCtl) -> AnyElement {
    dynamic(move || match ctl.menu.get() {
        None => view().into_element(),
        Some((x, y, id)) => view()
            .child(
                view()
                    .absolute()
                    .inset(px(0.0))
                    .bg(rgba(0x00000001))
                    .on_press({
                        let c = ctl.clone();
                        move || c.menu.set(None)
                    })
                    .on_context_menu({
                        let c = ctl.clone();
                        move |_: &ContextMenuEvent| c.menu.set(None)
                    }),
            )
            .child(
                view()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .min_w(px(100.0))
                    .p_1()
                    .rounded(px(6.0))
                    .border(px(1.0))
                    .border_color(move || BORDER)
                    .bg(move || SURFACE)
                    .shadow_md()
                    .child(
                        button()
                            .w_full()
                            .px(px(10.0))
                            .py(px(6.0))
                            .flex_row()
                            .items_center()
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(HOVER_BG))
                            .on_press({
                                let c = ctl.clone();
                                move || {
                                    // 旧页 doRename：选中该行并聚焦行内输入框
                                    // （NSH 无按行 ElementRef 口，聚焦这步未做）
                                    c.selected.set(Some(id));
                                    c.menu.set(None);
                                }
                            })
                            .child(
                                text("重命名")
                                    .text_size(px(FS))
                                    .text_color(move || TEXT),
                            ),
                    ),
            )
            .into_element(),
    })
}

// ─────────────────────────────── 入口卡片列表 ───────────────────────────────

/// 一张工具卡（`.tools-card`：图标 + 名称 + 右端「打开」）。
fn tool_card(icon: &'static str, name: &'static str, open: impl Fn() + 'static) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(18.0))
        .py(px(14.0))
        .rounded(px(8.0))
        .border(px(1.0))
        .border_color(move || BORDER)
        .bg(move || SURFACE)
        .hover(|s| s.border_color(ACCENT))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(
                    svg(ImageSrc::svg_markup(icon))
                        .w(px(32.0))
                        .h(px(32.0))
                        .text_color(move || TEXT2),
                )
                .child(
                    text(name)
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || TEXT),
                ),
        )
        .child(btn("打开", Kind::Primary, || false, open))
        .into_element()
}

/// 小工具首页（旧 `.tools-home`：两张卡 + 「© Likang」）。
fn tools_home(on: impl Fn(Sub) + Clone + 'static) -> AnyElement {
    let on_calc = on.clone();
    let on_tree = on.clone();
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        .child(
            view()
                .flex_shrink(0.0)
                .gap_3()
                .child(tool_card(ICON_CALC, "间接经费计算器", move || on_calc(Sub::Calc)))
                .child(tool_card(ICON_TREELIST, "树形列表工具", move || on_tree(Sub::Tree))),
        )
        .child(
            view()
                .flex_shrink(0.0)
                .items_center()
                .py(px(8.0))
                .child(
                    text("© Likang")
                        .text_size(px(FS_SMALL))
                        .text_color(move || MUTED)
                        .text_center(),
                ),
        )
        .into_element()
}

// ────────────────────────────────── 页面 ──────────────────────────────────

/// 小工具页根组件（子视图状态常驻：切走再切回不丢输入与内存树）。
#[component]
pub fn Page() -> impl IntoElement {
    let sub = signal(Sub::Home);

    // 计算器状态（默认费率对齐旧页 useState("20")/("15")/("13")）
    let calc = CalcState {
        total: signal(String::new()),
        equip: signal(String::new()),
        external: signal(String::new()),
        rate1: signal("20".to_string()),
        rate2: signal("15".to_string()),
        rate3: signal("13".to_string()),
        result: signal(None),
        error: signal(None),
    };

    // 树工具状态（纯内存树，不落库）
    let ctl = TreeCtl {
        tree: signal(Vec::new()),
        selected: signal(None),
        collapsed: signal(Vec::new()),
        counter: Arc::new(AtomicU64::new(0)),
        error: signal(None),
        multi_open: signal(false),
        multi_text: signal(String::new()),
        menu: signal(None),
    };

    let sub_back = sub;
    view()
        .flex_1()
        .min_h(px(0.0))
        .bg(move || PAGE_BG)
        .child(dynamic(move || {
            let back = {
                let s = sub_back;
                move || s.set(Sub::Home)
            };
            match sub.get() {
                Sub::Home => tools_home({
                    let s = sub_back;
                    move |v: Sub| s.set(v)
                }),
                Sub::Calc => calculator_view(calc.clone(), back),
                Sub::Tree => tree_view(ctl.clone(), back),
            }
        }))
}
