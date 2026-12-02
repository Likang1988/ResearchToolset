//! 主页：项目经费概览 + 项目进度概览（旧 React `HomePage.tsx` 逐条复刻）。
//!
//! 旧页结构（`.dsh-tmp/old-src/HomePage.tsx` + `fluent.css`「主页」段）：
//! - 顶部 `.home-header`：高 340px 横幅（旧为 `header.png` 背景图横向拉伸铺满），
//!   左上 24/24 处「科研工具集」标题 28px/700/#111，右上 16/16 处 34×34 刷新按钮
//!   （圆角 6、`--surface-translucent` 底、18px 圆弧刷新图标、`title="刷新"`）。
//! - `.home-grid`：两栏 1fr/1fr、间距 16、内边距 16，并上叠页眉 32px（`margin-top:-32px`）。
//! - 每栏 `.home-col-title`（14px/600/`--text-secondary`，下边距 10）+ `.card.home-col-body`
//!   （`.card` = 透明底 + 1px `--border` + 圆角 8 + 内边距 16，内部滚动）。
//! - 栏内三态：`.home-error`（#d13438 13px）/ `.empty-state`（居中 #888、上下 40、附 11px 引导小字）
//!   / 概览卡片列表 + `.home-hint`（11px 居中 #888、上边距 10，仅非空时出现）。
//! - `.overview-card`：横排、`align-items:stretch`、间距 14、内边距 14×16、下边距 12、
//!   最小高 76、1px 边框、圆角 8、`--surface` 白底、手型、悬停边框变 `--accent`；
//!   左列财务编号（`.ov-financial-code` 16px/700 居中，经费卡 min-width 96 / 进度卡 100）+
//!   1px `#ccc` 竖分隔线 + 右内容。
//! - 经费卡右内容：三个 `.ov-metric`（等分居中：`.ov-label` 13px #888 + `.ov-value` 15px/700，
//!   执行率的「 %」为 `.ov-unit` 13px/400 #555）；金额「x.xx 万元」。
//! - 进度卡右内容：`.progress-tasks` 表（表头 13px #888 + 行 15px/600，列为 1fr/2fr/1fr，
//!   全部居中，行下边 1px 虚线 `--border`，末行无；`code` 为空回退行号，进度两位小数 + 「 %」）。
//! - 卡片 `title` 提示 + 点击跳转：经费 → 项目经费页并预选，进度 → 项目进度页并预选。
//! - 旧页订阅事件总线（项目/预算/支出/甘特变更）自动刷新 → 本壳 `computed` 订阅
//!   `state::touch()`，任何页写库后自动重查；刷新按钮 = `state::refresh()`。
//!
//! 与旧页的差异见 `.dsh-tmp/home-tools-checklist.md`（页眉图无资产 → 渐变横幅；
//! 同步查询 → 无「正在加载主页数据…」瞬态；悬停阴影未画）。

use nsh_base::{button, tooltip};
use nsh_core::prelude::*;

use research_toolset_core::services::home as home_svc;

use crate::state::{self, PageId};

// ───────────────────────── 旧 fluent.css 令牌（:root 浅色值） ─────────────────────────

/// `--bg`
const PAGE_BG: AdaptiveColor = AdaptiveColor::rgb(0xF5F5F5, 0x202020);
/// `--surface`（概览卡片白底）
const SURFACE: AdaptiveColor = AdaptiveColor::rgb(0xFFFFFF, 0x232323);
/// `--border` rgba(0,0,0,.1) 压在 #f5f5f5 上 ≈ #E6E6E6
const BORDER: AdaptiveColor = AdaptiveColor::rgb(0xE6E6E6, 0x3F3F3F);
/// `--text`
const TEXT: AdaptiveColor = AdaptiveColor::rgb(0x1A1A1A, 0xEDEDED);
/// `--text-secondary`
const TEXT2: AdaptiveColor = AdaptiveColor::rgb(0x555555, 0xB5B5B5);
/// `--text-muted`
const MUTED: AdaptiveColor = AdaptiveColor::rgb(0x888888, 0x9A9A9A);
/// `--accent`
const ACCENT: AdaptiveColor = AdaptiveColor::rgb(0x0078D4, 0x4CA6E8);
/// `.home-error` #d13438
const ERROR_RED: AdaptiveColor = AdaptiveColor::rgb(0xD13438, 0xF1707A);
/// `.ov-divider` #ccc
const DIVIDER: AdaptiveColor = AdaptiveColor::rgb(0xCCCCCC, 0x4A4A4A);
/// 页眉标题 #111
const HEADER_TITLE: AdaptiveColor = AdaptiveColor::rgb(0x111111, 0xF0F0F0);
/// `--surface-translucent` rgba(255,255,255,.85)（刷新按钮底）
fn translucent() -> AdaptiveColor {
    AdaptiveColor::new(hsla(1.0, 1.0, 1.0, 0.85), hsla(0.0, 0.0, 0.0, 0.45))
}
/// 透明（末行虚线边框不可见）
const NONE_C: AdaptiveColor = AdaptiveColor::TRANSPARENT;

/// `--font-size`
const FS: f32 = 12.0;
/// `--font-size-small`
const FS_SMALL: f32 = 11.0;
/// `.home-header` 高
const HEADER_H: f32 = 340.0;
/// `.home-grid { margin-top:-32px }`
const OVERLAP: f32 = 32.0;
/// `.home-grid { padding:16px }`
const GRID_PAD: f32 = 16.0;
/// 横幅底色（旧为 header.png，资产不在本分支 → 用同色系渐变等价）
const BANNER_A: AdaptiveColor = AdaptiveColor::rgb(0xDCE9F7, 0x1B2836);
const BANNER_B: AdaptiveColor = AdaptiveColor::rgb(0xF7FAFD, 0x242A31);

// ─────────────────────────────── 视图模型 ───────────────────────────────

/// 经费概览行（对齐 core `FundOverviewItem`）。
#[derive(Clone, PartialEq)]
struct FundRow {
    project_id: i64,
    code: String,
    total_budget: f64,
    total_spent: f64,
    rate: f64,
}

/// 一级任务行（对齐 core `TaskOverviewItem`）。
#[derive(Clone, PartialEq)]
struct TaskRow {
    code: String,
    name: String,
    progress: f64,
}

/// 每项目进度组（对齐 core `ProgressOverviewGroup`）。
#[derive(Clone, PartialEq)]
struct ProgressGroup {
    project_id: i64,
    code: String,
    tasks: Vec<TaskRow>,
}

/// 主页概览快照（含查询错误）。
#[derive(Clone, PartialEq, Default)]
struct Overview {
    funds: Vec<FundRow>,
    progress: Vec<ProgressGroup>,
    error: Option<String>,
}

/// 哪一栏（决定空态文案与卡片类型）。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Column {
    Fund,
    Progress,
}

/// 金额：元 → "x.xx 万元"（旧 `fmtWan`）。
fn fmt_wan(yuan: f64) -> String {
    format!("{:.2} 万元", yuan / 10000.0)
}

/// 一次查询主页概览（`computed` 与刷新按钮共用同一路径）。
fn load_overview() -> Overview {
    match state::db().with(|c| home_svc::home_overview(c).map_err(|e| e.to_string())) {
        Ok(ov) => Overview {
            funds: ov
                .funds
                .into_iter()
                .map(|f| FundRow {
                    project_id: f.project_id,
                    code: f.financial_code.unwrap_or_else(|| "--".to_string()),
                    total_budget: f.total_budget,
                    total_spent: f.total_spent,
                    rate: f.execution_rate,
                })
                .collect(),
            progress: ov
                .progress
                .into_iter()
                .map(|g| ProgressGroup {
                    project_id: g.project_id,
                    code: g.financial_code.unwrap_or_else(|| "--".to_string()),
                    tasks: g
                        .tasks
                        .into_iter()
                        .map(|t| TaskRow { code: t.code, name: t.name, progress: t.progress })
                        .collect(),
                })
                .collect(),
            error: None,
        },
        Err(e) => Overview { error: Some(e), ..Default::default() },
    }
}

// ─────────────────────────────── 页眉 ───────────────────────────────

/// 18px 刷新图标（旧内联 SVG `M20 12a8 8 0 1 1-2.34-5.66M20 4v4h-4`，24 视口 ×0.75）。
fn paint_refresh() -> Painter {
    let c = rgb(0x1A1A1A).to_hsla();
    let mut p = Painter::new().stroke_color(c).line_width(px(2.0));
    // 圆弧：圆心 (9,9) 半径 6，自 0° 顺时针扫到 315°（旧 large-arc 1 sweep 1）
    p = p
        .begin_path()
        .arc(9.0, 9.0, 6.0, 0.0, 5.4978)
        .stroke();
    // 右上折角：(20,4)→(20,8)→(16,8)
    p = p
        .begin_path()
        .move_to(15.0, 3.0)
        .line_to(15.0, 6.0)
        .line_to(12.0, 6.0)
        .stroke();
    p
}

/// 顶部横幅（旧 `.home-header`：340px、圆角无、`header.png` 背景铺满）。
/// 本分支无 header.png 资产，用同色系对角渐变 + 两个半透明圆斑等价替代。
fn header() -> AnyElement {
    view()
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .right(px(0.0))
        .h(px(HEADER_H))
        .relative()
        .overflow_hidden()
        .bg_linear_to_br()
        .gradient_from(move || BANNER_A)
        .gradient_to(move || BANNER_B)
        // 装饰圆斑（等价于旧图的高光区）
        .child(
            view()
                .absolute()
                .right(px(24.0))
                .top(px(40.0))
                .size(px(240.0))
                .rounded(px(999.0))
                .bg(AdaptiveColor::new(
                    hsla(0.578, 1.0, 1.0, 0.35),
                    hsla(0.578, 0.6, 0.6, 0.12),
                )),
        )
        .child(
            view()
                .absolute()
                .right(px(200.0))
                .top(px(150.0))
                .size(px(180.0))
                .rounded(px(999.0))
                .bg(AdaptiveColor::new(
                    hsla(0.578, 1.0, 1.0, 0.25),
                    hsla(0.578, 0.6, 0.6, 0.10),
                )),
        )
        // 「科研工具集」：left 24 / top 24、28px/700、#111
        .child(
            view()
                .absolute()
                .left(px(24.0))
                .top(px(24.0))
                .child(
                    text("科研工具集")
                        .text_size(px(28.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(move || HEADER_TITLE),
                ),
        )
        // 刷新按钮：right 16 / top 16、34×34、圆角 6、半透明白底、18px 图标
        .child(
            view()
                .absolute()
                .right(px(16.0))
                .top(px(16.0))
                .tooltip(tooltip().child(text("刷新")))
                .child(
                    button()
                        .size(px(34.0))
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .bg(move || translucent())
                        .text_color(move || TEXT)
                        .hover(|s| s.bg(move || SURFACE))
                        .active(|s| s.opacity(0.8))
                        .cursor_pointer()
                        .on_press(|| state::refresh())
                        .child(canvas(paint_refresh).w(px(18.0)).h(px(18.0))),
                ),
        )
        .into_element()
}

// ─────────────────────────────── 卡片零件 ───────────────────────────────

/// 1px 竖分隔线（旧 `.ov-divider`：`align-self:stretch`、#ccc）。
fn v_divider() -> AnyElement {
    view()
        .w(px(1.0))
        .flex_shrink(0.0)
        .self_stretch()
        .bg(move || DIVIDER)
        .into_element()
}

/// 卡片左列财务编号（旧 `.ov-financial-code`：16px/700、居中、固定最小宽）。
fn code_col(code: String, min_w: f32) -> AnyElement {
    view()
        .min_w(px(min_w))
        .flex_shrink(0.0)
        .flex_row()
        .items_center()
        .justify_center()
        .child(
            text(SharedString::from(code))
                .text_size(px(16.0))
                .font_weight(FontWeight::BOLD)
                .text_color(move || TEXT)
                .text_center(),
        )
        .into_element()
}

/// `.ov-metric`：上 `.ov-label`（13px #888）、下 `.ov-value`（15px/700）+ 可选 `.ov-unit`。
fn metric(label: &'static str, value: String, unit: &'static str) -> AnyElement {
    view()
        .flex_1()
        .min_w(px(0.0))
        .items_center()
        .gap(px(4.0))
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || MUTED),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .child(
                    text(SharedString::from(value))
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(move || TEXT),
                )
                .when(!unit.is_empty(), |v| {
                    v.child(
                        text(SharedString::from(unit))
                            .text_size(px(13.0))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(move || TEXT2),
                    )
                }),
        )
        .into_element()
}

/// `.overview-card` 外框（横排、竖分隔线、悬停描边、点击跳转、`title` 提示）。
fn overview_card(
    project_id: i64,
    target: PageId,
    code: String,
    code_min_w: f32,
    tip: &'static str,
    body: AnyElement,
) -> AnyElement {
    view()
        .flex_row()
        .items_stretch()
        .gap(px(14.0))
        .px(px(16.0))
        .py(px(14.0))
        .mb(px(12.0))
        .min_h(px(76.0))
        .rounded(px(8.0))
        .border(px(1.0))
        .border_color(move || BORDER)
        .bg(move || SURFACE)
        .hover(|s| s.border_color(move || ACCENT).shadow_sm())
        .active(|s| s.opacity(0.85))
        .cursor_pointer()
        .tooltip(tooltip().child(text(tip)))
        .on_press(move || state::goto_project(target, project_id))
        .child(code_col(code, code_min_w))
        .child(v_divider())
        .child(body)
        .into_element()
}

/// 经费卡右内容：总预算 / 总支出 / 执行率。
fn fund_body(f: &FundRow) -> AnyElement {
    view()
        .flex_row()
        .flex_1()
        .min_w(px(0.0))
        .items_center()
        .child(metric("总预算", fmt_wan(f.total_budget), ""))
        .child(metric("总支出", fmt_wan(f.total_spent), ""))
        .child(metric("执行率", format!("{:.2}", f.rate), " %"))
        .into_element()
}

/// `.progress-head` / `.progress-row` 的一格（列宽比 1fr/2fr/1fr，内容居中，可省略号截断）。
fn task_cell(weight: f32, child: AnyElement) -> AnyElement {
    view()
        .flex_grow(weight)
        .flex_shrink(1.0)
        .basis(px(0.0))
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .justify_center()
        .child(child)
        .into_element()
}

/// `.progress-tasks`：表头 + 一级任务行（行 15px/600、下边 1px 虚线、末行无）。
fn tasks_body(g: &ProgressGroup) -> AnyElement {
    let head_cell = |label: &'static str, w: f32| {
        task_cell(
            w,
            text(label)
                .text_size(px(13.0))
                .text_color(move || MUTED)
                .text_center()
                .truncate()
                .into_element(),
        )
    };
    let head = view()
        .flex_row()
        .items_center()
        .w_full()
        .child(head_cell("任务编码", 1.0))
        .child(head_cell("任务名称", 2.0))
        .child(head_cell("任务进度", 1.0))
        .into_element();

    let n = g.tasks.len();
    let rows: Vec<AnyElement> = g
        .tasks
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let code = if t.code.is_empty() { (i + 1).to_string() } else { t.code.clone() };
            let last = i + 1 == n;
            let cell_text = |s: String, w: f32| {
                task_cell(
                    w,
                    text(SharedString::from(s))
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || TEXT)
                        .text_center()
                        .truncate()
                        .into_element(),
                )
            };
            view()
                .flex_row()
                .items_center()
                .w_full()
                .py(px(4.0))
                .border_b(px(1.0))
                .border_dashed()
                .border_color(move || {
                    if last { NONE_C } else { BORDER }
                })
                .child(cell_text(code, 1.0))
                .child(cell_text(t.name.clone(), 2.0))
                .child(task_cell(
                    1.0,
                    view()
                        .flex_row()
                        .items_center()
                        .child(
                            text(format!("{:.2}", t.progress))
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || TEXT),
                        )
                        .child(
                            text(" %")
                                .text_size(px(13.0))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(move || TEXT2),
                        )
                        .into_element(),
                ))
                .into_element()
        })
        .collect();

    view().flex_1().min_w(px(0.0)).child(head).child(rows).into_element()
}

/// 经费卡（旧 `overview-card fund-card`）。
fn fund_card(f: FundRow) -> AnyElement {
    overview_card(
        f.project_id,
        PageId::Fund,
        f.code.clone(),
        96.0,
        "点击进入项目经费页",
        fund_body(&f),
    )
}

/// 进度卡（旧 `overview-card progress-card`）。
fn progress_card(g: ProgressGroup) -> AnyElement {
    overview_card(
        g.project_id,
        PageId::Progress,
        g.code.clone(),
        100.0,
        "点击进入项目进度页",
        tasks_body(&g),
    )
}

// ─────────────────────────────── 栏与状态 ───────────────────────────────

/// 栏标题（旧 `.home-col-title`：14px/600/#555、下边距 10）。
fn col_title(label: &'static str) -> AnyElement {
    view()
        .flex_shrink(0.0)
        .pb(px(10.0))
        .child(
            text(label)
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || TEXT2),
        )
        .into_element()
}

/// `.home-error`：13px、#d13438、上下 12。
fn error_line(msg: String) -> AnyElement {
    view()
        .py(px(12.0))
        .child(
            text(SharedString::from(msg))
                .text_size(px(13.0))
                .text_color(move || ERROR_RED),
        )
        .into_element()
}

/// `.empty-state`：居中 #888、上下 40，两行（主句 + 11px 引导小字）。
fn empty_block(main: &'static str, sub: &'static str) -> AnyElement {
    view()
        .items_center()
        .py(px(40.0))
        .gap(px(4.0))
        .child(
            text(main)
                .text_size(px(FS))
                .text_color(move || MUTED)
                .text_center(),
        )
        .child(
            text(SharedString::from(sub.to_string()))
                .text_size(px(FS_SMALL))
                .text_color(move || MUTED)
                .text_center(),
        )
        .into_element()
}

/// `.home-hint`：11px 居中 #888、上边距 10。
fn hint_line(msg: &'static str) -> AnyElement {
    view()
        .mt(px(10.0))
        .items_center()
        .child(
            text(msg)
                .text_size(px(FS_SMALL))
                .text_color(move || MUTED)
                .text_center(),
        )
        .into_element()
}

/// 栏体三态（错误 / 空 / 卡片列表 + 引导行）。整块随快照变化重建（与旧页 re-render 同形）。
fn column_body(overview: Memo<Overview>, column: Column) -> AnyElement {
    dynamic(move || {
        let ov = overview.get();
        let mut parts: Vec<AnyElement> = Vec::new();
        if let Some(msg) = ov.error.clone() {
            parts.push(error_line(msg));
            return view().child(parts).into_element();
        }
        let (empty, cards, hint) = match column {
            Column::Fund => (
                ov.funds.is_empty(),
                ov.funds
                    .clone()
                    .into_iter()
                    .map(fund_card)
                    .collect::<Vec<AnyElement>>(),
                "点击卡片进入项目经费页查看详情",
            ),
            Column::Progress => (
                ov.progress.is_empty(),
                ov.progress
                    .clone()
                    .into_iter()
                    .map(progress_card)
                    .collect::<Vec<AnyElement>>(),
                "点击卡片进入项目进度页查看详情",
            ),
        };
        if empty {
            let (main, sub) = match column {
                Column::Fund => ("暂无项目经费信息", "请在「项目清单」中新建项目"),
                Column::Progress => ("暂无项目任务信息", "请在「项目进度」中为项目添加甘特任务"),
            };
            parts.push(empty_block(main, sub));
        } else {
            parts.extend(cards);
            parts.push(hint_line(hint));
        }
        view().child(parts).into_element()
    })
}

/// 一栏：标题 + `.card.home-col-body`（透明底、1px 边框、圆角 8、内边距 16、内部滚动）。
fn column(title: &'static str, overview: Memo<Overview>, column: Column) -> AnyElement {
    view()
        .flex_grow(1.0)
        .flex_shrink(1.0)
        .basis(px(0.0))
        .min_w(px(0.0))
        .min_h(px(0.0))
        .child(col_title(title))
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .p_4()
                .rounded(px(8.0))
                .border(px(1.0))
                .border_color(move || BORDER)
                .child(scroll().flex_1().min_h(px(0.0)).child(column_body(overview, column))),
        )
        .into_element()
}

// ─────────────────────────────── 页面 ───────────────────────────────

/// 主页根组件。
#[component]
pub fn Page() -> impl IntoElement {
    // 旧页事件总线（项目 / 预算 / 支出 / 甘特变更）→ touch 订阅数据版本
    let overview = computed(move || {
        state::touch();
        load_overview()
    });

    let grid_top = HEADER_H - OVERLAP + GRID_PAD; // .home-grid 顶 = 340-32+16（含自身 padding）
    view()
        .flex_1()
        .min_h(px(0.0))
        .relative()
        .overflow_hidden()
        .bg(move || PAGE_BG)
        .child(header())
        .child(
            // `.home-grid`：两栏 1fr/1fr、间距 16、内边距 16，上叠页眉 32px
            view()
                .absolute()
                .left(px(GRID_PAD))
                .right(px(GRID_PAD))
                .top(px(grid_top))
                .bottom(px(GRID_PAD))
                .flex_row()
                .gap_4()
                .child(column("项目经费概览", overview, Column::Fund))
                .child(column("项目进度概览", overview, Column::Progress)),
        )
}
