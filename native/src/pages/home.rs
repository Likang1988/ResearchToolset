//! 主页：项目经费概览卡片网格（上半区）+ 项目任务进度面板（下半区）。
//!
//! 数据 = core `services::home::home_overview`（computed 订阅 `state::touch()`，
//! 任何页面写库后自动重查）。卡片点击 → `state::goto` 跳「项目经费」/「项目进度」。
//! 旧页点击卡片会预选该项目；本壳跳转目前只切页（预选经共享 ctx 传递，见文件尾 TODO）。
//! 进度条按壳内约定手画（view 背景 + 子 view 百分比宽度），不用 nsh_base Progress
//! ——该组件不带任何外观，样式仍需应用给全，等价于手画。

use nsh_base::theme;
use nsh_core::prelude::*;

use research_toolset_core::services::home as home_svc;

use crate::state::{self, PageId};
use crate::ui;

/// 经费概览行（对齐 core FundOverviewItem；core 结构缺 PartialEq，
/// signal/computed 要求，故在页面侧建视图模型）。
#[derive(Clone, PartialEq)]
struct FundRow {
    project_id: i64,
    code: String,
    total_budget: f64,
    total_spent: f64,
    rate: f64,
}

/// 单条一级任务（对齐 core TaskOverviewItem）。
#[derive(Clone, PartialEq)]
struct TaskRow {
    code: String,
    name: String,
    progress: f64,
}

/// 每项目进度组（对齐 core ProgressOverviewGroup；`avg` = 组内任务完成度平均）。
#[derive(Clone, PartialEq)]
struct ProgressGroup {
    project_id: i64,
    code: String,
    tasks: Vec<TaskRow>,
    avg: f64,
}

/// 主页概览快照（含查询错误信息，渲染期展示）。
#[derive(Clone, PartialEq, Default)]
struct Overview {
    funds: Vec<FundRow>,
    progress: Vec<ProgressGroup>,
    error: Option<String>,
}

/// 金额格式化：元 → "x.xx 万元"（对齐旧页 fmtWan）。
fn fmt_wan(yuan: f64) -> String {
    format!("{:.2} 万元", yuan / 10000.0)
}

/// 一次查询主页概览（computed 与手动刷新共用）。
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
                .map(|g| {
                    let tasks: Vec<TaskRow> = g
                        .tasks
                        .into_iter()
                        .map(|t| TaskRow {
                            code: t.code,
                            name: t.name,
                            progress: t.progress,
                        })
                        .collect();
                    let avg = if tasks.is_empty() {
                        0.0
                    } else {
                        tasks.iter().map(|t| t.progress).sum::<f64>() / tasks.len() as f64
                    };
                    ProgressGroup {
                        project_id: g.project_id,
                        code: g.financial_code.unwrap_or_else(|| "--".to_string()),
                        tasks,
                        avg,
                    }
                })
                .collect(),
            error: None,
        },
        Err(e) => Overview {
            error: Some(e),
            ..Default::default()
        },
    }
}

/// 手画进度条：muted 轨道 + primary 指示条（宽度 = 百分比，clamp 0..100）。
fn progress_bar(percent: impl Fn() -> f32 + 'static) -> AnyElement {
    view()
        .h(px(6.0))
        .rounded(px(3.0))
        .overflow_hidden()
        .bg(move || theme().muted)
        .child(
            view()
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(move || theme().primary)
                .w(move || percentage(percent().clamp(0.0, 100.0) / 100.0)),
        )
        .into_element()
}

/// 指标行：左灰标签、右数值。
fn metric(label: &'static str, value: impl Fn() -> String + 'static) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            text(label)
                .text_size(px(12.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(value)
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
}

/// 1px 分隔线。
fn divider() -> impl IntoElement {
    view().h(px(1.0)).bg(move || theme().border)
}

/// 区域小标题。
fn section_title(label: &'static str) -> impl IntoElement {
    text(label)
        .text_size(px(15.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || theme().foreground)
}

/// 查询失败提示（红字）。
fn error_line(msg: String) -> impl IntoElement {
    text(msg)
        .text_size(px(13.0))
        .text_color(move || theme().destructive)
}

/// 空状态（区体内联两行：主句 + 引导小字）。
fn empty_block(main: &'static str, sub: &'static str) -> impl IntoElement {
    view()
        .items_center()
        .gap_1()
        .py(px(32.0))
        .child(
            text(main)
                .text_size(px(13.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(sub)
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
}

/// 底部引导小字（「点击卡片进入…页查看详情」）。
fn hint_line(msg: &'static str) -> impl IntoElement {
    text(msg)
        .text_size(px(12.0))
        .text_color(move || theme().muted_foreground)
}

/// 经费概览卡（每项目一张）：财务编号 / 总预算 / 总支出 / 执行率 + 进度条。
/// 点击 → 项目经费页。
fn fund_card(item: ReadSignal<FundRow>) -> impl IntoElement {
    let id = item.get().project_id;
    view()
        .min_w(px(236.0))
        .flex_grow(1.0)
        .max_w(px(420.0))
        .p_4()
        .gap_2()
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .hover(|s| s.bg(move || theme().accent))
        .active(|s| s.opacity(0.85))
        .cursor_pointer()
        .on_press(move || {
            state::goto_project(PageId::Fund, id);
        })
        .child(
            text(move || item.get().code.clone())
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
        )
        .child(divider())
        .child(metric("总预算", move || fmt_wan(item.get().total_budget)))
        .child(metric("总支出", move || fmt_wan(item.get().total_spent)))
        .child(metric("执行率", move || {
            format!("{:.2} %", item.get().rate)
        }))
        .child(progress_bar(move || item.get().rate as f32))
}

/// 进度概览卡（每项目一张）：财务编号 + 里程碑数/平均完成度 + 一级任务明细。
/// 点击 → 项目进度页。
fn progress_card(item: ReadSignal<ProgressGroup>) -> impl IntoElement {
    let id = item.get().project_id;
    view()
        .min_w(px(300.0))
        .flex_grow(1.0)
        .max_w(px(560.0))
        .p_4()
        .gap_2()
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .hover(|s| s.bg(move || theme().accent))
        .active(|s| s.opacity(0.85))
        .cursor_pointer()
        .on_press(move || {
            state::goto_project(PageId::Progress, id);
        })
        .child(
            text(move || item.get().code.clone())
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
        )
        .child(divider())
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(text(move || {
                    format!("{} 个里程碑", item.get().tasks.len())
                }).text_size(px(12.5)).text_color(move || theme().muted_foreground))
                .child(text(move || {
                    format!("平均完成度 {:.2} %", item.get().avg)
                }).text_size(px(12.5)).text_color(move || theme().muted_foreground)),
        )
        .child(progress_bar(move || item.get().avg as f32))
        .child(each(
            move || item.get().tasks.clone(),
            |t: &TaskRow| (t.code.clone(), t.name.clone()),
            |task: ReadSignal<TaskRow>, _i| {
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .pt(px(2.0))
                    .child(
                        text(move || task.get().code.clone())
                            .text_size(px(12.5))
                            .text_color(move || theme().muted_foreground)
                            .w(px(48.0))
                            .flex_shrink_0()
                            .truncate(),
                    )
                    .child(
                        text(move || task.get().name.clone())
                            .text_size(px(13.5))
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate(),
                    )
                    .child(
                        text(move || {
                            format!("{:.2} %", task.get().progress)
                        })
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground)
                        .w(px(72.0))
                        .flex_shrink_0(),
                    )
            },
        ))
}

/// 主页根组件。
#[component]
pub fn Page() -> impl IntoElement {
    let overview = computed(move || {
        state::touch();
        load_overview()
    });

    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(ui::page_header("主页", "项目经费与任务进度概览"))
                .child(ui::ghost_button("刷新", || state::refresh())),
        )
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .gap_4()
                .child(section_body(
                    "项目经费概览",
                    overview,
                    |ov: &Overview| ov.funds.is_empty(),
                    "暂无项目经费信息",
                    "请在「项目清单」中新建项目",
                    "点击卡片进入项目经费页查看详情",
                    |ov: Overview| {
                        each(
                            move || ov.funds.clone(),
                            |f: &FundRow| f.project_id,
                            |item: ReadSignal<FundRow>, _i| fund_card(item),
                        )
                    },
                ))
                .child(section_body(
                    "项目进度概览",
                    overview,
                    |ov: &Overview| ov.progress.is_empty(),
                    "暂无项目任务信息",
                    "请在「项目进度」中为项目添加甘特任务",
                    "点击卡片进入项目进度页查看详情",
                    |ov: Overview| {
                        each(
                            move || ov.progress.clone(),
                            |g: &ProgressGroup| g.project_id,
                            |item: ReadSignal<ProgressGroup>, _i| progress_card(item),
                        )
                    },
                )),
        )
}

/// 一个区域（标题 + 卡片容器）：错误 / 空态 / 卡片网格三态。
///
/// `empty` 判定空态；`cards` 收到快照的拥有权副本，在 `dynamic` 闭包内调用
/// （每次快照变化重建整区；本区无输入框，重建代价可接受）。
fn section_body<C>(
    title: &'static str,
    overview: Memo<Overview>,
    empty: fn(&Overview) -> bool,
    empty_main: &'static str,
    empty_sub: &'static str,
    hint: &'static str,
    cards: C,
) -> impl IntoElement
where
    C: Fn(Overview) -> AnyElement + 'static,
{
    ui::card()
        .p_4()
        .gap_3()
        .child(section_title(title))
        .child(dynamic(move || {
            let ov = overview.get();
            if let Some(msg) = ov.error.clone() {
                return error_line(msg).into_element();
            }
            if empty(&ov) {
                return empty_block(empty_main, empty_sub).into_element();
            }
            view()
                .gap_3()
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_3()
                        .child(cards(ov.clone())),
                )
                .child(hint_line(hint))
                .into_element()
        }))
}
