//! 项目经费页：项目选择器 + 三级预算树（总预算 / 年度预算 / 10 科目子项）
//! + 执行率进度条 + 支出分布饼图 + 支出管理（增删改、凭证附件、批量导入、预算导出）。
//!
//! 单位口径（与 core 保持一致）：
//! - `budgets.total_amount` / `spent_amount` / `budget_items.amount` = 万元
//! - `expenses.amount` = 元；`BudgetUsage.total_spent` / `category_spent` 也是元，
//!   本页统一折成万元再展示
//!
//! 布局：顶部「项目选择器 + 工具栏」+「预算汇总条」，左侧预算树，
//! 右侧上饼图（类别 / 时间二视图）、下当前选中年度的支出表。

use std::rc::Rc;

use nsh_base::plot::{SliceClass, pie, plot};
use nsh_base::{
    alert_dialog, button, dialog, input, select, theme, SelectItem, SelectValue,
};
use nsh_core::element::{RowAccessor, Rows};
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use research_toolset_core::DbError;
use research_toolset_core::attachments::{AttachmentContext, AttachmentKind};
use research_toolset_core::excel::{
    BudgetExportCategory, BudgetExportConfig, BudgetExportData, ParsedExpense,
};
use research_toolset_core::models::{BudgetCategory, Expense};
use research_toolset_core::services::{budget, expense, project};
use rusqlite::{Connection, OptionalExtension};

use crate::state;

/// 10 个预算科目（与 core 的固定顺序一致，展示用中文 label）。
const CATS: [BudgetCategory; 10] = BudgetCategory::ALL;

// ───────────────────────────── 视图模型 ─────────────────────────────
//
// core 的返回类型大多没有 PartialEq，进不了 signal / computed；这里做一层可比较的
// 镜像，顺带补上页面自有字段（折叠态、凭证缺失态）。

#[derive(Clone, PartialEq)]
struct ProjectVm {
    id: i64,
    name: String,
    /// 财务编号（无则空串）
    code: String,
}

#[derive(Clone, PartialEq)]
struct ItemVm {
    category: String,
    /// 万元
    amount: f64,
    /// 万元
    spent: f64,
}

#[derive(Clone, PartialEq)]
struct NodeVm {
    id: i64,
    year: Option<i64>,
    total: f64,
    spent: f64,
    items: Vec<ItemVm>,
}

#[derive(Clone, PartialEq, Default)]
struct TreeVm {
    total: Option<NodeVm>,
    annual: Vec<NodeVm>,
}

#[derive(Clone, PartialEq, Default)]
struct UsageVm {
    /// 万元
    total_budget: f64,
    /// 万元（core 给的是元）
    total_spent: f64,
    /// (中文 label, 万元)
    cats: Vec<(String, f64)>,
}

#[derive(Clone, PartialEq)]
struct ExpenseVm {
    id: i64,
    budget_id: i64,
    category: String,
    content: String,
    specification: Option<String>,
    supplier: Option<String>,
    /// 元
    amount: f64,
    date: Option<String>,
    remarks: Option<String>,
    voucher: Option<String>,
    /// 凭证文件已被程序外删除
    missing: bool,
}

#[derive(Clone, PartialEq)]
struct PieVm {
    label: String,
    /// 万元
    value: f64,
}

#[derive(Clone, PartialEq)]
struct CatRow {
    id: i64,
    year: Option<i64>,
    content: String,
    date: Option<String>,
    /// 元
    amount: Option<f64>,
    supplier: Option<String>,
    remarks: Option<String>,
    voucher: Option<String>,
}

#[derive(Clone, PartialEq)]
struct CatDetail {
    node_id: i64,
    category: String,
    /// None = 跨全部年度（总预算科目行）
    budget_id: Option<i64>,
    amount: f64,
    spent: f64,
    rows: Vec<CatRow>,
}

#[derive(Clone, PartialEq, Default)]
struct BudgetForm {
    /// Some = 编辑既有预算；None = 新增年度预算
    id: Option<i64>,
    /// true = 年度预算，false = 总预算
    annual: bool,
    year: String,
    total: String,
    /// 10 个科目金额（万元，文本）
    items: Vec<String>,
}

#[derive(Clone, PartialEq, Default)]
struct ExpenseForm {
    id: Option<i64>,
    budget_id: i64,
    year_label: String,
    category: String,
    content: String,
    specification: String,
    supplier: String,
    /// 元
    amount: String,
    date: String,
    remarks: String,
    voucher: Option<String>,
}

#[derive(Clone, PartialEq)]
struct ImportState {
    project_id: i64,
    budget_id: i64,
    year_label: String,
    rows: Vec<ParsedExpense>,
}

#[derive(Clone, PartialEq)]
struct ExportState {
    project_id: i64,
    project_name: String,
    /// 万元
    total_amount: f64,
    /// (中文 label, 万元)
    cats: Vec<(String, f64)>,
    year_count: usize,
    wan: bool,
    year_detail: bool,
}

#[derive(Clone, PartialEq)]
struct DeleteTarget {
    id: i64,
    project_id: i64,
    is_total: bool,
    label: String,
}

#[derive(Clone, PartialEq)]
enum Dlg {
    Budget(BudgetForm),
    Expense(ExpenseForm),
    Category(CatDetail),
    Import(ImportState),
    Export(ExportState),
    Delete(DeleteTarget),
}

// ───────────────────────────── 小工具 ─────────────────────────────

fn fmt_wan(v: f64) -> String {
    if v.abs() < 0.005 {
        "0".to_string()
    } else {
        format!("{v:.2}")
    }
}

fn fmt_yuan(v: f64) -> String {
    format!("{v:.2}")
}

/// 执行率（百分数，一位小数）；预算额非正记 0。
fn rate_pct(total: f64, spent: f64) -> f64 {
    if total > 0.0 {
        ((spent / total) * 1000.0).round() / 10.0
    } else {
        0.0
    }
}

fn rate_color(pct: f64) -> AdaptiveColor {
    if pct >= 100.0 {
        theme().destructive
    } else if pct >= 80.0 {
        theme().chart_4
    } else {
        theme().primary
    }
}

fn chart_class(i: usize) -> &'static str {
    match i % 5 {
        0 => "fill-chart-1",
        1 => "fill-chart-2",
        2 => "fill-chart-3",
        3 => "fill-chart-4",
        _ => "fill-chart-5",
    }
}

fn chart_color(i: usize) -> AdaptiveColor {
    match i % 5 {
        0 => theme().chart_1,
        1 => theme().chart_2,
        2 => theme().chart_3,
        3 => theme().chart_4,
        _ => theme().chart_5,
    }
}

/// 文本 → f64（空串按 0，容忍千分位逗号）。
fn parse_amount(text: &str) -> Option<f64> {
    let t = text.trim().replace(',', "");
    if t.is_empty() {
        return Some(0.0);
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn year_of(date: Option<&str>) -> String {
    date.and_then(|d| d.split('-').next())
        .filter(|s| s.len() == 4)
        .unwrap_or("未知")
        .to_string()
}

fn month_of(date: Option<&str>) -> String {
    let mut parts = date.unwrap_or("").split('-');
    let (Some(_y), Some(m)) = (parts.next(), parts.next()) else {
        return "未知".to_string();
    };
    match m.parse::<u32>() {
        Ok(m) if (1..=12).contains(&m) => format!("{m}月"),
        _ => "未知".to_string(),
    }
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn this_year() -> String {
    chrono::Local::now().format("%Y").to_string()
}

fn xlsx_filter() -> FileFilter {
    FileFilter::new("Excel 工作簿", ["xlsx"])
}

fn trim_opt(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// 读库：失败顺带弹错误横幅（`state::report_error`）。
fn read_db<T>(what: &str, f: impl FnOnce(&Connection) -> Result<T, DbError>) -> Option<T> {
    match state::db().with(|c| f(c).map_err(|e| e.to_string())) {
        Ok(v) => Some(v),
        Err(e) => {
            state::report_error(format!("{what}：{e}"));
            None
        }
    }
}

/// 写库：成功后 `state::refresh()` 令所有查询失效重算。
fn write_db<T>(what: &str, f: impl FnOnce(&Connection) -> Result<T, DbError>) -> Option<T> {
    let out = read_db(what, f);
    if out.is_some() {
        state::refresh();
    }
    out
}

fn node_vm(n: &budget::BudgetNode) -> NodeVm {
    NodeVm {
        id: n.id,
        year: n.year,
        total: n.total_amount,
        spent: n.spent_amount,
        items: n
            .items
            .iter()
            .map(|i| ItemVm {
                category: i.category.clone(),
                amount: i.amount,
                spent: i.spent_amount,
            })
            .collect(),
    }
}

fn tree_vm(t: &budget::BudgetTree) -> TreeVm {
    TreeVm {
        total: t.total_budget.as_ref().map(node_vm),
        annual: t.annual_budgets.iter().map(node_vm).collect(),
    }
}

fn expense_vm(e: &Expense, missing: bool) -> ExpenseVm {
    ExpenseVm {
        id: e.id,
        budget_id: e.budget_id,
        category: e.category.clone(),
        content: e.content.clone(),
        specification: e.specification.clone(),
        supplier: e.supplier.clone(),
        amount: e.amount.unwrap_or(0.0),
        date: e.date.clone(),
        remarks: e.remarks.clone(),
        voucher: e.voucher_path.clone(),
        missing,
    }
}

/// 按 10 科目固定顺序取金额文本（core 的 detail 已按序返回，这里仍按 label 匹配兜底）。
fn ordered_amounts(items: &[budget::BudgetItemInput]) -> Vec<String> {
    CATS.iter()
        .map(|c| {
            items
                .iter()
                .find(|i| i.category == c.label())
                .map(|i| fmt_wan(i.amount))
                .unwrap_or_default()
        })
        .collect()
}

fn empty_annual_form() -> BudgetForm {
    BudgetForm {
        id: None,
        annual: true,
        year: this_year(),
        total: String::new(),
        items: (0..10).map(|_| String::new()).collect(),
    }
}

fn items_of(form: &BudgetForm) -> Result<(f64, Vec<budget::BudgetItemInput>), String> {
    let total = parse_amount(&form.total).ok_or_else(|| format!("预算额无效：{}", form.total))?;
    let mut items = Vec::with_capacity(10);
    for (i, c) in CATS.iter().enumerate() {
        let text = form.items.get(i).map(String::as_str).unwrap_or("");
        let amount =
            parse_amount(text).ok_or_else(|| format!("「{}」金额无效：{text}", c.label()))?;
        items.push(budget::BudgetItemInput {
            category: c.label().to_string(),
            amount,
        });
    }
    Ok((total, items))
}

fn expense_input(f: &ExpenseForm, project_id: i64) -> Result<expense::ExpenseInput, String> {
    let content = f.content.trim().to_string();
    if content.is_empty() {
        return Err("开支内容为必填项".to_string());
    }
    if chrono::NaiveDate::parse_from_str(&f.date, "%Y-%m-%d").is_err() {
        return Err(format!("报账日期格式应为 YYYY-MM-DD（当前：{}）", f.date));
    }
    let amount = parse_amount(&f.amount).ok_or_else(|| format!("报账金额无效：{}", f.amount))?;
    if amount <= 0.0 {
        return Err("报账金额需大于 0".to_string());
    }
    Ok(expense::ExpenseInput {
        project_id,
        budget_id: f.budget_id,
        category: f.category.clone(),
        content,
        specification: trim_opt(&f.specification),
        supplier: trim_opt(&f.supplier),
        amount,
        date: f.date.clone(),
        remarks: trim_opt(&f.remarks),
        voucher_path: f.voucher.clone(),
    })
}

/// 查支出所属预算的项目（凭证路径与日志用）。
fn budget_project(conn: &Connection, budget_id: i64) -> Result<i64, DbError> {
    Ok(conn
        .query_row(
            "SELECT project_id FROM budgets WHERE id = ?1",
            [budget_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(-1))
}

/// 查项目的财务编号。
fn project_code(conn: &Connection, project_id: i64) -> Result<Option<String>, DbError> {
    Ok(conn
        .query_row(
            "SELECT financial_code FROM projects WHERE id = ?1",
            [project_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

// ───────────────────────────── 皮层积木 ─────────────────────────────

/// 上标签 + 下控件的表单行。
fn f_row(label: &'static str, field: impl IntoElement) -> View {
    view()
        .gap(px(3.0))
        .child(
            text(label)
                .text_size(px(12.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(field)
}

/// 读写 Signal<F> 某个字段的文本行（受控 input）。
fn field_row<F: Clone + PartialEq + 'static>(
    form: Signal<F>,
    label: &'static str,
    placeholder: &'static str,
    numeric: bool,
    get: impl Fn(&F) -> String + 'static,
    set: impl Fn(&mut F, String) + 'static,
) -> View {
    let value = computed(move || get(&form.get()));
    let mut el = input()
        .value(move || value.get())
        .placeholder(placeholder)
        .on_change(move |text: &str| {
            let owned = text.to_string();
            form.update(|f| set(f, owned));
        })
        .text_size(px(13.5))
        .px_2()
        .py(px(5.0))
        .h(px(32.0))
        .w_full()
        .rounded(move || theme().radius)
        .bg(move || theme().input)
        .text_color(move || theme().foreground);
    if numeric {
        el = el.keyboard_type(KeyboardType::Decimal);
    }
    f_row(label, el)
}

/// 类别下拉（10 科目）。
fn category_select<F: Clone + PartialEq + 'static>(
    form: Signal<F>,
    get: impl Fn(&F) -> String + 'static,
    set: impl Fn(&mut F, String) + 'static,
) -> View {
    let items = move || {
        CATS.iter()
            .map(|c| SelectItem::new(c.label(), c.label()))
            .collect::<Vec<_>>()
    };
    f_row(
        "费用类别",
        select()
            .items(items)
            .value(move || {
                SelectValue::Controlled(Some(SharedString::from(get(&form.get()))))
            })
            .h(px(32.0))
            .on_change(move |v: &Option<SharedString>| {
                if let Some(v) = v {
                    let owned = v.to_string();
                    form.update(|f| set(f, owned));
                }
            }),
    )
}

/// 工具栏按钮（次级底 + 四边框）。
fn tool_button(label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .px_3()
        .h(px(32.0))
        .rounded(move || theme().radius)
        .bg(move || theme().secondary)
        .border(px(1.0))
        .border_color(move || theme().border)
        .flex_row()
        .items_center()
        .hover(|s| s.bg(move || theme().accent))
        .active(|s| s.opacity(0.8))
        .on_press(move || on_press())
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().secondary_foreground),
        )
}

fn solid_button(label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .px_3()
        .h(px(32.0))
        .rounded(move || theme().radius)
        .bg(move || theme().primary)
        .flex_row()
        .items_center()
        .active(|s| s.opacity(0.85))
        .on_press(move || on_press())
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().primary_foreground),
        )
}

fn danger_solid_button(label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .px_3()
        .h(px(32.0))
        .rounded(move || theme().radius)
        .bg(move || theme().destructive)
        .flex_row()
        .items_center()
        .active(|s| s.opacity(0.85))
        .on_press(move || on_press())
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(hsla(1.0, 1.0, 1.0, 1.0)),
        )
}

/// 行内弱色文字按钮（表格操作用）。
fn link_button(label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .px(px(4.0))
        .py(px(2.0))
        .rounded(move || theme().radius)
        .hover(|s| s.bg(move || theme().accent))
        .on_press(move || on_press())
        .child(
            text(label)
                .text_size(px(12.5))
                .text_color(move || theme().primary),
        )
}

/// 自绘勾选框（不依赖图标资源；勾选态由调用方闭包给）。
fn check_box<C>(checked: C, on_toggle: impl Fn(bool) + 'static) -> AnyElement
where
    C: Fn() -> bool + Clone + 'static,
{
    button()
        .w(px(20.0))
        .h(px(20.0))
        .flex_shrink_0()
        .rounded(px(4.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg({
            let checked = checked.clone();
            move || if checked() { theme().primary } else { theme().background }
        })
        .flex_row()
        .items_center()
        .justify_center()
        .on_press({
            let checked = checked.clone();
            move || on_toggle(!checked())
        })
        .child({
            let checked = checked;
            text(move || if checked() { "✓" } else { "" })
                .text_size(px(12.0))
                .text_color(move || theme().primary_foreground)
        })
        .into_element()
}

/// 执行率：进度条 + 百分比。
fn rate_bar(pct: f64) -> View {
    let fill = (pct / 100.0).clamp(0.0, 1.0) as f32;
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h(px(6.0))
                .rounded(px(3.0))
                .overflow_hidden()
                .bg(move || theme().muted)
                .child(
                    view()
                        .h_full()
                        .w(percentage(fill))
                        .rounded(px(3.0))
                        .bg(move || rate_color(pct)),
                ),
        )
        .child(
            text(format!("{pct:.1}%"))
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
}

fn head_cell(label: &'static str, width: f32, right: bool) -> View {
    view()
        .w(px(width))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .when(right, |v| v.justify_end())
        .child(
            text(label)
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().muted_foreground),
        )
}

fn cell(value: impl IntoReactive<SharedString> + 'static, width: f32, right: bool) -> View {
    view()
        .w(px(width))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .overflow_hidden()
        .when(right, |v| v.justify_end())
        .child(
            text(value)
                .truncate()
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
}

fn band(label: impl IntoReactive<SharedString>, width: f32) -> View {
    view()
        .w(px(width))
        .flex_row()
        .items_center()
        .child(
            text(label)
                .truncate()
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
}

fn divider() -> AnyElement {
    view()
        .h(px(1.0))
        .flex_shrink_0()
        .bg(move || theme().border)
        .into_element()
}

fn muted_note(value: impl IntoReactive<SharedString>) -> View {
    view().child(
        text(value)
            .text_size(px(12.5))
            .text_color(move || theme().muted_foreground),
    )
}

/// 空态（区块内居中）。
fn blank(value: impl IntoReactive<SharedString>) -> View {
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .py_6()
        .child(
            text(value)
                .text_size(px(13.5))
                .text_color(move || theme().muted_foreground),
        )
}

/// 弹窗皮层：遮罩 + 居中卡片（dialog 自身无外观）。
fn modal(
    title: &'static str,
    width: f32,
    open: Signal<Option<Dlg>>,
    pick: impl Fn(&Dlg) -> bool + 'static,
    body: impl Fn(Signal<Option<Dlg>>, Dlg) -> View + 'static,
) -> AnyElement {
    when(
        move || open.get().as_ref().is_some_and(&pick),
        move || -> AnyElement {
            let Some(d) = open.get() else {
                return view().into_element();
            };
            dialog()
                .label(title)
                .animation(ModalAnimation::Fade)
                .on_cancel(move || open.set(None))
                .flex_row()
                .items_center()
                .justify_center()
                .child(
                    view()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x0000_0066))
                        .on_press(move || open.set(None)),
                )
                .child(
                    view()
                        .w(px(width))
                        .max_h(percentage(0.86))
                        .gap_3()
                        .p_5()
                        .rounded(move || theme().radius)
                        .bg(move || theme().card)
                        .text_color(move || theme().card_foreground)
                        .border(px(1.0))
                        .border_color(move || theme().border)
                        .overflow_hidden()
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .flex_shrink_0()
                                .child(
                                    text(title)
                                        .text_size(px(16.0))
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(link_button("关闭", move || open.set(None))),
                        )
                        .child(body(open, d)),
                )
                .into_element()
        },
    )
    .into_element()
}

fn footer(children: Vec<AnyElement>) -> View {
    view()
        .flex_row()
        .items_center()
        .justify_end()
        .gap_2()
        .flex_shrink_0()
        .child(children)
}

fn save_footer(
    open: Signal<Option<Dlg>>,
    label: &'static str,
    on_press: impl Fn() + 'static,
) -> View {
    footer(vec![
        tool_button("取消", move || open.set(None)).into_element(),
        solid_button(label, on_press).into_element(),
    ])
}

// ───────────────────────────── 页面 ─────────────────────────────

#[component]
pub fn Page() -> impl IntoElement {
    let version = state::ctx().version;

    // —— 页面自有状态 ——
    let sel_project = signal(state::take_pending_project()); // None = 跟随列表第一项
    let sel_node = signal(0_i64); // 选中预算节点 id（0 = 跟随树回落）
    let collapsed = signal(Vec::<i64>::new()); // 折叠的年度预算 id
    let pie_time = signal(false); // false = 类别分布，true = 时间分布
    let picked = signal(Vec::<i64>::new()); // 支出表勾选
    let dlg = signal(None::<Dlg>);

    // —— 查询：computed 订阅 version，写库后 state::refresh() 自动重算 ——
    let projects = computed(move || {
        let _ = version.get();
        read_db("加载项目列表失败", |c| project::list_projects(c)).map_or_else(
            Vec::new,
            |list| {
                list.iter()
                    .map(|p| ProjectVm {
                        id: p.id,
                        name: p.name.clone(),
                        code: p.financial_code.clone().unwrap_or_default(),
                    })
                    .collect()
            },
        )
    });

    let cur_project = computed(move || {
        let list = projects.get();
        match sel_project.get() {
            Some(id) => list
                .iter()
                .find(|p| p.id == id)
                .cloned()
                .or_else(|| list.first().cloned()),
            None => list.first().cloned(),
        }
    });
    let pid = computed(move || cur_project.get().map(|p| p.id).unwrap_or(-1));

    let tree = computed(move || {
        let _ = version.get();
        let id = pid.get();
        if id < 0 {
            return TreeVm::default();
        }
        read_db("加载预算树失败", |c| budget::list_project_budgets(c, id))
            .map(|t| tree_vm(&t))
            .unwrap_or_default()
    });

    let usage = computed(move || {
        let _ = version.get();
        let id = pid.get();
        if id < 0 {
            return UsageVm::default();
        }
        read_db("加载预算统计失败", |c| budget::get_budget_usage(c, id))
            .map(|u| UsageVm {
                total_budget: u.total_budget,
                total_spent: u.total_spent / 10000.0,
                cats: u
                    .category_spent
                    .iter()
                    .map(|c| (c.category.clone(), c.spent / 10000.0))
                    .collect(),
            })
            .unwrap_or_default()
    });

    // 选中节点：sel_node 命中则用，否则回落总预算 / 第一个年度预算。
    let node = computed(move || {
        let t = tree.get();
        let want = sel_node.get();
        if want > 0 {
            if let Some(n) = t.total.iter().chain(t.annual.iter()).find(|n| n.id == want) {
                return Some(n.clone());
            }
        }
        t.total.clone().or_else(|| t.annual.first().cloned())
    });

    // 当前节点的支出记录（总预算 = 各年度支出之和）。
    let node_expenses = computed(move || {
        let _ = version.get();
        let Some(n) = node.get() else {
            return Vec::new();
        };
        let ids: Vec<i64> = if n.year.is_none() {
            tree.get().annual.iter().map(|b| b.id).collect()
        } else {
            vec![n.id]
        };
        if ids.is_empty() {
            return Vec::new();
        }
        let rows = read_db("加载支出列表失败", |c| {
            let mut all = Vec::new();
            for id in &ids {
                all.extend(expense::list_expenses_by_budget(c, *id)?);
            }
            Ok::<Vec<Expense>, DbError>(all)
        })
        .unwrap_or_default();
        let paths: Vec<String> = rows.iter().filter_map(|e| e.voucher_path.clone()).collect();
        let exist = research_toolset_core::attachments::check_attachments_exist(&paths);
        rows.iter()
            .enumerate()
            .map(|(i, e)| expense_vm(e, e.voucher_path.is_some() && !exist.get(i).copied().unwrap_or(true)))
            .collect()
    });

    // 饼图数据（万元）：类别分布 / 时间分布（总预算按年，年度预算按月）。
    let pie_data = computed(move || {
        let Some(n) = node.get() else {
            return Vec::<PieVm>::new();
        };
        let by_time = pie_time.get();
        let mut sums: Vec<(String, f64)> = Vec::new();
        for e in node_expenses.get() {
            let wan = e.amount / 10000.0;
            let key = if by_time {
                if n.year.is_none() {
                    format!("{}年", year_of(e.date.as_deref()))
                } else {
                    month_of(e.date.as_deref())
                }
            } else {
                e.category.clone()
            };
            match sums.iter_mut().find(|(k, _)| *k == key) {
                Some(hit) => hit.1 += wan,
                None => sums.push((key, wan)),
            }
        }
        sums.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        sums.into_iter()
            .map(|(label, value)| PieVm { label, value })
            .collect()
    });

    // ───────── 写操作 ─────────

    let save_budget = {
        let dlg = dlg;
        move |form: BudgetForm| {
            let (total, items) = match items_of(&form) {
                Ok(v) => v,
                Err(e) => {
                    state::report_error(e);
                    return;
                }
            };
            if total <= 0.0 {
                state::report_error("预算额需大于 0");
                return;
            }
            match form.id {
                Some(id) if form.annual => {
                    if write_db("更新年度预算失败", |c| {
                        budget::update_annual_budget(c, id, total, &items)
                    })
                    .is_some()
                    {
                        dlg.set(None);
                    }
                }
                Some(id) => {
                    if write_db("更新总预算失败", |c| {
                        budget::update_total_budget(c, id, total, &items)
                    })
                    .is_some()
                    {
                        dlg.set(None);
                    }
                }
                None => {
                    let Ok(year) = form.year.trim().parse::<i64>() else {
                        state::report_error("年度需填 4 位数字年份");
                        return;
                    };
                    let project_id = pid.get_untracked();
                    if project_id < 0 {
                        state::report_error("请先选择项目");
                        return;
                    }
                    let created = write_db("新增年度预算失败", |c| {
                        budget::add_annual_budget(
                            c,
                            budget::AnnualBudgetInput {
                                project_id,
                                year,
                                total_amount: total,
                                items,
                            },
                        )
                    });
                    if let Some(id) = created {
                        sel_node.set(id);
                        collapsed.update(|v| v.retain(|x| *x != id));
                        dlg.set(None);
                    }
                }
            }
        }
    };

    let save_expense = {
        let dlg = dlg;
        move |form: ExpenseForm| {
            let project_id = form
                .id
                .and_then(|id| {
                    read_db("查询支出失败", |c| expense::get_expense_by_id(c, id))
                        .flatten()
                        .map(|e| e.project_id)
                })
                .or_else(|| {
                    let p = pid.get_untracked();
                    (p > 0).then_some(p)
                });
            let Some(project_id) = project_id else {
                state::report_error("请先选择项目");
                return;
            };
            let input = match expense_input(&form, project_id) {
                Ok(v) => v,
                Err(e) => {
                    state::report_error(e);
                    return;
                }
            };
            let ok = match form.id {
                Some(id) => {
                    write_db("更新支出失败", |c| expense::update_expense(c, id, input)).is_some()
                }
                None => write_db("新增支出失败", |c| expense::add_expense(c, input)).is_some(),
            };
            if ok {
                dlg.set(None);
            }
        }
    };

    let ask_delete_expenses = {
        let picked = picked;
        move |ids: Vec<i64>| {
            if ids.is_empty() {
                state::report_error("请先勾选要删除的支出");
                return;
            }
            let msg = format!(
                "将删除 {} 笔支出（预算支出统计同步回退，凭证文件保留在磁盘）。是否继续？",
                ids.len()
            );
            let shown = alert_dialog()
                .title("删除支出")
                .description(msg)
                .cancel("cancel", "取消")
                .destructive("delete", "删除")
                .show();
            spawn(async move {
                let chosen = shown.await.ok().and_then(|r| r.action);
                if chosen.as_deref() != Some("delete") {
                    return;
                }
                if write_db("删除支出失败", |c| expense::delete_expenses(c, &ids)).is_some() {
                    picked.update(|v| v.retain(|p| !ids.contains(p)));
                }
            });
        }
    };

    let confirm_delete_budget = {
        let dlg = dlg;
        move |target: DeleteTarget| {
            let warn = if target.is_total {
                "删除总预算会一并清除该项目全部年度预算、科目子项与支出记录，不可恢复。是否继续？".to_string()
            } else {
                format!(
                    "删除「{}」会一并清除其科目子项与该年度全部支出，不可恢复。是否继续？",
                    target.label
                )
            };
            let shown = alert_dialog()
                .title("删除预算")
                .description(warn)
                .cancel("cancel", "取消")
                .destructive("delete", "删除")
                .show();
            spawn(async move {
                let chosen = shown.await.ok().and_then(|r| r.action);
                if chosen.as_deref() != Some("delete") {
                    return;
                }
                let ok = if target.is_total {
                    write_db("删除总预算失败", |c| {
                        budget::delete_total_budget(c, target.project_id)
                    })
                    .is_some()
                } else {
                    write_db("删除年度预算失败", |c| budget::delete_annual_budget(c, target.id))
                        .is_some()
                };
                if ok {
                    sel_node.set(0);
                    dlg.set(None);
                }
            });
        }
    };

    let open_category_detail = {
        let dlg = dlg;
        move |n: NodeVm, item: ItemVm| {
            let project_id = pid.get_untracked();
            let budget_id = if n.year.is_none() { None } else { Some(n.id) };
            let rows = read_db("查询科目支出失败", |c| {
                expense::list_project_expenses_by_category(c, project_id, &item.category, budget_id)
            })
            .unwrap_or_default();
            dlg.set(Some(Dlg::Category(CatDetail {
                node_id: n.id,
                category: item.category.clone(),
                budget_id,
                amount: item.amount,
                spent: item.spent,
                rows: rows
                    .into_iter()
                    .map(|r| CatRow {
                        id: r.id,
                        year: r.year,
                        content: r.content,
                        date: r.date,
                        amount: r.amount,
                        supplier: r.supplier,
                        remarks: r.remarks,
                        voucher: r.voucher_path,
                    })
                    .collect(),
            })));
        }
    };

    let open_export_dialog = {
        let dlg = dlg;
        move || {
            let Some(p) = cur_project.get_untracked() else {
                state::report_error("请先选择项目");
                return;
            };
            let t = tree.get_untracked();
            let total = t.total.clone().unwrap_or(NodeVm {
                id: 0,
                year: None,
                total: 0.0,
                spent: 0.0,
                items: Vec::new(),
            });
            dlg.set(Some(Dlg::Export(ExportState {
                project_id: p.id,
                project_name: if p.code.is_empty() {
                    p.name.clone()
                } else {
                    format!("{} {}", p.code, p.name)
                },
                total_amount: total.total,
                cats: total
                    .items
                    .iter()
                    .map(|i| (i.category.clone(), i.amount))
                    .collect(),
                year_count: t.annual.len().max(1),
                wan: true,
                year_detail: false,
            })));
        }
    };

    let download_template = || {
        spawn(async move {
            let answer = pick_save_path(
                SaveDialog::new()
                    .title("保存支出导入模板")
                    .file_name("支出导入模板.xlsx")
                    .filter(xlsx_filter()),
            )
            .await;
            let Ok(Some(path)) = answer else { return };
            let day = today();
            let rows: [(&str, &str, &str, &str, f64, &str, &str); 2] = [
                (CATS[0].label(), "设备A采购", "型号X", "供应商A", 10000.0, &day, "示例数据1"),
                (CATS[1].label(), "材料B采购", "型号Y", "供应商B", 5000.0, "", "示例数据2"),
            ];
            if let Err(e) =
                research_toolset_core::excel::generate_expense_import_template(&path, &rows)
            {
                state::report_error(format!("生成导入模板失败：{e}"));
            }
        });
    };

    let pick_import_file = {
        let dlg = dlg;
        move |project_id: i64, budget_id: i64, year_label: String| {
            spawn(async move {
                let answer = pick_paths(
                    OpenDialog::files()
                        .title("选择支出导入文件")
                        .filter(xlsx_filter()),
                )
                .await;
                let Ok(Some(paths)) = answer else { return };
                let Some(path) = paths.first() else { return };
                match research_toolset_core::excel::parse_expenses_from_xlsx(path) {
                    Ok(rows) if rows.is_empty() => {
                        state::report_error("导入文件没有有效支出行");
                    }
                    Ok(rows) => dlg.set(Some(Dlg::Import(ImportState {
                        project_id,
                        budget_id,
                        year_label,
                        rows,
                    }))),
                    Err(e) => state::report_error(format!("解析导入文件失败：{e}")),
                }
            });
        }
    };

    // ───────── 渲染 ─────────

    let open_detail: Rc<dyn Fn(NodeVm, ItemVm)> = Rc::new(open_category_detail);
    let ask_delete: Rc<dyn Fn(Vec<i64>)> = Rc::new(ask_delete_expenses);

    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        .child(toolbar(
            projects,
            sel_project,
            cur_project,
            pid,
            tree,
            node,
            pie_time,
            dlg,
            download_template,
            pick_import_file,
            open_export_dialog,
        ))
        .child(summary_strip(usage, tree))
        .child(
            view()
                .flex_row()
                .flex_1()
                .min_h(px(0.0))
                .gap_3()
                .child(tree_card(
                    tree,
                    node,
                    collapsed,
                    sel_node,
                    dlg,
                    open_detail.clone(),
                ))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .min_h(px(0.0))
                        .gap_3()
                        .child(pie_card(pie_data, node, pie_time))
                        .child(expense_card(
                            node,
                            node_expenses,
                            picked,
                            dlg,
                            ask_delete.clone(),
                        )),
                ),
        )
        // ── 弹窗层 ──
        .child(modal(
            "预算",
            640.0,
            dlg,
            |d: &Dlg| matches!(d, Dlg::Budget(_)),
            move |open, d| {
                let Dlg::Budget(f) = d else {
                    return view();
                };
                budget_form_body(open, f, save_budget.clone())
            },
        ))
        .child(modal(
            "支出",
            620.0,
            dlg,
            |d: &Dlg| matches!(d, Dlg::Expense(_)),
            move |open, d| {
                let Dlg::Expense(f) = d else {
                    return view();
                };
                expense_form_body(open, f, save_expense.clone())
            },
        ))
        .child(modal(
            "科目支出明细",
            780.0,
            dlg,
            |d: &Dlg| matches!(d, Dlg::Category(_)),
            move |open, d| {
                let Dlg::Category(x) = d else {
                    return view();
                };
                category_body(open, x)
            },
        ))
        .child(modal(
            "批量导入支出",
            800.0,
            dlg,
            |d: &Dlg| matches!(d, Dlg::Import(_)),
            move |open, d| {
                let Dlg::Import(x) = d else {
                    return view();
                };
                import_body(open, x)
            },
        ))
        .child(modal(
            "导出预算数据",
            480.0,
            dlg,
            |d: &Dlg| matches!(d, Dlg::Export(_)),
            move |open, d| {
                let Dlg::Export(x) = d else {
                    return view();
                };
                export_body(open, x)
            },
        ))
        .child(modal(
            "删除预算",
            520.0,
            dlg,
            |d: &Dlg| matches!(d, Dlg::Delete(_)),
            move |open, d| {
                let Dlg::Delete(t) = d else {
                    return view();
                };
                delete_body(open, t, confirm_delete_budget.clone())
            },
        ))
}

// ───────────────────── 顶栏：项目选择 + 工具 ─────────────────────

#[allow(clippy::too_many_arguments)]
fn toolbar(
    projects: Memo<Vec<ProjectVm>>,
    sel_project: Signal<Option<i64>>,
    cur_project: Memo<Option<ProjectVm>>,
    pid: Memo<i64>,
    tree: Memo<TreeVm>,
    node: Memo<Option<NodeVm>>,
    pie_time: Signal<bool>,
    dlg: Signal<Option<Dlg>>,
    download_template: impl Fn() + 'static,
    pick_import_file: impl Fn(i64, i64, String) + 'static,
    open_export_dialog: impl Fn() + 'static,
) -> View {
    let items = move || {
        projects
            .get()
            .iter()
            .map(|p| {
                SelectItem::new(
                    p.id.to_string(),
                    if p.code.is_empty() {
                        p.name.clone()
                    } else {
                        format!("{} {}", p.code, p.name)
                    },
                )
            })
            .collect::<Vec<_>>()
    };
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            text("经费预算")
                .text_size(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            select()
                .items(items)
                .value(move || {
                    SelectValue::Controlled(
                        cur_project.get().map(|p| SharedString::from(p.id.to_string())),
                    )
                })
                .placeholder("请选择项目…")
                .searchable(true)
                .w(px(300.0))
                .h(px(32.0))
                .trigger({
                    let cur = cur_project;
                    view()
                        .w(px(300.0))
                        .h(px(32.0))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .gap_2()
                        .rounded(move || theme().radius)
                        .border(px(1.0))
                        .border_color(move || theme().input)
                        .child(
                            text(move || {
                                cur.get()
                                    .map(|p| if p.code.is_empty() { p.name } else { format!("{} {}", p.code, p.name) })
                                    .unwrap_or_else(|| "请选择项目…".to_string())
                            })
                            .text_size(px(13.0))
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_color(move || theme().foreground),
                        )
                        .child(
                            text("▾")
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground),
                        )
                })
                .on_change(move |v: &Option<SharedString>| {
                    sel_project.set(v.as_deref().and_then(|s| s.parse().ok()));
                    dlg.set(None);
                }),
        )
        .child(view().flex_1())
        .child(
            tool_button("新增年度预算", {
                let tree = tree;
                let dlg = dlg;
                move || {
                    let t = tree.get_untracked();
                    if !t.total.as_ref().is_some_and(|n| n.total > 0.0) {
                        state::report_error("请先编辑总预算（金额需大于 0）再添加年度预算");
                        return;
                    }
                    dlg.set(Some(Dlg::Budget(empty_annual_form())));
                }
            }),
        )
        .child(
            tool_button("编辑总预算", {
                let dlg = dlg;
                move || {
                    let Some(t) = tree.get_untracked().total else {
                        state::report_error("该项目还没有总预算记录");
                        return;
                    };
                    let detail =
                        read_db("查询总预算失败", |c| budget::get_total_budget_by_id(c, t.id))
                            .flatten();
                    match detail {
                        Some(d) => dlg.set(Some(Dlg::Budget(BudgetForm {
                            id: Some(d.id),
                            annual: false,
                            total: fmt_wan(d.total_amount),
                            items: ordered_amounts(&d.items),
                            ..Default::default()
                        }))),
                        None => state::report_error("总预算记录不存在"),
                    }
                }
            }),
        )
        .child(
            tool_button("编辑预算", {
                let node = node;
                let dlg = dlg;
                move || {
                    let Some(n) = node.get_untracked() else {
                        state::report_error("请先选中要编辑的预算行");
                        return;
                    };
                    let form = if n.year.is_some() {
                        read_db("查询年度预算失败", |c| budget::get_annual_budget_by_id(c, n.id))
                            .flatten()
                            .map(|d| BudgetForm {
                                id: Some(d.id),
                                annual: true,
                                year: d.year.to_string(),
                                total: fmt_wan(d.total_amount),
                                items: ordered_amounts(&d.items),
                            })
                    } else {
                        read_db("查询总预算失败", |c| budget::get_total_budget_by_id(c, n.id))
                            .flatten()
                            .map(|d| BudgetForm {
                                id: Some(d.id),
                                annual: false,
                                total: fmt_wan(d.total_amount),
                                items: ordered_amounts(&d.items),
                                ..Default::default()
                            })
                    };
                    match form {
                        Some(f) => dlg.set(Some(Dlg::Budget(f))),
                        None => state::report_error("预算记录不存在"),
                    }
                }
            }),
        )
        .child(
            tool_button("删除预算", {
                let node = node;
                let pid = pid;
                let dlg = dlg;
                move || {
                    let Some(n) = node.get_untracked() else {
                        state::report_error("请先选中要删除的预算行");
                        return;
                    };
                    dlg.set(Some(Dlg::Delete(DeleteTarget {
                        id: n.id,
                        project_id: pid.get_untracked(),
                        is_total: n.year.is_none(),
                        label: match n.year {
                            Some(y) => format!("{y}年度预算"),
                            None => "总预算".to_string(),
                        },
                    })));
                }
            }),
        )
        .child(tool_button("导入模板", move || download_template()))
        .child(
            tool_button("批量导入支出", {
                let node = node;
                let pid = pid;
                move || {
                    let Some(n) = node.get_untracked() else { return };
                    let Some(year) = n.year else {
                        state::report_error("批量导入需先选中一个年度预算");
                        return;
                    };
                    pick_import_file(pid.get_untracked(), n.id, format!("{year}年度"));
                }
            }),
        )
        .child(tool_button("导出预算", move || open_export_dialog()))
        .child(tool_button("重建支出统计", || {
            write_db("重建支出统计失败", |c| expense::rebuild_spent_amounts(c));
        }))
        .child(tool_button("刷新", {
            let pie_time = pie_time;
            move || {
                let _ = pie_time.get_untracked();
                state::refresh();
            }
        }))
}

// ───────────────────── 预算汇总条 ─────────────────────

fn summary_strip(usage: Memo<UsageVm>, tree: Memo<TreeVm>) -> AnyElement {
    crate::ui::card()
        .flex_row()
        .items_center()
        .gap_4()
        .flex_shrink_0()
        .px_3()
        .py_2()
        .border(px(1.0))
        .border_color(move || theme().border)
        .child(dynamic(move || {
            let t = tree.get();
            let u = usage.get();
            let total = t.total.clone().unwrap_or(NodeVm {
                id: 0,
                year: None,
                total: 0.0,
                spent: 0.0,
                items: Vec::new(),
            });
            let balance = total.total - total.spent;
            vec![
                stat_cell("总预算(万元)", fmt_wan(total.total), false).into_element(),
                stat_cell("已支出(万元)", fmt_wan(total.spent), false).into_element(),
                stat_cell("结余(万元)", fmt_wan(balance), balance < -0.005).into_element(),
                view()
                    .w(px(200.0))
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        text("执行率")
                            .text_size(px(12.5))
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(rate_bar(rate_pct(total.total, total.spent)))
                    .into_element(),
                view()
                    .flex_1()
                    .child(muted_note(format!(
                        "支出合计 {} 万元（按支出记录汇总）· 年度预算 {} 个",
                        fmt_wan(u.total_spent),
                        t.annual.len()
                    )))
                    .into_element(),
            ]
        }))
        .into_element()
}

fn stat_cell(label: &'static str, value: String, warn: bool) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            text(label)
                .text_size(px(12.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(value)
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || {
                    if warn {
                        theme().destructive
                    } else {
                        theme().foreground
                    }
                }),
        )
}

// ───────────────────── 左：三级预算树 ─────────────────────

const COL_NAME: f32 = 150.0;
const COL_AMT: f32 = 78.0;
const COL_RATE: f32 = 130.0;
const COL_ACT: f32 = 96.0;

fn tree_head() -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .flex_shrink_0()
        .child(head_cell("预算 / 科目", COL_NAME, false))
        .child(head_cell("预算额", COL_AMT, true))
        .child(head_cell("支出额", COL_AMT, true))
        .child(head_cell("结余额", COL_AMT, true))
        .child(head_cell("执行率", COL_RATE, false))
        .child(head_cell("操作", COL_ACT, false))
}

#[allow(clippy::too_many_arguments)]
fn tree_card(
    tree: Memo<TreeVm>,
    node: Memo<Option<NodeVm>>,
    collapsed: Signal<Vec<i64>>,
    sel_node: Signal<i64>,
    dlg: Signal<Option<Dlg>>,
    open_detail: Rc<dyn Fn(NodeVm, ItemVm)>,
) -> AnyElement {
    crate::ui::card()
        .w(px(520.0))
        .flex_shrink_0()
        .min_h(px(0.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .overflow_hidden()
        .child(tree_head())
        .child(divider())
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .child(dynamic(move || {
                    let t = tree.get();
                    let sel = node.get().map(|n| n.id).unwrap_or(i64::MIN);
                    let folded = collapsed.get();
                    let mut out: Vec<AnyElement> = Vec::new();
                    if let Some(total) = t.total.clone() {
                        out.push(node_row(&total, "总预算", sel == total.id, false, false, sel_node, collapsed, dlg));
                        out.extend(item_rows(&total, false, &folded, &open_detail));
                    }
                    for y in &t.annual {
                        out.push(node_row(
                            y,
                            &format!("{}年度", y.year.unwrap_or_default()),
                            sel == y.id,
                            true,
                            folded.contains(&y.id),
                            sel_node,
                            collapsed,
                            dlg,
                        ));
                        out.extend(item_rows(y, true, &folded, &open_detail));
                    }
                    if out.is_empty() {
                        out.push(
                            blank("该项目暂无预算：先「编辑总预算」，再「新增年度预算」").into_element(),
                        );
                    }
                    out
                })),
        )
        .into_element()
}

/// 预算头行（总预算 / 某年度）：点击选中，行内「折叠 / 删除」。
#[allow(clippy::too_many_arguments)]
fn node_row(
    n: &NodeVm,
    label: &str,
    selected: bool,
    annual: bool,
    is_collapsed: bool,
    sel_node: Signal<i64>,
    collapsed: Signal<Vec<i64>>,
    dlg: Signal<Option<Dlg>>,
) -> AnyElement {
    let id = n.id;
    let year = n.year;
    let balance = n.total - n.spent;
    let pct = rate_pct(n.total, n.spent);
    let label = label.to_string();
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py(px(6.0))
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .bg(move || if selected { theme().accent } else { theme().card })
        .on_press(move || sel_node.set(id))
        .child(
            view()
                .w(px(COL_NAME))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .overflow_hidden()
                .child(
                    text(label.clone())
                        .truncate()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                ),
        )
        .child(cell(fmt_wan(n.total), COL_AMT, true))
        .child(cell(fmt_wan(n.spent), COL_AMT, true))
        .child(cell(fmt_wan(balance), COL_AMT, true))
        .child(
            view()
                .w(px(COL_RATE))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .child(rate_bar(pct)),
        )
        .child(
            view()
                .w(px(COL_ACT))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .gap_1()
                .child(link_button(if is_collapsed { "展开" } else { "折叠" }, move || {
                    if year.is_none() {
                        return; // 总预算常开
                    }
                    collapsed.update(|v| {
                        if v.contains(&id) {
                            v.retain(|x| *x != id);
                        } else {
                            v.push(id);
                        }
                    });
                }))
                .child(link_button("删除", move || {
                    dlg.set(Some(Dlg::Delete(DeleteTarget {
                        id,
                        project_id: -1,
                        is_total: !annual,
                        label: match year {
                            Some(y) => format!("{y}年度预算"),
                            None => "总预算".to_string(),
                        },
                    })));
                })),
        )
        .into_element()
}

/// 10 个科目子项行（点击弹该科目支出明细；万元）。
fn item_rows(
    n: &NodeVm,
    annual: bool,
    folded: &[i64],
    open_detail: &Rc<dyn Fn(NodeVm, ItemVm)>,
) -> Vec<AnyElement> {
    if annual && folded.contains(&n.id) {
        return Vec::new();
    }
    n.items
        .iter()
        .map(|item| {
            let node = n.clone();
            let item = item.clone();
            let open = open_detail.clone();
            let pct = rate_pct(item.amount, item.spent);
            let balance = item.amount - item.spent;
            let category = item.category.clone();
            let (amount, spent) = (item.amount, item.spent);
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .pl_5()
                .pr_3()
                .py(px(4.0))
                .border_b(px(1.0))
                .border_color(move || theme().border)
                .hover(|s| s.bg(move || theme().accent))
                .on_press(move || open(node.clone(), item.clone()))
                .child(
                    view()
                        .w(px(COL_NAME))
                        .flex_shrink_0()
                        .flex_row()
                        .items_center()
                        .overflow_hidden()
                        .child(
                            text(category)
                                .truncate()
                                .text_size(px(13.0))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(cell(fmt_wan(amount), COL_AMT, true))
                .child(cell(fmt_wan(spent), COL_AMT, true))
                .child(cell(fmt_wan(balance), COL_AMT, true))
                .child(
                    view()
                        .w(px(COL_RATE))
                        .flex_shrink_0()
                        .flex_row()
                        .items_center()
                        .child(rate_bar(pct)),
                )
                .child(view().w(px(COL_ACT)).flex_shrink_0())
                .into_element()
        })
        .collect()
}

// ───────────────────── 右上：支出分布饼图 ─────────────────────

fn pie_card(
    data: Memo<Vec<PieVm>>,
    node: Memo<Option<NodeVm>>,
    pie_time: Signal<bool>,
) -> AnyElement {
    crate::ui::card()
        .h(px(272.0))
        .flex_shrink_0()
        .p_3()
        .gap_2()
        .border(px(1.0))
        .border_color(move || theme().border)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_shrink_0()
                .child(dynamic(move || {
                    let title = match node.get() {
                        Some(n) if n.year.is_none() => "总预算支出".to_string(),
                        Some(n) => format!("{}年度预算支出", n.year.unwrap_or_default()),
                        None => "支出分布".to_string(),
                    };
                    text(format!(
                        "{title} · {}",
                        if pie_time.get() { "时间分布" } else { "类别分布" }
                    ))
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground)
                    .into_element()
                }))
                .child(view().flex_1())
                .child(dynamic(move || {
                    tool_button(
                        if pie_time.get() {
                            "看类别"
                        } else {
                            "看时间"
                        },
                        move || pie_time.update(|v| *v = !*v),
                    )
                    .into_element()
                })),
        )
        .child(
            view()
                .flex_row()
                .flex_1()
                .min_h(px(0.0))
                .gap_3()
                .child(dynamic(move || pie_mark(data.get())))
                .child(
                    scroll()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(dynamic(move || {
                            let rows = data.get();
                            let all: f64 = rows.iter().map(|r| r.value).sum();
                            rows.iter()
                                .enumerate()
                                .map(|(i, r)| {
                                    let share = if all > 0.0 {
                                        r.value / all * 100.0
                                    } else {
                                        0.0
                                    };
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap_2()
                                        .py(px(2.0))
                                        .child(
                                            view()
                                                .w(px(10.0))
                                                .h(px(10.0))
                                                .rounded(px(2.0))
                                                .flex_shrink_0()
                                                .bg(move || chart_color(i)),
                                        )
                                        .child(
                                            text(r.label.clone())
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .truncate()
                                                .text_size(px(13.0))
                                                .text_color(move || theme().foreground),
                                        )
                                        .child(
                                            text(format!("{} 万元", fmt_wan(r.value)))
                                                .w(px(96.0))
                                                .flex_shrink_0()
                                                .text_size(px(12.5))
                                                .text_color(move || theme().muted_foreground),
                                        )
                                        .child(
                                            text(format!("{share:.1}%"))
                                                .w(px(52.0))
                                                .flex_shrink_0()
                                                .text_size(px(12.5))
                                                .text_color(move || theme().muted_foreground),
                                        )
                                        .into_element()
                                })
                                .collect::<Vec<_>>()
                        })),
                ),
        )
        .into_element()
}

/// 饼图本体：Rows 只装数字列，标签与配色用 Rust 闭包按行号给。
fn pie_mark(rows: Vec<PieVm>) -> AnyElement {
    if rows.is_empty() {
        return view()
            .w(px(230.0))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .child(
                text("该预算下暂无支出记录")
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground),
            )
            .into_element();
    }
    let values: Vec<f64> = rows.iter().map(|r| r.value.max(0.0)).collect();
    let len = values.len();
    let data = Rows::from_columns(len, [("value".into(), values)]);
    plot()
        .data(data)
        .y(RowAccessor::key("value"))
        .w(px(230.0))
        .h(px(212.0))
        .accessibility_label(move || SharedString::from(format!("支出分布，共 {len} 项")))
        .child(
            pie()
                .value(RowAccessor::key("value"))
                // 饼面不画标签（小块互相叠字），类别与数值走右侧图例
                .pad_angle(Radians(0.02))
                .inner_radius(relative(0.52))
                .outer_radius(relative(0.9))
                .hover_lift(px(5.0))
                .slice_class(SliceClass::from_fn(move |i| SharedString::from(chart_class(i)))),
        )
        .into_element()
}

// ───────────────────── 右下：当前年度支出表 ─────────────────────

const E_DATE: f32 = 92.0;
const E_CAT: f32 = 84.0;
const E_CONTENT: f32 = 190.0;
const E_SPEC: f32 = 96.0;
const E_SUP: f32 = 104.0;
const E_AMT: f32 = 96.0;
const E_REMARK: f32 = 110.0;
const E_VOUCHER: f32 = 150.0;
const E_ACT: f32 = 96.0;

fn expense_head(picked: Signal<Vec<i64>>, rows: Memo<Vec<ExpenseVm>>) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .flex_shrink_0()
        .child(check_box(
            {
                let picked = picked;
                let rows = rows;
                move || {
                    let all = rows.get_untracked();
                    let sel = picked.get_untracked();
                    !all.is_empty() && all.iter().all(|r| sel.contains(&r.id))
                }
            },
            {
                let picked = picked;
                let rows = rows;
                move |on: bool| {
                    if on {
                        picked.set(rows.get_untracked().iter().map(|r| r.id).collect());
                    } else {
                        picked.set(Vec::new());
                    }
                }
            },
        ))
        .child(head_cell("日期", E_DATE, false))
        .child(head_cell("类别", E_CAT, false))
        .child(head_cell("开支内容", E_CONTENT, false))
        .child(head_cell("规格型号", E_SPEC, false))
        .child(head_cell("供应商", E_SUP, false))
        .child(head_cell("金额(元)", E_AMT, true))
        .child(head_cell("备注", E_REMARK, false))
        .child(head_cell("凭证", E_VOUCHER, false))
        .child(head_cell("操作", E_ACT, false))
}

#[allow(clippy::too_many_arguments)]
fn expense_card(
    node: Memo<Option<NodeVm>>,
    rows: Memo<Vec<ExpenseVm>>,
    picked: Signal<Vec<i64>>,
    dlg: Signal<Option<Dlg>>,
    ask_delete: Rc<dyn Fn(Vec<i64>)>,
) -> AnyElement {
    crate::ui::card()
        .flex_1()
        .min_h(px(0.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .overflow_hidden()
        .child(dynamic(move || {
            let n = node.get();
            let year = n.as_ref().and_then(|x| x.year);
            let budget_id = n.as_ref().map(|x| x.id).unwrap_or(-1);
            let mut out: Vec<AnyElement> = Vec::new();
            out.push(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .flex_shrink_0()
                    .child(
                        text(match year {
                            Some(y) => format!("{y} 年度支出"),
                            None => "支出管理（选中左侧年度预算后可用）".to_string(),
                        })
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                    )
                    .child(dynamic(move || {
                        muted_note(format!("已选 {} 项", picked.get().len()))
                    }))
                    .child(view().flex_1())
                    .when(year.is_some(), |v| {
                        let y_label = format!("{}年度", year.unwrap_or_default());
                        v.child(tool_button("删除所选", {
                            let ask = ask_delete.clone();
                            move || ask(picked.get_untracked())
                        }))
                        .child(tool_button("导出支出表", {
                            let label = y_label.clone();
                            move || export_expenses(budget_id, label.clone())
                        }))
                        .child(solid_button("新增支出", move || {
                            dlg.set(Some(Dlg::Expense(ExpenseForm {
                                budget_id,
                                year_label: y_label.clone(),
                                category: CATS[0].label().to_string(),
                                date: today(),
                                ..Default::default()
                            })));
                        }))
                    })
                    .into_element(),
            );
            out.push(divider());
            if year.is_none() {
                out.push(
                    blank("选中左侧的某个年度预算行即可管理该年度支出").into_element(),
                );
                return out;
            }
            out.push(expense_head(picked, rows).into_element());
            out.push(divider());
            if rows.get().is_empty() {
                out.push(blank("该年度还没有支出记录").into_element());
                return out;
            }
            let ask = ask_delete.clone();
            out.push(
                scroll()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(each(
                        move || rows.get(),
                        |r: &ExpenseVm| r.id,
                        move |item: ReadSignal<ExpenseVm>, _i: ReadSignal<usize>| {
                            expense_row(item, picked, dlg, ask.clone())
                        },
                    ))
                    .into_element(),
            );
            out
        }))
        .into_element()
}

fn expense_row(
    item: ReadSignal<ExpenseVm>,
    picked: Signal<Vec<i64>>,
    dlg: Signal<Option<Dlg>>,
    ask_delete: Rc<dyn Fn(Vec<i64>)>,
) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py(px(5.0))
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .hover(|s| s.bg(move || theme().accent))
        .child(check_box(
            {
                let picked = picked;
                move || picked.get().contains(&item.get().id)
            },
            move |on: bool| {
                let id = item.get().id;
                picked.update(|v| {
                    if on {
                        if !v.contains(&id) {
                            v.push(id);
                        }
                    } else {
                        v.retain(|x| *x != id);
                    }
                });
            },
        ))
        .child(cell(move || item.get().date.clone().unwrap_or_default(), E_DATE, false))
        .child(cell(move || item.get().category.clone(), E_CAT, false))
        .child(cell(move || item.get().content.clone(), E_CONTENT, false))
        .child(cell(
            move || item.get().specification.clone().unwrap_or_default(),
            E_SPEC,
            false,
        ))
        .child(cell(
            move || item.get().supplier.clone().unwrap_or_default(),
            E_SUP,
            false,
        ))
        .child(cell(move || fmt_yuan(item.get().amount), E_AMT, true))
        .child(cell(
            move || item.get().remarks.clone().unwrap_or_default(),
            E_REMARK,
            false,
        ))
        .child(voucher_cell(item))
        .child(
            view()
                .w(px(E_ACT))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .gap_1()
                .child(link_button("编辑", move || {
                    let e = item.get_untracked();
                    dlg.set(Some(Dlg::Expense(ExpenseForm {
                        id: Some(e.id),
                        budget_id: e.budget_id,
                        year_label: String::new(),
                        category: e.category.clone(),
                        content: e.content.clone(),
                        specification: e.specification.clone().unwrap_or_default(),
                        supplier: e.supplier.clone().unwrap_or_default(),
                        amount: fmt_yuan(e.amount),
                        date: e.date.clone().unwrap_or_else(today),
                        remarks: e.remarks.clone().unwrap_or_default(),
                        voucher: e.voucher.clone(),
                    })));
                }))
                .child(link_button("删除", {
                    let ask = ask_delete.clone();
                    move || ask(vec![item.get_untracked().id])
                })),
        )
}

/// 凭证格：状态 + 上传/替换、打开、删除。
fn voucher_cell(item: ReadSignal<ExpenseVm>) -> View {
    view()
        .w(px(E_VOUCHER))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .gap_1()
        .child(dynamic(move || {
            band(
                if item.get().voucher.is_none() {
                    "无凭证"
                } else if item.get().missing {
                    "文件缺失"
                } else {
                    "已附凭证"
                },
                56.0,
            )
        }))
        .child(link_button("上传", move || upload_voucher(item)))
        .child(link_button("打开", move || {
            let Some(p) = item.get().voucher else {
                state::report_error("该支出还没有凭证附件");
                return;
            };
            spawn(async move {
                if let Err(e) = open_path(p).await {
                    state::report_error(format!("打开凭证失败：{e}"));
                }
            });
        }))
        .child(link_button("删证", move || {
            let Some(p) = item.get().voucher else {
                state::report_error("该支出还没有凭证附件");
                return;
            };
            let id = item.get().id;
            let shown = alert_dialog()
                .title("删除凭证附件")
                .description(format!("将删除磁盘上的凭证文件并清空记录路径：\n{p}"))
                .cancel("cancel", "取消")
                .destructive("delete", "删除")
                .show();
            spawn(async move {
                let chosen = shown.await.ok().and_then(|r| r.action);
                if chosen.as_deref() != Some("delete") {
                    return;
                }
                if let Err(e) =
                    research_toolset_core::attachments::delete_attachment(std::path::Path::new(&p))
                {
                    state::report_error(format!("删除凭证文件失败：{e}"));
                    return;
                }
                write_db("更新凭证路径失败", |c| {
                    expense::update_expense_voucher(c, id, None)
                });
            });
        }))
}

// ───────────────────── 弹窗：预算表单（新增 / 编辑年度、编辑总预算） ─────────────────────

fn budget_form_body(
    open: Signal<Option<Dlg>>,
    initial: BudgetForm,
    save: impl Fn(BudgetForm) + 'static,
) -> View {
    let form = signal(initial);
    let hint = computed(move || {
        let f = form.get();
        let sum: f64 = f.items.iter().filter_map(|t| parse_amount(t)).sum();
        let total = parse_amount(&f.total).unwrap_or(0.0);
        (sum, total - sum)
    });
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        .child(dynamic(move || {
            let f = form.get();
            let mut cols: Vec<AnyElement> = Vec::new();
            if f.annual && f.id.is_none() {
                cols.push(
                    view()
                        .w(px(140.0))
                        .flex_shrink_0()
                        .child(field_row(
                            form,
                            "年度",
                            "2025",
                            true,
                            |f: &BudgetForm| f.year.clone(),
                            |f: &mut BudgetForm, v| f.year = v,
                        ))
                        .into_element(),
                );
            } else if f.annual {
                cols.push(
                    view()
                        .w(px(140.0))
                        .flex_shrink_0()
                        .child(f_row("年度（不可改）", muted_note(f.year.clone())))
                        .into_element(),
                );
            }
            cols.push(
                view()
                    .w(px(180.0))
                    .flex_shrink_0()
                    .child(field_row(
                        form,
                        if f.annual { "预算额(万元)" } else { "总预算额(万元)" },
                        "0",
                        true,
                        |f: &BudgetForm| f.total.clone(),
                        |f: &mut BudgetForm, v| f.total = v,
                    ))
                    .into_element(),
            );
            cols.push(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(dynamic(move || {
                        let (sum, diff) = hint.get();
                        muted_note(format!(
                            "10 科目合计 {} 万元，与预算额相差 {} 万元",
                            fmt_wan(sum),
                            fmt_wan(diff)
                        ))
                    }))
                    .into_element(),
            );
            view().flex_row().items_start().gap_3().child(cols)
        }))
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .child(dynamic(move || {
                    let n = form.get().items.len().max(10);
                    let mut rows: Vec<AnyElement> = Vec::new();
                    let mut i = 0;
                    while i < n {
                        let mut line = view().flex_row().gap_3();
                        for k in [i, i + 1] {
                            line = line.child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .child(item_field(form, k)),
                            );
                        }
                        rows.push(line.into_element());
                        i += 2;
                    }
                    rows
                })),
        )
        .child(save_footer(open, "保存", move || {
            save(form.get_untracked());
        }))
}

fn item_field(form: Signal<BudgetForm>, index: usize) -> View {
    let label = CATS.get(index).map(|c| c.label()).unwrap_or("科目");
    field_row(
        form,
        label,
        "0",
        true,
        move |f: &BudgetForm| f.items.get(index).cloned().unwrap_or_default(),
        move |f: &mut BudgetForm, v| {
            while f.items.len() <= index {
                f.items.push(String::new());
            }
            f.items[index] = v;
        },
    )
}

// ───────────────────── 弹窗：支出表单 ─────────────────────

fn expense_form_body(
    open: Signal<Option<Dlg>>,
    initial: ExpenseForm,
    save: impl Fn(ExpenseForm) + 'static,
) -> View {
    let form = signal(initial);
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        .child(dynamic(move || {
            let f = form.get();
            view()
                .flex_row()
                .items_start()
                .gap_3()
                .child(
                    view()
                        .w(px(150.0))
                        .flex_shrink_0()
                        .child(category_select(
                            form,
                            |f: &ExpenseForm| f.category.clone(),
                            |f: &mut ExpenseForm, v| f.category = v,
                        )),
                )
                .child(
                    view()
                        .w(px(130.0))
                        .flex_shrink_0()
                        .child(field_row(
                            form,
                            "报账日期",
                            "YYYY-MM-DD",
                            false,
                            |f: &ExpenseForm| f.date.clone(),
                            |f: &mut ExpenseForm, v| f.date = v,
                        )),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(field_row(
                            form,
                            "报账金额(元)",
                            "0.00",
                            true,
                            |f: &ExpenseForm| f.amount.clone(),
                            |f: &mut ExpenseForm, v| f.amount = v,
                        )),
                )
                .when(!f.year_label.is_empty(), |v| {
                    v.child(
                        view()
                            .w(px(110.0))
                            .flex_shrink_0()
                            .child(f_row("所属年度", muted_note(f.year_label.clone()))),
                    )
                })
        }))
        .child(field_row(
            form,
            "开支内容",
            "必填",
            false,
            |f: &ExpenseForm| f.content.clone(),
            |f: &mut ExpenseForm, v| f.content = v,
        ))
        .child(
            view()
                .flex_row()
                .gap_3()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(field_row(
                            form,
                            "规格型号",
                            "选填",
                            false,
                            |f: &ExpenseForm| f.specification.clone(),
                            |f: &mut ExpenseForm, v| f.specification = v,
                        )),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(field_row(
                            form,
                            "供应商",
                            "选填",
                            false,
                            |f: &ExpenseForm| f.supplier.clone(),
                            |f: &mut ExpenseForm, v| f.supplier = v,
                        )),
                ),
        )
        .child(field_row(
            form,
            "备注",
            "选填",
            false,
            |f: &ExpenseForm| f.remarks.clone(),
            |f: &mut ExpenseForm, v| f.remarks = v,
        ))
        .child(dynamic(move || {
            let v = form.get().voucher.clone();
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(muted_note(format!(
                            "凭证：{}",
                            v.clone().unwrap_or_else(|| "无".to_string())
                        ))),
                )
                .child(tool_button(
                    if v.is_some() { "替换凭证" } else { "上传凭证" },
                    move || {
                        let f = form.get_untracked();
                        pick_voucher_for(
                            f.category.clone(),
                            parse_amount(&f.amount).unwrap_or(0.0),
                            (!f.date.is_empty()).then(|| f.date.clone()),
                            f.voucher.clone(),
                            {
                                let form = form;
                                move |path| form.update(|f| f.voucher = Some(path))
                            },
                        );
                    },
                ))
        }))
        .child(save_footer(open, "保存", move || {
            save(form.get_untracked());
        }))
}

// ───────────────────── 弹窗：科目支出明细 ─────────────────────

fn category_body(open: Signal<Option<Dlg>>, detail: CatDetail) -> View {
    let rows = signal(detail.rows.clone());
    let scope = if detail.budget_id.is_some() {
        "限本预算年度"
    } else {
        "跨全部年度"
    };
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_2()
        .child(muted_note(format!(
            "科目：{} ｜ 预算 {} 万元 ｜ 已支出 {} 万元 ｜ 口径：{}",
            detail.category,
            fmt_wan(detail.amount),
            fmt_wan(detail.spent),
            scope
        )))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .px_1()
                .child(head_cell("年度", 60.0, false))
                .child(head_cell("日期", E_DATE, false))
                .child(head_cell("开支内容", 200.0, false))
                .child(head_cell("供应商", 110.0, false))
                .child(head_cell("金额(元)", E_AMT, true))
                .child(head_cell("备注", 120.0, false))
                .child(head_cell("凭证", 48.0, false)),
        )
        .child(divider())
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .child(dynamic(move || {
                    let list = rows.get();
                    if list.is_empty() {
                        return vec![view()
                            .py_6()
                            .items_center()
                            .child(
                                text("该科目暂无支出记录")
                                    .text_size(px(13.0))
                                    .text_color(move || theme().muted_foreground),
                            )
                            .into_element()];
                    }
                    list.iter()
                        .map(|r| {
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .px_1()
                                .py(px(4.0))
                                .border_b(px(1.0))
                                .border_color(move || theme().border)
                                .child(cell(
                                    r.year.map(|y| y.to_string()).unwrap_or_else(|| "—".into()),
                                    60.0,
                                    false,
                                ))
                                .child(cell(r.date.clone().unwrap_or_default(), E_DATE, false))
                                .child(cell(r.content.clone(), 200.0, false))
                                .child(cell(r.supplier.clone().unwrap_or_default(), 110.0, false))
                                .child(cell(fmt_yuan(r.amount.unwrap_or(0.0)), E_AMT, true))
                                .child(cell(r.remarks.clone().unwrap_or_default().clone(), 120.0, false))
                                .child(cell(
                                    if r.voucher.is_some() { "已附" } else { "无" },
                                    48.0,
                                    false,
                                ))
                                .into_element()
                        })
                        .collect()
                })),
        )
        .child(footer(vec![
            tool_button("关闭", move || open.set(None)).into_element(),
        ]))
}

// ───────────────────── 弹窗：批量导入预览 ─────────────────────

fn import_body(open: Signal<Option<Dlg>>, initial: ImportState) -> View {
    let state_box = signal(initial.clone());
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_2()
        .child(muted_note(format!(
            "解析到 {} 条支出，将导入「{}」（金额单位：元）。确认后可在下方支出表查看。",
            initial.rows.len(),
            initial.year_label
        )))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .px_1()
                .child(head_cell("类别", E_CAT, false))
                .child(head_cell("开支内容", 180.0, false))
                .child(head_cell("规格", 90.0, false))
                .child(head_cell("供应商", 96.0, false))
                .child(head_cell("金额(元)", E_AMT, true))
                .child(head_cell("日期", E_DATE, false))
                .child(head_cell("备注", 120.0, false)),
        )
        .child(divider())
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .child(dynamic(move || {
                    let list = state_box.get();
                    list.rows
                        .iter()
                        .map(|r| {
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .px_1()
                                .py(px(4.0))
                                .border_b(px(1.0))
                                .border_color(move || theme().border)
                                .child(cell(r.category.clone(), E_CAT, false))
                                .child(cell(r.content.clone(), 180.0, false))
                                .child(cell(r.specification.clone().unwrap_or_default(), 90.0, false))
                                .child(cell(r.supplier.clone().unwrap_or_default(), 96.0, false))
                                .child(cell(fmt_yuan(r.amount), E_AMT, true))
                                .child(cell(r.date.clone(), E_DATE, false))
                                .child(cell(r.remarks.clone().unwrap_or_default(), 120.0, false))
                                .into_element()
                        })
                        .collect::<Vec<_>>()
                })),
        )
        .child(save_footer(open, "确认导入", move || {
            let st = state_box.get_untracked();
            if st.rows.is_empty() {
                state::report_error("没有可导入的行");
                return;
            }
            let n = write_db("批量导入支出失败", |c| {
                expense::batch_add_expenses(c, st.project_id, st.budget_id, &st.rows)
            });
            if n.is_some() {
                open.set(None);
            }
        }))
}

// ───────────────────── 弹窗：导出预算参数 ─────────────────────

fn export_body(open: Signal<Option<Dlg>>, initial: ExportState) -> View {
    let form = signal(initial);
    view()
        .gap_3()
        .flex_1()
        .min_h(px(0.0))
        .child(dynamic(move || {
            let f = form.get();
            view().gap_2().child(muted_note(format!(
                "项目：{} ｜ 总预算 {} 万元 ｜ 科目 {} 项 ｜ 年度数 {}",
                f.project_name,
                fmt_wan(f.total_amount),
                f.cats.len(),
                f.year_count
            )))
        }))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(check_box(
                    move || form.get().wan,
                    move |on: bool| form.update(|f| f.wan = on),
                ))
                .child(
                    text("金额按万元换算（不勾则按元）")
                        .text_size(px(13.0))
                        .text_color(move || theme().foreground),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(check_box(
                    move || form.get().year_detail,
                    move |on: bool| form.update(|f| f.year_detail = on),
                ))
                .child(
                    text("汇总追加各年度分摊列（平均分配）")
                        .text_size(px(13.0))
                        .text_color(move || theme().foreground),
                ),
        )
        .child(save_footer(open, "选择路径并导出", move || {
            export_budget(form.get_untracked());
        }))
}

// ───────────────────── 弹窗：删除预算确认 ─────────────────────

fn delete_body(
    open: Signal<Option<Dlg>>,
    target: DeleteTarget,
    go: impl Fn(DeleteTarget) + 'static,
) -> View {
    let warn = if target.is_total {
        "删除总预算：该项目全部年度预算、科目子项与支出记录都会被删除，不可恢复。"
    } else {
        "删除年度预算：其科目子项与该年度全部支出都会被删除，不可恢复。"
    };
    view()
        .gap_3()
        .child(
            text(target.label.clone())
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(warn)
                .text_size(px(13.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(footer(vec![
            tool_button("取消", move || open.set(None)).into_element(),
            danger_solid_button("确认删除", move || go(target.clone())).into_element(),
        ]))
}

// ───────────────────── 导出 / 凭证动作 ─────────────────────

/// 导出当前预算的支出记录。
fn export_expenses(budget_id: i64, year_label: String) {
    let rows = read_db("加载支出列表失败", |c| expense::list_expenses_by_budget(c, budget_id))
        .unwrap_or_default();
    if rows.is_empty() {
        state::report_error("该预算下没有可导出的支出");
        return;
    }
    spawn(async move {
        let answer = pick_save_path(
            SaveDialog::new()
                .title("导出支出表")
                .file_name(format!("支出_{year_label}.xlsx"))
                .filter(xlsx_filter()),
        )
        .await;
        let Ok(Some(path)) = answer else { return };
        if let Err(e) = research_toolset_core::excel::export_expenses_to_xlsx(&path, &rows) {
            state::report_error(format!("导出支出表失败：{e}"));
        }
    });
}

/// 导出预算数据（默认只出「预算汇总」sheet，可选万元换算与分年度分摊列）。
fn export_budget(f: ExportState) {
    if f.project_id < 0 {
        state::report_error("请先选择项目");
        return;
    }
    // core 明细/汇总按「元」记账，万元换算交给 BudgetExportConfig::unit_wan
    let data = BudgetExportData {
        project_name: f.project_name.clone(),
        total_amount: f.total_amount * 10000.0,
        categories: f
            .cats
            .iter()
            .map(|(name, amount)| BudgetExportCategory {
                name: name.clone(),
                amount: amount * 10000.0,
                remarks: String::new(),
                items: Vec::new(),
            })
            .collect(),
    };
    let cfg = BudgetExportConfig {
        export_detail: false,
        export_summary: true,
        year_detail: f.year_detail,
        year_count: f.year_count.max(1),
        set_proportion: false,
        proportions: Vec::new(),
        unit_wan: f.wan,
    };
    let file_name = format!("预算_{}.xlsx", f.project_name.replace([' ', '/'], "_"));
    spawn(async move {
        let answer = pick_save_path(
            SaveDialog::new()
                .title("导出预算数据")
                .file_name(&file_name)
                .filter(xlsx_filter()),
        )
        .await;
        let Ok(Some(path)) = answer else { return };
        if let Err(e) = research_toolset_core::excel::export_budget_data(&path, &data, &cfg) {
            state::report_error(format!("导出预算失败：{e}"));
        }
    });
}

/// 行内上传/替换凭证：选文件 → 按 vouchers/{财务编号}/{年份}/ 规则落盘 → 写库。
fn upload_voucher(item: ReadSignal<ExpenseVm>) {
    let e = item.get_untracked();
    spawn(async move {
        let answer = pick_paths(OpenDialog::files().title("选择凭证文件")).await;
        let Ok(Some(paths)) = answer else { return };
        let Some(source) = paths.first() else { return };
        let info = read_db("读取项目信息失败", |c| {
            let owner = budget_project(c, e.budget_id)?;
            if owner < 0 {
                return Ok(None);
            }
            Ok(Some(project_code(c, owner)?))
        })
        .flatten();
        let code = match info {
            Some(code) => code,
            None => return,
        };
        let ctx = AttachmentContext {
            financial_code: code.filter(|s| !s.is_empty()),
            category: Some(e.category.clone()),
            amount: Some(e.amount),
            date: e.date.clone(),
            base_folder: None,
        };
        match research_toolset_core::attachments::save_attachment(
            state::db().root_dir(),
            AttachmentKind::Expense,
            source,
            &ctx,
            e.voucher.as_ref().map(std::path::Path::new),
        ) {
            Ok(path) => {
                let text = path.display().to_string();
                if write_db("更新凭证路径失败", |c| {
                    expense::update_expense_voucher(c, e.id, Some(text))
                })
                .is_some()
                {
                    state::refresh();
                }
            }
            Err(err) => state::report_error(format!("保存凭证失败：{err}")),
        }
    });
}

/// 表单里的凭证上传（尚未入库，只回填路径文本）。
fn pick_voucher_for(
    category: String,
    amount: f64,
    date: Option<String>,
    old: Option<String>,
    on_done: impl Fn(String) + 'static,
) {
    spawn(async move {
        let answer = pick_paths(OpenDialog::files().title("选择凭证文件")).await;
        let Ok(Some(paths)) = answer else { return };
        let Some(source) = paths.first() else { return };
        let ctx = AttachmentContext {
            financial_code: None,
            category: Some(category),
            amount: Some(amount),
            date,
            base_folder: None,
        };
        match research_toolset_core::attachments::save_attachment(
            state::db().root_dir(),
            AttachmentKind::Expense,
            source,
            &ctx,
            old.as_ref().map(std::path::Path::new),
        ) {
            Ok(path) => on_done(path.display().to_string()),
            Err(e) => state::report_error(format!("保存凭证失败：{e}")),
        }
    });
}
