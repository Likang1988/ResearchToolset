//! 项目经费页：按旧 React 版（ProjectFundPage.tsx + ExpenseManagementPage.tsx +
//! BudgetFormDialog / CategoryExpensesDialog / ExpenseFormDialog / BatchImportDialog /
//! BudgetPieChart）逐条复刻。
//!
//! 骨架（自上而下，严格照旧页渲染条件）：
//! 1. **工具栏**（支出子页激活时隐藏）：`经费预算` 标题 + 项目下拉（首项「请选择项目…」，
//!    项文「财务编号 名称」）+ 右侧三键：添加预算(primary) / 编辑预算 / 删除预算(danger)。
//! 2. 未选项目 → placeholder 卡「请选择一个项目以查看经费预算」；加载失败 → 红字。
//! 3. **fund-split**：左 = 折叠树表（总预算行 + 各年度行，**默认折叠**，展开显 10 科目子项）；
//!    右 = 饼图卡（标题 + 两个 28×28 视图切换图标按钮 + 图例）。
//! 4. **支出管理**：覆盖式子页（返回按钮，进子页时隐藏顶部工具栏）。
//!
//! 单位口径：`budgets.total_amount` / `budget_items.amount` / `spent_amount` = **万元**；
//! `expenses.amount` = **元**（饼图聚合与统计行按旧页 ÷10000 折成万元）。
//!
//! 执行率颜色：RGB(153,255,153) → RGB(255,153,153) 线性插值（ratio = pct/100 clamp 1），
//! ≥100% 恒浅红；文本 `pct.toFixed(2)%`。金额一律 zh-CN 千分位 + 2 位小数。
//!
//! 表格皮：旧页是 `<table>`，这里用 **CSS grid 行**复刻（`grid_row/grid_head/g_head/g_cell`
//! + 列模板 `TREE_COLS`/`X_COLS`；同一模板套在表头行与数据行才逐列对齐，详见
//! NOTES-API.md「实测补充（项目经费页复刻）」）。饼图不用 `nsh_base::plot`（只有 5 个
//! chart token、且无中心文案），改 `canvas()` 照旧 SVG 逐笔手绘。
//!
//! 已知偏离旧页：支出表「凭证附件」列旧版可拖分隔线改宽，这里固定 80px。

use nsh_base::{alert_dialog, input, select, theme, SelectItem, SelectValue};
use nsh_core::canvas::{CanvasTextAlign, CanvasTextBaseline};
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use research_toolset_core::DbError;
use research_toolset_core::attachments::{AttachmentContext, AttachmentKind};
use research_toolset_core::excel::{
    BudgetExportCategory, BudgetExportConfig, BudgetExportData, ParsedExpense,
};
use research_toolset_core::models::{BudgetCategory, Expense};
use research_toolset_core::services::{budget, budget_plan, expense, project};
use rusqlite::{Connection, OptionalExtension};

use crate::state;

// ─────────────────────────────────────────────────────────────────────────────
// 常量（对齐旧页）
// ─────────────────────────────────────────────────────────────────────────────

/// 10 个预算科目（顺序与 core::models::BudgetCategory::ALL、旧 BUDGET_CATEGORIES 一致）。
const CATS: [BudgetCategory; 10] = BudgetCategory::ALL;

/// 类别下拉「全部」项文案（旧 ExpenseManagementPage filterCategory 默认值）。
const FILTER_ALL: &str = "全部";


// 预算树列模板见 TREE_COLS；支出表主表列模板见 X_COLS。
// 下面的 X_* 只剩弹窗内小表（科目支出明细 / 批量导入预览）的分列宽度。
const X_CAT: f32 = 100.0;
const X_CONTENT: f32 = 180.0;
const X_SPEC: f32 = 100.0;
const X_SUP: f32 = 100.0;
const X_AMT: f32 = 110.0;
const X_DATE: f32 = 100.0;
const X_REMARK: f32 = 140.0;

// ─────────────────────────────────────────────────────────────────────────────
// 视图模型（core 返回类型无 PartialEq，进不了 signal / computed）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq)]
struct ProjectVm {
    id: i64,
    name: String,
    /// 财务编号（无 = 空串）
    code: String,
    /// 项目总经费（万元，项目清单数据源；None = 未设置）
    total_budget: Option<f64>,
}

impl ProjectVm {
    /// 下拉项文：「财务编号 名称」（无编号时只名称）。
    fn option_label(&self) -> String {
        if self.code.is_empty() {
            self.name.clone()
        } else {
            format!("{} {}", self.code, self.name)
        }
    }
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
    /// None = 总预算
    year: Option<i64>,
    /// 万元
    total: f64,
    /// 万元
    spent: f64,
    items: Vec<ItemVm>,
}

#[derive(Clone, PartialEq, Default)]
struct TreeVm {
    total: Option<NodeVm>,
    annual: Vec<NodeVm>,
}

impl TreeVm {
    /// 旧 selectedNode：全部节点里按 id 命中。
    fn find(&self, id: i64) -> Option<&NodeVm> {
        self.total
            .iter()
            .chain(self.annual.iter())
            .find(|n| n.id == id)
    }
    /// 旧默认选中：总预算，无则第一个年度预算。
    fn default_node(&self) -> Option<&NodeVm> {
        self.total.as_ref().or(self.annual.first())
    }
}

/// 支出行（金额单位：元；missing = 凭证文件被程序外删除）。
#[derive(Clone, PartialEq)]
struct ExpenseVm {
    id: i64,
    category: String,
    content: String,
    specification: Option<String>,
    supplier: Option<String>,
    amount: Option<f64>,
    date: Option<String>,
    remarks: Option<String>,
    voucher: Option<String>,
    missing: bool,
}

/// 科目支出明细行（core::services::expense::ProjectExpenseRow）。
#[derive(Clone, PartialEq)]
struct CatRowVm {
    id: i64,
    year: Option<i64>,
    content: String,
    supplier: Option<String>,
    amount: Option<f64>,
    date: Option<String>,
    remarks: Option<String>,
}

#[derive(Clone, PartialEq)]
struct PieVm {
    label: String,
    /// 万元
    value: f64,
}

#[derive(Clone, PartialEq)]
struct PlanVm {
    id: i64,
    name: String,
    /// (中文类别, 金额=元)
    categories: Vec<(String, f64)>,
}

// ── 弹窗状态 ──

/// 预算表单模式（旧 BudgetFormPayload.mode）。
#[derive(Clone, Copy, PartialEq, Eq)]
enum BMode {
    Add,
    Update,
    Total,
}

#[derive(Clone, PartialEq)]
struct BudgetForm {
    mode: BMode,
    id: i64,
    year: String,
    /// 10 个科目金额（万元，文本，顺序 = CATS）
    amounts: Vec<String>,
    loading: bool,
    busy: bool,
    error: String,
}

#[derive(Clone, PartialEq)]
struct ExpenseForm {
    /// 0 = 新增
    id: i64,
    budget_id: i64,
    loading: bool,
    busy: bool,
    error: String,
    category: String,
    content: String,
    specification: String,
    supplier: String,
    /// 元
    amount: String,
    date: String,
    remarks: String,
    voucher: String,
}

#[derive(Clone, PartialEq)]
struct CatDetail {
    category: String,
    /// 该科目预算额（万元）
    budget_amount: f64,
    /// 旧 scopeLabel：「2024年度」；空串 = 跨全部年度
    scope_label: String,
    error: String,
    rows: Vec<CatRowVm>,
    /// 排序：false = 日期，true = 金额
    by_amount: bool,
    asc: bool,
}

#[derive(Clone, PartialEq)]
struct DeleteTarget {
    is_total: bool,
    id: i64,
    project_id: i64,
    /// 「总预算」/「2024年度预算」
    label: String,
}

#[derive(Clone, PartialEq)]
struct BatchImport {
    project_id: i64,
    budget_id: i64,
    file_path: String,
    rows: Option<Vec<ParsedExpense>>,
    error: String,
    parsing: bool,
    importing: bool,
    /// 批次 E：文件正拖在弹窗上（`onFileDragEnter` 置位）→「选择文件」那行高亮
    dragging: bool,
    /// 批次 E：拖进来的东西不受支持（与 `error`（解析校验失败）分开显示）
    drag_error: String,
}

#[derive(Clone, PartialEq)]
enum Dlg {
    Budget(BudgetForm),
    Expense(ExpenseForm),
    Category(CatDetail),
    Delete(DeleteTarget),
    Import(BatchImport),
}

// ── 预算导出（旧 BudgetExportDialog：分年度 1~10 / 比例或平均 / 元或万元 / 明细+汇总勾选）──

#[derive(Clone, PartialEq)]
struct ExportForm {
    project_id: i64,
    project_name: String,
    /// 总预算（万元）
    total_wan: f64,
    /// (中文类别, 万元)
    cats: Vec<(String, f64)>,
    export_detail: bool,
    export_summary: bool,
    year_detail: bool,
    year_count: usize,
    set_proportion: bool,
    proportions: Vec<u32>,
    unit_wan: bool,
}

// ─────────────────────────────────────────────────────────────────────────────
// 格式化 / 计算
// ─────────────────────────────────────────────────────────────────────────────

/// 旧 fmt：zh-CN 千分位 + 固定 2 位小数。
// 批次 J · P0：私有副本上提，转调公共件（实现见 ui.rs / state.rs）。
fn fmt(v: f64) -> String {
    crate::ui::fmt_money(v)
}

/// 旧 pctColor：浅绿(153,255,153) → 浅红(255,153,153) 线性插值，≥100% 恒浅红。
fn pct_color(pct: f64) -> AdaptiveColor {
    let ratio = (pct / 100.0).clamp(0.0, 1.0);
    let r = (153.0 + (255.0 - 153.0) * ratio).round() as u32;
    let g = (255.0 + (153.0 - 255.0) * ratio).round() as u32;
    let rgb = (r << 16) | (g << 8) | 153;
    AdaptiveColor::rgb(rgb, rgb)
}

/// 饼图 10 色配色（旧 BudgetPieChart.tsx `COLORS`，浅深主题同色）。
const PIE_COLORS: [u32; 10] = [
    0xFF9999,
    0x66B2FF,
    0x99FF99,
    0xFFCC99,
    0xCC99FF,
    0xFF99CC,
    0x99CCFF,
    0xCCFF99,
    0xFFFF99,
    0xFFB366,
];

fn pie_swatch(i: usize) -> AdaptiveColor {
    let v = PIE_COLORS[i % PIE_COLORS.len()];
    AdaptiveColor::rgb(v, v)
}

/// 文本 → f64（空串 = None；容忍千分位逗号）。
fn parse_num(text: &str) -> Option<f64> {
    let t = text.trim().replace(',', "");
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// 旧 amounts[cat] 参与求和：空/无效按 0。
fn num_or_zero(text: &str) -> f64 {
    parse_num(text).unwrap_or(0.0)
}

/// 旧 pieEntries 时间维度键：总预算按「YYYY年」，年度按「M月」，无效归「未知年/未知月」。
fn time_key(date: Option<&str>, by_year: bool) -> String {
    let raw = date.unwrap_or("");
    let mut parts = raw.split('-');
    let (y, m) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    if by_year {
        if y.len() == 4 { format!("{y}年") } else { "未知年".to_string() }
    } else {
        match m.parse::<u32>() {
            Ok(m) if (1..=12).contains(&m) => format!("{m}月"),
            _ => "未知月".to_string(),
        }
    }
}

// 批次 J · P0：私有副本上提，转调公共件（实现见 ui.rs / state.rs）。
fn today() -> String {
    crate::ui::today_str()
}

fn this_year() -> String {
    chrono::Local::now().format("%Y").to_string()
}

/// 时间戳（导出附件目录名用）：YYYYMMDD_HHMMSS。
// 批次 J · P0：私有副本上提，转调公共件（实现见 ui.rs / state.rs）。
fn stamp() -> String {
    crate::ui::export_stamp()
}

fn file_name_of(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn trim_opt(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn xlsx_filter() -> FileFilter {
    FileFilter::new("Excel", ["xlsx"])
}

/// 旧 round(x*100)/100（预算表单合计、导入预填）。
fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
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
        category: e.category.clone(),
        content: e.content.clone(),
        specification: e.specification.clone(),
        supplier: e.supplier.clone(),
        amount: e.amount,
        date: e.date.clone(),
        remarks: e.remarks.clone(),
        voucher: e.voucher_path.clone(),
        missing,
    }
}

fn cat_row_vm(r: expense::ProjectExpenseRow) -> CatRowVm {
    CatRowVm {
        id: r.id,
        year: r.year,
        content: r.content,
        supplier: r.supplier,
        amount: r.amount,
        date: r.date,
        remarks: r.remarks,
    }
}

fn plan_vm(p: &budget_plan::BudgetPlanNode) -> PlanVm {
    PlanVm {
        id: p.id,
        name: p.name.clone(),
        categories: p
            .categories
            .iter()
            .map(|c| (c.category.clone(), c.amount))
            .collect(),
    }
}

/// 编辑回填：按 CATS 顺序取金额文本（core detail 已按序，仍按 label 匹配兜底）。
fn ordered_amounts(items: &[budget::BudgetItemInput]) -> Vec<String> {
    CATS.iter()
        .map(|c| {
            items
                .iter()
                .find(|i| i.category == c.label())
                .map(|i| fmt_plain(i.amount))
                .unwrap_or_default()
        })
        .collect()
}

/// 回填进 <input> 的数字文本（无千分位，2 位小数）。
// 批次 J · P0：私有副本上提，转调公共件（实现见 ui.rs / state.rs）。
fn fmt_plain(v: f64) -> String {
    crate::ui::fmt_money_plain(v)
}

fn empty_add_form() -> BudgetForm {
    BudgetForm {
        mode: BMode::Add,
        id: 0,
        year: this_year(),
        amounts: (0..10).map(|_| String::new()).collect(),
        loading: false,
        busy: false,
        error: String::new(),
    }
}

fn empty_expense_form(budget_id: i64) -> ExpenseForm {
    ExpenseForm {
        id: 0,
        budget_id,
        loading: false,
        busy: false,
        error: String::new(),
        category: CATS[0].label().to_string(),
        content: String::new(),
        specification: String::new(),
        supplier: String::new(),
        amount: String::new(),
        date: today(),
        remarks: String::new(),
        voucher: String::new(),
    }
}

/// 支出表单 → core ExpenseInput（校验文案逐字照抄旧 ExpenseFormDialog）。
fn expense_input(f: &ExpenseForm, project_id: i64) -> Result<expense::ExpenseInput, String> {
    if f.content.trim().is_empty() {
        return Err("开支内容不能为空".to_string());
    }
    let amount = match parse_num(&f.amount) {
        Some(v) if v > 0.0 => v,
        _ => return Err("报账金额必须大于 0".to_string()),
    };
    if f.date.is_empty() {
        return Err("报账日期不能为空".to_string());
    }
    Ok(expense::ExpenseInput {
        project_id,
        budget_id: f.budget_id,
        category: f.category.clone(),
        content: f.content.trim().to_string(),
        specification: trim_opt(&f.specification),
        supplier: trim_opt(&f.supplier),
        amount,
        date: f.date.clone(),
        remarks: trim_opt(&f.remarks),
        voucher_path: trim_opt(&f.voucher),
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// core 直连（无 IPC）：失败统一弹错误横幅；写成功后 state::refresh()
// ─────────────────────────────────────────────────────────────────────────────

// 批次 J · P0：私有副本上提，转调公共件（实现见 ui.rs / state.rs）。
fn read_db<T>(what: &str, f: impl FnOnce(&Connection) -> Result<T, DbError>) -> Result<T, String> {
    state::read_db(what, "：", f)
}

// 批次 J · P0：私有副本上提，转调公共件（实现见 ui.rs / state.rs）。
fn write_db<T>(what: &str, f: impl FnOnce(&Connection) -> Result<T, DbError>) -> Result<T, String> {
    state::write_db(what, "：", f)
}

/// 预算支出记录（含凭证缺失标记）：总预算 = 并所有年度支出按 id 去重；年度 = 该预算支出。
fn node_expenses(tree: &TreeVm, node: &NodeVm) -> Vec<ExpenseVm> {
    let ids: Vec<i64> = if node.year.is_none() {
        tree.annual.iter().map(|b| b.id).collect()
    } else {
        vec![node.id]
    };
    let rows = read_db("加载支出列表失败", |c| {
        let mut seen: Vec<i64> = Vec::new();
        let mut all: Vec<Expense> = Vec::new();
        for id in &ids {
            for e in expense::list_expenses_by_budget(c, *id)? {
                if !seen.contains(&e.id) {
                    seen.push(e.id);
                    all.push(e);
                }
            }
        }
        Ok::<Vec<Expense>, DbError>(all)
    })
    .unwrap_or_default();
    mark_missing(rows)
}

/// 校验凭证文件真实性（旧 check_attachments：失败不阻断列表）。
fn mark_missing(rows: Vec<Expense>) -> Vec<ExpenseVm> {
    let paths: Vec<String> = rows.iter().filter_map(|e| e.voucher_path.clone()).collect();
    let exist = if paths.is_empty() {
        Vec::new()
    } else {
        research_toolset_core::attachments::check_attachments_exist(&paths)
    };
    rows.iter()
        .enumerate()
        .map(|(i, e)| {
            let missing = e.voucher_path.is_some()
                && !exist.get(i).copied().unwrap_or(true);
            expense_vm(e, missing)
        })
        .collect()
}

/// 日期筛选默认范围（旧 dateRange useMemo：最早 ~ 最晚报账日期）。
// 批次 J · P0：私有副本上提，转调公共件（实现见 ui.rs / state.rs）。
fn date_bounds(rows: &[ExpenseVm]) -> (String, String) {
    crate::ui::date_bounds_or_default(rows, |e| e.date.as_deref())
}

/// 旧 totalBalance / categoryBalances：总预算各类金额 − 各类年度预算累计支出。
/// None = 尚未设置总预算。
fn balance_of(tree: &TreeVm) -> Option<(f64, Vec<(String, f64)>)> {
    let total = tree.total.as_ref()?;
    let mut spent_by_cat: Vec<(String, f64)> = Vec::new();
    for ab in &tree.annual {
        for it in &ab.items {
            match spent_by_cat.iter_mut().find(|(c, _)| *c == it.category) {
                Some(hit) => hit.1 += it.spent,
                None => spent_by_cat.push((it.category.clone(), it.spent)),
            }
        }
    }
    let mut by_category = Vec::with_capacity(total.items.len());
    let mut sum = 0.0_f64;
    for item in &total.items {
        let spent = spent_by_cat
            .iter()
            .find(|(c, _)| *c == item.category)
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        let balance = round2(item.amount - spent);
        sum += item.amount - spent;
        by_category.push((item.category.clone(), balance));
    }
    Some((round2(sum), by_category))
}

// ─────────────────────────────────────────────────────────────────────────────
// 皮层积木（NSH 组件零外观，样式统一在这里；定高按钮一律 flex_row+items_center+justify_center）
// ─────────────────────────────────────────────────────────────────────────────

// 按钮皮（Kind / btn / btn_str）全站唯一，见 `crate::ui`（基准＝学术活动页）；本页只转调，不再自绘。
use crate::ui::{btn, btn_str, Kind};

/// 图标按钮（转调 `crate::ui::icon_btn`：批次 I 起与凭证按钮同皮 = 透明底、hover 蓝框淡蓝底、active 选中态描边）。
fn icon_btn(
    size: f32,
    glyph: &'static str,
    title: &'static str,
    active: impl Fn() -> bool + Clone + 'static,
    on: impl Fn() + 'static,
) -> AnyElement {
    crate::ui::icon_btn(size, glyph, title, active, || false, on)
}

/// 自绘勾选框（NSH 无图标资源，勾选态由闭包给）。
fn check_box(checked: impl Fn() -> bool + Clone + 'static, on_toggle: impl Fn(bool) + 'static) -> AnyElement {
    let c = checked.clone();
    crate::ui::check_box(checked, move || on_toggle(!c()))
}

/// 单选圆点（导出预算弹窗用）。
fn radio(on: impl Fn() -> bool + Clone + 'static, pick: impl Fn() + 'static) -> AnyElement {
    crate::ui::radio(on, pick)
}

/// 受控文本框（表单字段；decimal = 数字键盘）。
fn field(
    get: impl Fn() -> String + Clone + 'static,
    set: impl Fn(String) + 'static,
    placeholder: &'static str,
    decimal: bool,
    readonly: impl Fn() -> bool + Clone + 'static,
) -> Input {
    let ro_bg = readonly.clone();
    let mut el = input()
        .value({
            let get = get.clone();
            move || get()
        })
        .placeholder(placeholder)
        .on_change(move |text: &str| {
            let owned = text.to_string();
            set(owned);
        })
        .readonly({
            let readonly = readonly.clone();
            move || readonly()
        })
        .text_size(px(crate::ui::FS_FIELD))
        .px_2()
        .py(px(5.0))
        .h(px(30.0))
        .w_full()
        .min_w(px(0.0))
        .rounded(px(crate::ui::FIELD_RADIUS))
        .border(px(1.0))
        .border_color(move || theme().border)
        .focus(|s| s.border_color(crate::ui::accent()))
        .text_color(move || {
            if readonly() {
                theme().muted_foreground
            } else {
                theme().foreground
            }
        })
        .bg(move || {
                        if ro_bg() {
                            crate::ui::field_bg_readonly()
                        } else {
                            crate::ui::field_bg()
                        }
                    });
    if decimal {
        el = el.keyboard_type(KeyboardType::Decimal).text_right();
    }
    el
}

/// 上标签下控件（旧 .form-group）。
fn f_row(label: impl IntoReactive<SharedString> + Clone + 'static, field: impl IntoElement) -> View {
    view()
        .gap(px(4.0))
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(field)
}

fn muted(value: impl IntoReactive<SharedString> + 'static, size: f32) -> View {
    view().child(
        text(value)
            .text_size(px(size))
            .text_color(move || theme().muted_foreground),
    )
}

/// 旧 .hint 红字（加载失败 / 操作失败提示）。
fn error_note(prefix: &'static str, message: impl Fn() -> String + 'static) -> AnyElement {
    view()
        .py(px(10.0))
        .child(
            text(move || format!("{prefix}{}", message()))
                .text_size(px(13.0))
                .text_color(AdaptiveColor::rgb(crate::ui::ERROR_FG, crate::ui::ERROR_FG)),
        )
        .into_element()
}

/// 表单内错误条（旧 .form-error）。
// 批次 J · P0：私有副本上提，转调公共件（实现见 ui.rs / state.rs）。
fn form_error(text_value: impl Fn() -> String + 'static) -> AnyElement {
    crate::ui::form_error(text_value)
}

/// 表单内蓝底信息条（旧 .form-info）。
// 批次 J · P0：私有副本上提，转调公共件（实现见 ui.rs / state.rs）。
fn form_info(shown: impl Fn() -> bool + 'static, msg: &'static str) -> AnyElement {
    crate::ui::form_info(shown, msg)
}

/// 表头单元格（旧 `.data-table thead th`：12px / --text-secondary / **居中** + 列间 1px
/// 右分隔线；`right` = 右对齐（旧页未用，保留给自加列），首列用 [`head_cell_left`]）。
fn head_cell(
    label: impl IntoReactive<SharedString> + 'static,
    width: f32,
    right: bool,
    flex: bool,
) -> View {
    let mut v = view()
        .flex_row()
        .items_center()
        .px_2()
        .min_w(px(0.0))
        .overflow_hidden()
        .flex_shrink_0()
        .border_r(px(1.0))
        .border_color(move || theme().border)
        .when(right, |v| v.justify_end())
        .when(!right, |v| v.justify_center());
    v = if flex {
        v.flex_grow(1.0).flex_shrink(1.0).basis(px(0.0))
    } else {
        v.w(px(width))
    };
    v.child(
        text(label)
            .truncate()
            .text_size(px(12.0))
            .text_color(move || theme().muted_foreground),
    )
}

/// 末列表头（旧 `th:last-child { border-right: none }`）。
fn head_cell_last(
    label: impl IntoReactive<SharedString> + 'static,
    width: f32,
    right: bool,
    flex: bool,
) -> View {
    head_cell(label, width, right, flex).border_r(px(0.0))
}

/// 数据单元格（行高 32、溢出省略；flex = 伸缩列）。
fn cell_text(
    value: impl IntoReactive<SharedString> + 'static,
    width: f32,
    right: bool,
    center: bool,
    flex: bool,
) -> View {
    let mut v = view()
        .flex_row()
        .items_center()
        .px_2()
        .overflow_hidden()
        .min_w(px(0.0))
        .flex_shrink_0()
        .when(right, |v| v.justify_end())
        .when(center, |v| v.justify_center());
    v = if flex {
        v.flex_grow(1.0).flex_shrink(1.0).basis(px(0.0))
    } else {
        v.w(px(width))
    };
    v.child(
        text(value)
            .truncate()
            .text_size(px(13.0))
            .text_color(move || theme().foreground),
    )
}

/// select 自绘触发器（NSH select 默认触发器不显示当前值 → 一律自绘：文本 + ▾）。
/// `width = None` → 撑满父行（flex_1）。
fn sel_trigger(
    label: impl IntoReactive<SharedString> + Clone + 'static,
    width: Option<f32>,
    height: f32,
) -> View {
    let v = view()
        .h(px(height))
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .rounded(px(crate::ui::FIELD_RADIUS))
        .border(px(1.0))
        .border_color(move || theme().border)
        .focus(|s| s.border_color(crate::ui::accent()))
        .cursor_pointer()
        .bg(crate::ui::field_bg());
    let v = match width {
        Some(w) => v.w(px(w)),
        None => v.flex_1().min_w(px(0.0)),
    };
    v.child(
        text(label)
            .text_size(px(crate::ui::FS_FIELD))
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
}

/// 执行率（旧 ProgressBar）：amount<=0 → 「—」；轨道 --track-bg + 填充 pct% + `pct.toFixed(2)%`。
fn progress_cell(amount: f64, spent: f64) -> AnyElement {
    if amount <= 0.0 {
        return muted("—", 12.5).into_element();
    }
    let pct = ((spent / amount) * 100.0).min(100.0);
    let fill = (pct / 100.0) as f32;
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .w_full()
        .child(
            view()
                .flex_1()
                .min_w(px(90.0))
                .h(px(10.0))
                .rounded(px(5.0))
                .overflow_hidden()
                // 旧 `.progress-track{background:var(--track-bg)}`
                .bg(move || crate::ui::track_bg())
                .child(
                    view()
                        .h_full()
                        .w(move || percentage(fill))
                        .rounded(px(5.0))
                        .bg(move || pct_color(pct)),
                ),
        )
        .child(
            text(format!("{:.2}%", pct))
                .text_size(px(12.0))
                .w(px(50.0))
                .flex_shrink_0()
                .text_right()
                .tabular_nums()
                // 旧 `.progress-text{color:var(--text-secondary)}`
                .text_color(move || crate::ui::ink_secondary()),
        )
        .into_element()
}

 /// 弹窗外壳：转调全站唯一的 `crate::ui::dialog_shell`（三段式 · 旧 `.dialog-container`）。
fn modal(
    title: impl IntoReactive<SharedString> + Clone + 'static,
    width: f32,
    on_close: impl Fn() + Clone + 'static,
    body: impl IntoElement,
    footer: Vec<AnyElement>,
) -> AnyElement {
    // 全站唯一实现见 `ui::dialog_shell`（三段内衬 / 遮罩 / 阴影都按旧 `.dialog-container`）
    crate::ui::dialog_shell(title, width, on_close, body, footer)
}


// 批次 J · P0：私有副本上提，转调公共件（实现见 ui.rs / state.rs）。
fn footer_btns(btns: Vec<AnyElement>) -> Vec<AnyElement> {
    crate::ui::footer_btns(btns)
}

// ─────────────────────────────────────────────────────────────────────────────
// 表格皮（旧 .table-frame + .data-table）
//
// NSH 的 flex 行里「固定宽 + flex:1」混排不会按 CSS 那样把剩余空间只给伸缩列
// （见 NOTES-API.md），旧 `<table>` 的列宽语义用 CSS grid 行复刻：同一 template
// 分别套在表头行与每个数据行上 → 逐列对齐，`1fr` = 旧金额列均分剩余宽度。
// 注：NSH grid 里 `minmax(96px,1fr)` 会把后面的轨道挤成 0（末列内容消失），故只用 `1fr`。
// ─────────────────────────────────────────────────────────────────────────────

/// 预算树 grid 行（旧 `<tr>`）：列模板来自 `ctl.tcols`（批次 D：可拖宽）。
fn grid_row(ctl: Ctl, cells: Vec<AnyElement>, height: f32) -> View {
    ctl.tcols.row(cells, height)
}

/// grid 表头行（旧 thead tr：--header-bg + 1px 下边线）。
fn grid_head(ctl: Ctl, cells: Vec<AnyElement>) -> View {
    crate::ui::head_row(ctl.tcols.row(cells, crate::ui::ROW_MIN_H))
}

/// grid 表头格（旧 th：12px --text-secondary、默认居中、列间 1px 右分隔线；
/// `first` = 旧 `th:first-child` 左对齐 + padding-left 12，`last` = 旧 `th:last-child` 去分隔线）。
fn g_head(ctl: Ctl, i: usize, label: impl IntoReactive<SharedString> + 'static) -> AnyElement {
    // 旧 `thead th`：12px / **500** / pad 8 / 居中 / 列间右竖线；首列左对齐 + padding-left 12
    let h = if i == 0 {
        crate::ui::Head::left().pad_left(12.0)
    } else {
        crate::ui::Head::default()
    };
    let h = if i + 1 == ctl.tcols.count() { h.last() } else { h };
    ctl.tcols.head(i, label, h).into_element()
}

/// grid 数据格（旧 td：13px、padding 4/8、`right` = 金额列右对齐、`center` = 居中；
/// `soft` = 旧 `.tree-child td` 次要色）。
fn g_cell(
    ctl: Ctl,
    value: impl IntoReactive<SharedString> + Clone + 'static,
    right: bool,
    center: bool,
    soft: bool,
) -> AnyElement {
    // 旧 `tbody td`：12px（此前 13）；`td.num` 才 tabular；分隔线画在行上 → 格子 .line(false)
    let t = if right {
        crate::ui::Td::num()
    } else if center {
        crate::ui::Td::center()
    } else {
        crate::ui::Td::left()
    };
    let t = t.line(false);
    let t = if soft { t.secondary() } else { t };
    ctl.tcols.cell(value, t).into_element()
}

/// 父行（总预算 / 年度）数值格：旧 `tr.tree-parent td{font-weight:600}`，其余同 `g_cell(.., right=true)`。
fn g_cell_b(ctl: Ctl, value: impl IntoReactive<SharedString> + Clone + 'static) -> AnyElement {
    ctl.tcols
        .cell(value, crate::ui::Td::num().line(false).strong())
        .into_element()
}

/// grid 容器格（放进度条 / 按钮等非文本内容；`pad` = 与 td 同的 8px 横向内衬）。
fn g_box(content: AnyElement, pad: bool) -> AnyElement {
    if pad {
        return crate::ui::cell_box(content, crate::ui::Td::left().line(false)).into_element();
    }
    view()
        .flex_row()
        .items_center()
        .min_w(px(0.0))
        .overflow_hidden()
        .child(content)
        .into_element()
}

fn table_frame(cells: Vec<AnyElement>) -> View {
    // 旧 `.table-frame`：1px --border + radius 8 + **无底色**
    crate::ui::table_frame(false).child(cells)
}

fn table_head(cells: Vec<AnyElement>) -> View {
    crate::ui::head_row(
        view()
            .flex_row()
            .items_center()
            .w_full()
            .min_h(px(crate::ui::ROW_MIN_H))
            .child(cells),
    )
}

fn row_band(cells: Vec<AnyElement>, height: f32) -> View {
    view()
        .flex_row()
        .items_center()
        .w_full()
        .min_h(px(height))
        .flex_shrink_0()
        .child(cells)
}
// ═════════════════════════════════════════════════════════════════════════
// 状态层（Ctl） —— 页内信号、数据装载（core 直连）、写库与联动动作
// ═════════════════════════════════════════════════════════════════════════

/// 支出表排序键（旧 SortKey）。
#[derive(Clone, Copy, PartialEq, Eq)]
enum SortKey {
    Category,
    Content,
    Specification,
    Supplier,
    Amount,
    Date,
    Remarks,
}

impl SortKey {
    fn label(self) -> &'static str {
        match self {
            SortKey::Category => "费用类别",
            SortKey::Content => "开支内容",
            SortKey::Specification => "规格型号",
            SortKey::Supplier => "供应商",
            SortKey::Amount => "报账金额(元)",
            SortKey::Date => "报账日期",
            SortKey::Remarks => "备注",
        }
    }
}

/// 「选择预算计划导入」弹窗状态（旧 importDialogOpen + budgetPlans + importPlanId）。
#[derive(Clone, PartialEq)]
struct PlanPick {
    plans: Vec<PlanVm>,
    sel: i64,
}

/// 页面全部状态。Signal / Memo 皆 Copy，回调可随便 Fn 捕获（不攒 Rc<dyn Fn>）。
#[derive(Clone, Copy)]
struct Ctl {
    // ── 工具栏与联动 ──
    project: Signal<Option<i64>>,
    /// 选中预算节点 id（0 = 回落总预算 / 首个年度）
    node_id: Signal<i64>,
    /// 展开的预算节点 id（默认全折叠）
    expanded: Signal<Vec<i64>>,
    /// false = 类别分布，true = 时间分布
    pie_time: Signal<bool>,
    /// 支出管理子页目标 (budget_id, year)；Some = 子页激活
    expense_view: Signal<Option<(i64, i64)>>,
    /// 旧 setError：placeholder 红字
    error: Signal<String>,
    /// 旧 isLoadingPlans
    import_busy: Signal<bool>,

    // ── 弹窗 ──
    dlg: Signal<Option<Dlg>>,
    plan: Signal<Option<PlanPick>>,

    // ── 支出子页 ──
    picked: Signal<Vec<i64>>,
    f_cat: Signal<String>,
    f_min: Signal<String>,
    f_max: Signal<String>,
    f_start: Signal<String>,
    f_end: Signal<String>,
    f_kw: Signal<String>,
    /// 日期范围一次性回填（旧 boundsInitRef）
    bounds_init: Signal<bool>,
    sort_key: Signal<SortKey>,
    sort_asc: Signal<bool>,
    export_menu: Signal<bool>,
    /// 导出下拉的锚点（按下处的页面坐标）
    export_xy: Signal<(f32, f32)>,
    /// 展开凭证菜单的行 id（-1 = 无）
    voucher_menu: Signal<i64>,
    /// 批次 F：文件正拖在某个凭证＋号上（行 id；-1 = 没有）。
    voucher_drop: Signal<i64>,
    /// 凭证菜单锚点（旧 `.voucher-menu` 的 left/top，取自 `PressEvent`）。
    voucher_xy: Signal<(f32, f32)>,
    /// 支出表列宽（批次 D：旧 `colWidths` + `.th-resizer`，让位列出厂宽 180 = 「开支内容」）
    xcols: crate::ui::Cols,
    /// 预算树列组（批次 D：首列/执行率/操作可拖宽，金额三列 `1fr` 让位）。
    tcols: crate::ui::Cols,
    sub_error: Signal<String>,
    confirming_delete: Signal<bool>,
    deleting: Signal<bool>,

    // ── 数据（同步查询写入的槽位） ──
    projects: Signal<Vec<ProjectVm>>,
    tree: Signal<TreeVm>,
    /// 当前选中节点的支出（饼图数据源，万元聚合前的原始行）
    node_exp: Signal<Vec<ExpenseVm>>,
    /// 子页支出全量
    sub_rows: Signal<Vec<ExpenseVm>>,

    // ── 派生 ──
    cur_project: Memo<Option<ProjectVm>>,
    node: Memo<Option<NodeVm>>,
    pie: Memo<Vec<PieVm>>,
    balances: Memo<Option<(f64, Vec<(String, f64)>)>>,
    filtered: Memo<Vec<ExpenseVm>>,
}

// ───────────────────────────── Ctl：查询与动作 ─────────────────────────────

impl Ctl {
    /// 旧 alert(...)。
    fn info(self, msg: impl Into<String>) {
        let msg = SharedString::from(msg.into());
        spawn(async move {
            let _ = alert_dialog()
                .title("提示")
                .description(msg)
                .action("ok", "确定")
                .show()
                .await;
        });
    }

    fn pid(self) -> i64 {
        self.project.get_untracked().unwrap_or(-1)
    }

    /// 旧 changeSelectedId：写页内 + App 层持久化（NSH = fund_project 通道）。
    fn select_project(self, id: Option<i64>) {
        self.project.set(id);
        state::ctx().fund_project.set(id);
        self.node_id.set(0);
        self.expanded.set(Vec::new());
        self.expense_view.set(None);
        self.dlg.set(None);
        self.plan.set(None);
        self.picked.set(Vec::new());
        self.error.set(String::new());
    }

    /// 旧各 useEffect 合并：项目列表 + 预算树 + 当前节点支出（+ 子页支出）。
    /// 由 effect 驱动：首帧、切项目、任何写库（`state::refresh()`）后各跑一次。
    fn reload_all(self) {
        self.reload_projects_and_tree();
        if self.expense_view.get_untracked().is_some() {
            self.reload_sub();
        }
    }

    /// 旧 useEffect[selectedId]：拉预算树 + 默认选中总预算（无则首个年度预算）。
    fn reload_projects_and_tree(self) {
        let list = match read_db("加载项目列表失败", |c| project::list_projects(c)) {
            Ok(v) => v
                .into_iter()
                .map(|p| ProjectVm {
                    id: p.id,
                    name: p.name,
                    code: p.financial_code.unwrap_or_default(),
                    total_budget: p.total_budget,
                })
                .collect(),
            Err(e) => {
                self.error.set(e);
                Vec::new()
            }
        };
        self.projects.set(list);
        let id = self.pid();
        if id <= 0 {
            self.tree.set(TreeVm::default());
            self.node_id.set(0);
            self.node_exp.set(Vec::new());
            return;
        }
        match read_db("加载预算树失败", |c| budget::list_project_budgets(c, id)) {
            Ok(t) => {
                let vm = tree_vm(&t);
                self.tree.set(vm.clone());
                let want = self.node_id.get_untracked();
                let next = if want > 0 && vm.find(want).is_some() {
                    want
                } else {
                    vm.default_node().map(|n| n.id).unwrap_or(0)
                };
                self.node_id.set(next);
                self.error.set(String::new());
            }
            Err(e) => {
                self.error.set(e);
                self.tree.set(TreeVm::default());
                self.node_id.set(0);
            }
        }
        self.reload_node_expenses();
    }

    /// 旧 useEffect[selectedNode]：总预算 = 并所有年度支出（按 id 去重）；年度 = 该预算支出。
    fn reload_node_expenses(self) {
        let tree = self.tree.get_untracked();
        let Some(node) = tree.find(self.node_id.get_untracked()).cloned().or_else(|| tree.default_node().cloned()) else {
            self.node_exp.set(Vec::new());
            return;
        };
        self.node_exp.set(node_expenses(&tree, &node));
    }

    /// 子页支出数据：list_expenses(budgetId) + 校验附件是否被程序外删除。
    /// 旧 boundsInitRef：首次拿到数据时一次性回填日期范围（用户清空后不再回填）。
    fn reload_sub(self) {
        let Some((budget_id, _year)) = self.expense_view.get_untracked() else {
            self.sub_rows.set(Vec::new());
            return;
        };
        let rows = match read_db("加载支出列表失败", |c| expense::list_expenses_by_budget(c, budget_id))
        {
            Ok(rows) => mark_missing(rows),
            Err(e) => {
                self.sub_error.set(e);
                Vec::new()
            }
        };
        self.sub_rows.set(rows);
        if !self.bounds_init.get_untracked() {
            self.bounds_init.set(true);
            let (min, max) = date_bounds(&self.sub_rows.get_untracked());
            self.f_start.set(min);
            self.f_end.set(max);
        }
    }

    fn toggle_expand(self, id: i64) {
        self.expanded.update(|v| match v.iter().position(|x| *x == id) {
            Some(i) => {
                v.remove(i);
            }
            None => v.push(id),
        });
    }

    /// 折叠态读取（渲染期调用：读信号=订阅，展开/折叠才会驱动重绘）。
    fn is_expanded(self, id: i64) -> bool {
        self.expanded.get().iter().any(|x| *x == id)
    }

    // ── 预算三键（旧 handleAddBudget / handleEditBudget / handleDeleteBudget） ──

    fn add_budget(self) {
        if self.pid() <= 0 {
            self.info("请先选择一个项目");
            return;
        }
        let tree = self.tree.get_untracked();
        if !tree.total.as_ref().is_some_and(|n| n.total > 0.0) {
            self.info("请先设置总预算（在总预算行编辑金额）后再添加年度预算");
            return;
        }
        self.dlg.set(Some(Dlg::Budget(empty_add_form())));
    }

    fn edit_budget(self) {
        let Some(node) = self.node.get_untracked() else {
            self.info("请在表格中先选中一行预算进行编辑");
            return;
        };
        let form = if node.year.is_some() {
            read_db("查询年度预算失败", |c| budget::get_annual_budget_by_id(c, node.id))
                .ok()
                .flatten()
                .map(|d| BudgetForm {
                    mode: BMode::Update,
                    id: d.id,
                    year: d.year.to_string(),
                    amounts: ordered_amounts(&d.items),
                    loading: false,
                    busy: false,
                    error: String::new(),
                })
        } else {
            read_db("查询总预算失败", |c| budget::get_total_budget_by_id(c, node.id))
                .ok()
                .flatten()
                .map(|d| BudgetForm {
                    mode: BMode::Total,
                    id: d.id,
                    year: String::new(),
                    amounts: ordered_amounts(&d.items),
                    loading: false,
                    busy: false,
                    error: String::new(),
                })
        };
        match form {
            Some(f) => self.dlg.set(Some(Dlg::Budget(f))),
            None => self.info("未找到该预算，可能已被删除。请刷新后重试。"),
        }
    }

    fn delete_budget(self) {
        let Some(node) = self.node.get_untracked() else {
            self.info("请先选中要删除的预算行");
            return;
        };
        let label = match node.year {
            Some(y) => format!("{y}年度预算"),
            None => "总预算".to_string(),
        };
        self.dlg.set(Some(Dlg::Delete(DeleteTarget {
            is_total: node.year.is_none(),
            id: node.id,
            project_id: self.pid(),
            label,
        })));
    }

    /// 旧 confirmDeleteBudget：级联删除预算（及关联支出）→ 刷新树 + 默认选中 + 图表重拉。
    fn confirm_delete_budget(self, target: DeleteTarget) {
        let out = if target.is_total {
            write_db("删除预算失败", |c| budget::delete_total_budget(c, target.project_id))
        } else {
            write_db("删除预算失败", |c| budget::delete_annual_budget(c, target.id))
        };
        match out {
            Ok(()) => {
                self.dlg.set(None);
                self.node_id.set(0);
            }
            Err(e) => self.info(format!("删除预算失败：{e}")),
        }
    }

    /// 旧 handleSubmitBudget：按 mode 分发 add / update / total。
    fn submit_budget(self, form: BudgetForm) {
        let total = round2(CATS.iter().enumerate().fold(0.0_f64, |sum, (i, _c)| {
            sum + num_or_zero(form.amounts.get(i).map(String::as_str).unwrap_or(""))
        }));
        // 校验（旧 handleSubmit 逐条）
        if form.mode != BMode::Total {
            if form.mode == BMode::Update && form.year.trim().parse::<i64>().is_err() {
                self.update_budget_field(|f| f.error = "年度数据加载异常，请关闭重试".to_string());
                return;
            }
            if form.mode == BMode::Add {
                let y = form.year.trim().parse::<i64>();
                if !matches!(y, Ok(y) if (1900..=2100).contains(&y)) {
                    self.update_budget_field(|f| f.error = "请输入有效的年度（如 2024）".to_string());
                    return;
                }
            }
        }
        if total <= 0.0 {
            self.update_budget_field(|f| {
                f.error = "总金额必须大于 0，请至少为一个科目填入金额".to_string()
            });
            return;
        }
        if form.mode == BMode::Total {
            let ptb = self.cur_project.get_untracked().and_then(|p| p.total_budget);
            if let Some(ptb) = ptb {
                if (total - ptb).abs() > 1e-6 {
                    self.update_budget_field(|f| {
                        f.error = format!(
                            "预算总计 {total:.2} 万元与项目总经费 {ptb:.2} 万元不一致，请调整科目金额"
                        );
                    });
                    return;
                }
            }
        }
        let items: Vec<budget::BudgetItemInput> = CATS
            .iter()
            .enumerate()
            .map(|(i, c)| budget::BudgetItemInput {
                category: c.label().to_string(),
                amount: num_or_zero(form.amounts.get(i).map(String::as_str).unwrap_or("")),
            })
            .collect();
        self.update_budget_field(|f| {
            f.busy = true;
            f.error = String::new();
        });
        let out = match form.mode {
            BMode::Update => read_db("更新年度预算失败", |c| {
                budget::update_annual_budget(c, form.id, total, &items)
            })
            .map(|_| None),
            BMode::Total => read_db("更新总预算失败", |c| {
                budget::update_total_budget(c, form.id, total, &items)
            })
            .map(|_| None),
            BMode::Add => {
                let year = form.year.trim().parse::<i64>().unwrap_or(0);
                read_db("新增年度预算失败", |c| {
                    budget::add_annual_budget(
                        c,
                        budget::AnnualBudgetInput {
                            project_id: self.pid(),
                            year,
                            total_amount: total,
                            items,
                        },
                    )
                })
                .map(Some)
            }
        };
        match out {
            Ok(new_id) => {
                // 旧 handleSubmitBudget：add 模式选中新建年度预算
                if let Some(id) = new_id {
                    self.node_id.set(id);
                }
                self.dlg.set(None);
                state::refresh();
            }
            Err(e) => self.update_budget_field(|f| {
                f.busy = false;
                f.error = e;
            }),
        }
    }

    /// 就地改预算表单（错误条 / loading 态）。
    fn update_budget_field(self, f: impl FnOnce(&mut BudgetForm)) {
        self.dlg.update(|d| {
            if let Some(Dlg::Budget(form)) = d.as_mut() {
                f(form);
            }
        });
    }

    // ── 从预算编制导入（旧 handleImportBudgetPlan / confirmImportPlan） ──

    fn import_budget_plan(self) {
        if self.pid() <= 0 {
            self.info("请先选择一个项目");
            return;
        }
        let tree = self.tree.get_untracked();
        if !tree.total.as_ref().is_some_and(|n| n.total > 0.0) {
            self.info("请先设置总预算（在总预算行编辑金额）后再导入年度预算");
            return;
        }
        self.import_busy.set(true);
        match read_db("获取预算计划失败", |c| budget_plan::list_budget_plans(c)) {
            Ok(list) if list.is_empty() => {
                self.import_busy.set(false);
                self.info("没有可用的预算计划。");
            }
            Ok(list) => {
                let plans: Vec<PlanVm> = list.iter().map(plan_vm).collect();
                let sel = plans[0].id;
                self.plan.set(Some(PlanPick { plans, sel }));
                self.import_busy.set(false);
            }
            Err(e) => {
                self.import_busy.set(false);
                self.info(format!("获取预算计划失败：{e}"));
            }
        }
    }

    /// 旧 confirmImportPlan：计划类别金额（元）÷10000 → 万元预填，缺类填 0。
    fn confirm_import_plan(self) {
        let Some(pick) = self.plan.get_untracked() else {
            return;
        };
        let Some(plan) = pick.plans.iter().find(|p| p.id == pick.sel) else {
            return;
        };
        let amounts: Vec<String> = CATS
            .iter()
            .map(|c| {
                plan.categories
                    .iter()
                    .find(|(name, _)| name == c.label())
                    .filter(|(_, amount)| *amount > 0.0)
                    .map(|(_, amount)| fmt_plain(round2(amount / 10000.0)))
                    .unwrap_or_else(|| "0".to_string())
            })
            .collect();
        self.plan.set(None);
        self.dlg.set(Some(Dlg::Budget(BudgetForm {
            amounts,
            ..empty_add_form()
        })));
    }

    // ── 科目支出明细（旧 setCategoryDetail + CategoryExpensesDialog） ──

    fn show_category(self, node: NodeVm, item: ItemVm) {
        let scope_label = match node.year {
            Some(y) => format!("{y}年度"),
            None => String::new(),
        };
        let budget_id = node.year.map(|_| node.id);
        let (rows, err) = match read_db("加载失败", |c| {
            expense::list_project_expenses_by_category(c, self.pid(), &item.category, budget_id)
        }) {
            Ok(v) => (v.into_iter().map(cat_row_vm).collect::<Vec<_>>(), String::new()),
            Err(e) => (Vec::new(), e),
        };
        self.dlg.set(Some(Dlg::Category(CatDetail {
            category: item.category,
            budget_amount: item.amount,
            scope_label,
            error: err,
            rows,
            by_amount: false,
            asc: false,
        })));
    }

    // ── 支出管理子页 ──

    /// 旧 setExpenseView：进子页（勾选/筛选复位，日期范围由 reload_sub 一次性回填）。
    fn enter_expense(self, budget_id: i64, year: i64) {
        // 批次 I：进支出管理子页 = 一个导航帧，入全局历史栈（侧栏返回可退回预算树）。
        state::nav_push(state::NavFrame::FundExpense { budget: budget_id, year });
        self.enter_expense_impl(budget_id, year);
    }

    /// 命令重入口（全局返回重进子页）：不再 push，避免同帧在栈里来回跳。
    fn enter_expense_impl(self, budget_id: i64, year: i64) {
        self.expense_view.set(Some((budget_id, year)));
        self.picked.set(Vec::new());
        self.f_cat.set(FILTER_ALL.to_string());
        self.f_min.set(String::new());
        self.f_max.set(String::new());
        self.f_kw.set(String::new());
        self.bounds_init.set(false);
        self.sort_key.set(SortKey::Date);
        self.sort_asc.set(false);
        self.export_menu.set(false);
        self.voucher_menu.set(-1);
        self.sub_error.set(String::new());
        self.confirming_delete.set(false);
        self.reload_sub();
    }

    /// 旧 onBack：返回预算树（刷新树 + 图表数据重拉）。
    fn back_from_expense(self) {
        self.expense_view.set(None);
        self.voucher_menu.set(-1);
        self.export_menu.set(false);
        self.reload_projects_and_tree();
    }

    fn reset_filters(self) {
        self.f_cat.set(FILTER_ALL.to_string());
        self.f_min.set(String::new());
        self.f_max.set(String::new());
        let (min, max) = date_bounds(&self.sub_rows.get_untracked());
        self.f_start.set(min);
        self.f_end.set(max);
        self.f_kw.set(String::new());
        self.sort_key.set(SortKey::Date);
        self.sort_asc.set(false);
    }

    /// 旧 toggleSort：同列翻转方向，新列默认升序（日期列默认倒序）。
    fn toggle_sort(self, key: SortKey) {
        if self.sort_key.get_untracked() == key {
            let asc = self.sort_asc.get_untracked();
            self.sort_asc.set(!asc);
        } else {
            self.sort_key.set(key);
            self.sort_asc.set(key != SortKey::Date);
        }
    }

    fn select_node(self, id: i64) {
        self.node_id.set(id);
    }

    fn toggle_select(self, id: i64) {
        self.picked.update(|v| match v.iter().position(|x| *x == id) {
            Some(i) => {
                v.remove(i);
            }
            None => v.push(id),
        });
    }

    /// 行空白处点击 = 单选切换（只选它；再点同一行取消）。多选走勾选框/全选。
    fn select_only(self, id: i64) {
        self.picked.update(|v| {
            let only = v.len() == 1 && v[0] == id;
            v.clear();
            if !only {
                v.push(id);
            }
        });
    }

    /// 旧 toggleSelectAll：全选 → 清空；否则全选当前筛选结果。
    fn toggle_select_all(self) {
        let rows = self.filtered.get_untracked();
        let picked = self.picked.get_untracked();
        if picked.len() == rows.len() && !rows.is_empty() {
            self.picked.set(Vec::new());
        } else {
            self.picked.set(rows.iter().map(|r| r.id).collect());
        }
    }

    fn open_add_expense(self) {
        let Some((budget_id, _)) = self.expense_view.get_untracked() else {
            return;
        };
        self.dlg
            .set(Some(Dlg::Expense(empty_expense_form(budget_id))));
    }

    fn open_edit_expense(self) {
        if self.picked.get_untracked().len() != 1 {
            self.info("请选中一行支出进行编辑");
            return;
        }
        let Some(id) = self.picked.get_untracked().first().copied() else {
            return;
        };
        let detail = read_db("查询支出失败", |c| expense::get_expense_by_id(c, id))
            .ok()
            .flatten();
        let Some(e) = detail else {
            self.info("未找到该支出记录，可能已被删除。");
            return;
        };
        self.dlg.set(Some(Dlg::Expense(ExpenseForm {
            id: e.id,
            budget_id: e.budget_id,
            loading: false,
            busy: false,
            error: String::new(),
            category: e.category,
            content: e.content,
            specification: e.specification.unwrap_or_default(),
            supplier: e.supplier.unwrap_or_default(),
            amount: e.amount.map(|v| fmt_plain(v)).unwrap_or_default(),
            date: e.date.unwrap_or_else(today),
            remarks: e.remarks.unwrap_or_default(),
            voucher: e.voucher_path.unwrap_or_default(),
        })));
    }

    fn update_expense_field(self, f: impl FnOnce(&mut ExpenseForm)) {
        self.dlg.update(|d| {
            if let Some(Dlg::Expense(form)) = d.as_mut() {
                f(form);
            }
        });
    }

    /// 旧 handleSubmitExpense：分发 add / update → 清勾选 + refresh + 联动。
    fn submit_expense(self, form: ExpenseForm) {
        let Some(project_id) = read_db("查询预算失败", |c| budget_project(c, form.budget_id))
            .ok()
            .filter(|v| *v > 0)
        else {
            self.info("请先选择项目");
            return;
        };
        let input = match expense_input(&form, project_id) {
            Ok(v) => v,
            Err(e) => {
                self.update_expense_field(|f| f.error = e);
                return;
            }
        };
        self.update_expense_field(|f| {
            f.busy = true;
            f.error = String::new();
        });
        let out = if form.id > 0 {
            read_db("更新支出失败", |c| expense::update_expense(c, form.id, input))
        } else {
            read_db("新增支出失败", |c| expense::add_expense(c, input)).map(|_| ())
        };
        match out {
            Ok(()) => {
                state::refresh();
                self.dlg.set(None);
                self.picked.set(Vec::new());
            }
            Err(e) => self.update_expense_field(|f| {
                f.busy = false;
                f.error = e;
            }),
        }
    }

    fn ask_delete_expenses(self) {
        let ids = self.picked.get_untracked();
        if ids.is_empty() {
            self.info("请先勾选要删除的支出行");
            return;
        }
        self.confirming_delete.set(true);
    }

    /// 旧 confirmDelete。
    fn confirm_delete_expenses(self) {
        let ids = self.picked.get_untracked();
        if ids.is_empty() {
            self.confirming_delete.set(false);
            return;
        }
        self.deleting.set(true);
        match read_db("删除支出失败", |c| expense::delete_expenses(c, &ids)) {
            Ok(_) => {
                state::refresh();
                self.picked.set(Vec::new());
                self.confirming_delete.set(false);
                self.deleting.set(false);
                self.reload_sub();
            }
            Err(e) => {
                self.sub_error.set(e);
                self.confirming_delete.set(false);
                self.deleting.set(false);
            }
        }
    }
}

/// 查支出所属预算的项目（旧凭证上下文与日志用）。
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

#[component]
pub fn Page() -> impl IntoElement {
    let ctx = state::ctx();
    // 初始项目：跨页预选优先，其次经费页上次所选（旧 App 受控 selectedProjectId）
    let initial = state::take_pending_project().or(ctx.fund_project.get_untracked());

    // ── 页内信号 ──
    let project = signal(initial);
    let node_id = signal(0_i64);
    let expanded = signal(Vec::<i64>::new());
    let pie_time = signal(false);
    let expense_view = signal(None::<(i64, i64)>);
    let error = signal(String::new());
    let import_busy = signal(false);
    let dlg = signal(None::<Dlg>);
    let plan = signal(None::<PlanPick>);
    let picked = signal(Vec::<i64>::new());
    let f_cat = signal(FILTER_ALL.to_string());
    let f_min = signal(String::new());
    let f_max = signal(String::new());
    let f_start = signal(String::new());
    let f_end = signal(String::new());
    let f_kw = signal(String::new());
    let bounds_init = signal(false);
    let sort_key = signal(SortKey::Date);
    let sort_asc = signal(false);
    let export_menu = signal(false);
    let export_xy = signal((0.0_f32, 0.0_f32));
    let voucher_xy = signal((0.0_f32, 0.0_f32));
    let voucher_menu = signal(-1_i64);
    let voucher_drop = signal(-1_i64);
    let sub_error = signal(String::new());
    let confirming_delete = signal(false);
    let deleting = signal(false);
    let projects = signal(Vec::<ProjectVm>::new());
    let tree = signal(TreeVm::default());
    let node_exp = signal(Vec::<ExpenseVm>::new());
    let sub_rows = signal(Vec::<ExpenseVm>::new());

    // ── 派生查询 ──
    let cur_project = computed(move || match project.get() {
        Some(id) => projects.get().into_iter().find(|p| p.id == id),
        None => None,
    });
    let node = computed(move || {
        let t = tree.get();
        let want = node_id.get();
        if want > 0 {
            if let Some(n) = t.find(want) {
                return Some(n.clone());
            }
        }
        t.default_node().cloned()
    });
    let balances = computed(move || balance_of(&tree.get()));
    // 旧 pieEntries：选中节点支出（元 ÷10000 → 万元）按类别 / 时间聚合，降序
    let pie = computed(move || {
        let by_year = match node.get() {
            Some(n) => n.year.is_none(),
            None => true,
        };
        let by_time = pie_time.get();
        let mut sums: Vec<(String, f64)> = Vec::new();
        for e in node_exp.get() {
            let key = if by_time {
                time_key(e.date.as_deref(), by_year)
            } else {
                e.category.clone()
            };
            let wan = e.amount.unwrap_or(0.0) / 10000.0;
            match sums.iter_mut().find(|(k, _)| *k == key) {
                Some(hit) => hit.1 += wan,
                None => sums.push((key, wan)),
            }
        }
        sums.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        sums.into_iter().map(|(label, value)| PieVm { label, value }).collect()
    });
    // 旧 filteredExpenses：内存过滤 + 表头排序（id 兜底稳定次序）
    let filtered = computed(move || {
        let cat = f_cat.get();
        let min = parse_num(&f_min.get());
        let max = parse_num(&f_max.get());
        let start = f_start.get();
        let end = f_end.get();
        let kw = f_kw.get().trim().to_lowercase().to_string();
        let key = sort_key.get();
        let asc = sort_asc.get();
        let mut list: Vec<ExpenseVm> = sub_rows
            .get()
            .into_iter()
            .filter(|e| {
                if cat != FILTER_ALL && e.category != cat {
                    return false;
                }
                let amt = e.amount.unwrap_or(0.0);
                if min.is_some_and(|v| amt < v) {
                    return false;
                }
                if max.is_some_and(|v| amt > v) {
                    return false;
                }
                let d = e.date.clone().unwrap_or_default();
                if !start.is_empty() && d.as_str() < start.as_str() {
                    return false;
                }
                if !end.is_empty() && d.as_str() > end.as_str() {
                    return false;
                }
                if !kw.is_empty() {
                    let hay = format!(
                        "{} {} {} {}",
                        e.content,
                        e.specification.clone().unwrap_or_default(),
                        e.supplier.clone().unwrap_or_default(),
                        e.remarks.clone().unwrap_or_default()
                    )
                    .to_lowercase();
                    if !hay.contains(&kw) {
                        return false;
                    }
                }
                true
            })
            .collect();
        list.sort_by(|a, b| {
            let ord = match key {
                SortKey::Category => a.category.cmp(&b.category),
                SortKey::Content => a.content.cmp(&b.content),
                SortKey::Specification => a.specification.cmp(&b.specification),
                SortKey::Supplier => a.supplier.cmp(&b.supplier),
                SortKey::Amount => a
                    .amount
                    .unwrap_or(0.0)
                    .partial_cmp(&b.amount.unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal),
                SortKey::Date => a.date.cmp(&b.date),
                SortKey::Remarks => a.remarks.cmp(&b.remarks),
            };
            let ord = if asc { ord } else { ord.reverse() };
            ord.then(a.id.cmp(&b.id))
        });
        list
    });

    // 旧 ExpenseManagementPage L164–166 出厂列宽（勾选 40 / 类别 100 / 内容 180 / 规格 100 /
    // 供应商 100 / 金额 110 / 日期 100 / 备注 140 / 凭证 80）；「内容」是 fixed 布局里的让位列
    let xcols = crate::ui::Cols::new(&[40.0, 100.0, 180.0, 100.0, 100.0, 110.0, 100.0, 140.0, 80.0], 2);
    // 旧 `.fund-tree` 列宽：首列 146 / 金额三列 `1fr` / 执行率 176 / 操作 100
    let tcols = crate::ui::Cols::with_fills(
        &[146.0, 96.0, 96.0, 96.0, 176.0, 100.0],
        0b0000_1110,
    );

    let ctl = Ctl {
        project,
        node_id,
        expanded,
        pie_time,
        expense_view,
        error,
        import_busy,
        dlg,
        plan,
        picked,
        f_cat,
        f_min,
        f_max,
        f_start,
        f_end,
        f_kw,
        bounds_init,
        sort_key,
        sort_asc,
        export_menu,
        export_xy,
        voucher_menu,
        voucher_drop,
        voucher_xy,
        xcols,
        tcols,
        sub_error,
        confirming_delete,
        deleting,
        projects,
        tree,
        node_exp,
        sub_rows,
        cur_project,
        node,
        pie,
        balances,
        filtered,
    };

    // 旧 useEffect[]/useEffect[selectedId]：首帧 + 切项目 + 任何写库后全量重查
    effect(move || {
        let _ = ctx.version.get();
        let _ = project.get();
        ctl.reload_all();
    });
    // 旧 useEffect[selectedNode]：选中节点变化 → 图表数据源重拉
    let node_for_effect = ctl.node;
    effect(move || {
        let _ = node_for_effect.get();
        ctl.reload_node_expenses();
    });

    view()
        .flex_1()
        .min_h(px(0.0))
        .gap(px(12.0))
        // 支出子页激活时隐藏顶部工具栏（旧 expenseView === null && …）
        .child(when(
            move || ctl.expense_view.get().is_none(),
            move || fund_toolbar(ctl),
        ))
        .child(dynamic(move || page_body(ctl)))
        .child(dialog_layer(ctl))
        // 批次 I（用户报：统计表离底边太远）：两支菜单层收起时仍是 gap=12 列里的空槽，
        // 各白吃 12pt ⇒ 离底多出的空隙 = 死 gap。改挂进 absolute 零尺寸壳：离流后 gap 不计。
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .child(nav_cmd_hook(ctl))
                .child(voucher_menu_layer(ctl))
                .child(export_menu_layer(ctl))
                .into_element(),
        )
        // 批次 E：文件拖放的监听**不挂这里**——NSH 的拖放命中以 Modal 为界，弹窗开着时
        // 挂页根的监听选不到（实测🚫）。见 `modal_files` / `ui::dialog_shell_files`。
        .into_element()
}

/// 中部主体：错误红字 / 未选项目占位 / 支出子页 / fund-split（旧渲染条件逐条）。
fn page_body(ctl: Ctl) -> AnyElement {
    let err = ctl.error.get();
    if !err.is_empty() {
        return placeholder_card(format!("加载失败：{err}"), true).into_element();
    }
    if ctl.project.get().is_none() {
        return placeholder_card("请选择一个项目以查看经费预算", false).into_element();
    }
    if let Some(view_target) = ctl.expense_view.get() {
        let Some(project) = ctl.cur_project.get() else {
            return placeholder_card("请选择一个项目以查看经费预算", false).into_element();
        };
        return expense_mgmt(ctl, project, view_target.0, view_target.1).into_element();
    }
    fund_split(ctl).into_element()
}

/// 旧 .placeholder-card。
fn placeholder_card(msg: impl Into<SharedString>, red: bool) -> AnyElement {
    let msg = msg.into();
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .child(
            text(msg)
                .text_size(px(13.5))
                .text_color(move || {
                    if red {
                        AdaptiveColor::rgb(crate::ui::ERROR_FG, crate::ui::ERROR_FG)
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
        .into_element()
}

// ───────────────────────────── 工具栏（旧 .fund-toolbar） ─────────────────────────────

fn fund_toolbar(ctl: Ctl) -> AnyElement {
    // 旧下拉首项 = 「请选择项目…」（value=""，选中即清空）
    let items = move || {
        let mut list = vec![SelectItem::new("", "请选择项目…")];
        list.extend(
            ctl.projects
                .get()
                .iter()
                .map(|p| SelectItem::new(p.id.to_string(), p.option_label())),
        );
        list
    };
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .flex_shrink_0()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_4()
                .child(
                    text("经费预算")
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    select().popup_class(crate::ui::POPUP_CLASS)
                        .item_class(crate::ui::ITEM_CLASS)
                        .render_item(|i: &nsh_base::SelectEntry| crate::ui::sel_item(i))
                        .offset(px(4.0))
                        .items(items)
                        .value(move || {
                            SelectValue::Controlled(
                                ctl.project.get().map(|id| SharedString::from(id.to_string())),
                            )
                        })
                        .placeholder("请选择项目…")
                        .min_w(px(280.0))
                        .h(px(32.0))
                        .trigger(
                            view()
                                .min_w(px(280.0))
                                .h(px(32.0))
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .px_3()
                                .rounded(px(crate::ui::FIELD_RADIUS))
                                .border(px(1.0))
                                .border_color(move || theme().border)
                                .focus(|s| s.border_color(crate::ui::accent()))
                                .cursor_pointer()
                                .bg(crate::ui::field_bg())
                                .child(
                                    text(move || {
                                        ctl.cur_project
                                            .get()
                                            .map(|p| p.option_label())
                                            .unwrap_or_else(|| "请选择项目…".to_string())
                                    })
                                    .text_size(px(crate::ui::FS_FIELD))
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .truncate()
                                    .text_color(move || theme().foreground),
                                )
                                .child(
                                    text("▾")
                                        .text_size(px(11.0))
                                        .text_color(move || theme().muted_foreground),
                                ),
                        )
                        .on_change(move |v: &Option<SharedString>| {
                            ctl.select_project(v.as_deref().and_then(|s| s.parse().ok()));
                        }),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(btn(
                    move || SharedString::from("添加预算"),
                    Kind::Primary,
                    move || ctl.project.get().is_none(),
                    move || ctl.add_budget(),
                ))
                .child(btn(
                    move || SharedString::from("编辑预算"),
                    Kind::Normal,
                    move || ctl.node.get().is_none(),
                    move || ctl.edit_budget(),
                ))
                .child(btn(
                    move || SharedString::from("删除预算"),
                    Kind::Danger,
                    move || ctl.node.get().is_none(),
                    move || ctl.delete_budget(),
                )),
        )
        .into_element()
}

// ───────────────── fund-split：左预算树表 + 右饼图卡（旧 .fund-split） ─────────

fn fund_split(ctl: Ctl) -> AnyElement {
    // 批次 D：表头把手的 move/up 挂在页面根（表头重渲染不丢监听）
    view()
        .flex_row()
        .flex_1()
        .min_h(px(0.0))
        .gap(px(16.0))
        .child(
            view()
                .flex_grow(10.0)
                .flex_shrink(1.0)
                .basis(px(0.0))
                .min_w(px(0.0))
                .min_h(px(0.0))
                .child(fund_tree(ctl)),
        )
        .child(
            view()
                .flex_grow(7.0)
                .flex_shrink(1.0)
                .basis(px(0.0))
                .min_w(px(280.0))
                .min_h(px(0.0))
                .child(pie_card(ctl)),
        )
        .on_mouse_move({
            let c = ctl.tcols;
            move |e: &MouseEvent| c.move_to(e.page_position.x.0)
        })
        .on_press_up({
            let c = ctl.tcols;
            move |_: &PressEvent| c.end_drag()
        })
        .into_element()
}

/// 左：三级折叠预算树（默认折叠；行点击=选中节点；科目子项点击=支出明细弹窗）。
fn fund_tree(ctl: Ctl) -> AnyElement {
    let head = vec![
        g_head(ctl, 0, "预算年度"),
        g_head(ctl, 1, "预算额(万元)"),
        g_head(ctl, 2, "支出额(万元)"),
        g_head(ctl, 3, "结余额(万元)"),
        g_head(ctl, 4, "执行率"),
        g_head(ctl, 5, "操作"),
    ];
    table_frame(vec![
        grid_head(ctl, head).into_element(),
        scroll()
            .flex_1()
            .min_h(px(0.0))
            .child(dynamic(move || tree_rows(ctl)))
            .into_element(),
    ])
    .into_element()
}

/// 表体：总预算行 + 各年度行（各带 10 科目子项）。
fn tree_rows(ctl: Ctl) -> Vec<AnyElement> {
    let t = ctl.tree.get();
    let mut out: Vec<AnyElement> = Vec::new();
    if t.total.is_none() && t.annual.is_empty() {
        out.push(
            view()
                .w_full()
                .items_center()
                .justify_center()
                .py(px(24.0))
                .child(
                    text("该项目暂无预算数据")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                )
                .into_element(),
        );
        return out;
    }
    if let Some(total) = t.total.clone() {
        out.push(tree_parent_row(ctl, total, true, "总预算".to_string()));
    }
    for b in t.annual.clone() {
        let label = match b.year {
            Some(y) => format!("{y}年度"),
            None => "年度预算".to_string(),
        };
        out.push(tree_parent_row(ctl, b, false, label));
    }
    out
}

/// 父行（总预算 / 年度预算）+ 展开时的 10 科目子项行。
fn tree_parent_row(ctl: Ctl, node: NodeVm, is_total: bool, label: String) -> AnyElement {
    let node_for_children = node.clone();
    let balance = node.total - node.spent;
    let year = node.year;
    let id = node.id;
    view()
        .flex_shrink_0()
        .child(
            grid_row(
                ctl,
                vec![
                    // 预算年度：折叠箭头 + 标签（选中行左侧 3px accent 条）
                    view()
                        .flex_row()
                        .items_center()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .pl(px(12.0))
                        .pr(px(8.0))
                        .child(
                            view()
                                .w(px(3.0))
                                .h_full()
                                .flex_shrink_0()
                                .bg(move || {
                                    if ctl.node.get().map(|n| n.id).unwrap_or(-1) == id {
                                        crate::ui::accent()
                                    } else {
                                        crate::ui::accent().opacity(0.0)
                                    }
                                }),
                        )
                        .child(toggle_arrow(ctl, id))
                        .child(
                            text(label.clone())
                                .tooltip(crate::ui::tip(text(label.clone())))
                                .text_size(px(crate::ui::FS_CELL))
                                .font_weight(FontWeight::SEMIBOLD)
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .text_color(move || theme().foreground),
                        )
                        .into_element(),
                    g_cell_b(ctl, fmt(node.total)),
                    g_cell_b(ctl, fmt(node.spent)),
                    g_cell_b(ctl, fmt(balance)),
                    g_box(progress_cell(node.total, node.spent), true),
                    ops_cell(ctl, id, year),
                ],
                32.0,
            )
            .cursor_pointer()
            // 旧 `tr.row-selected td{--row-selected-bg}` > `tr.tree-total td{--total-row-bg}` > `tr.tree-parent td{--header-bg}`
            // 四档适配（批次 I · 用户点名）：层底色（总额/年度底 = 复刻色）不动，
            // 选中改 14%、悬停 8%、选中+悬停 20%（旧 hover 一律刷灰会把选中洗掉）。
            .bg(move || {
                let selected = ctl.node.get().map(|n| n.id).unwrap_or(-1) == id;
                if selected {
                    crate::ui::accent().opacity(0.14)
                } else if is_total {
                    crate::ui::total_row_bg()
                } else {
                    crate::ui::head_bg()
                }
            })
            .border_t(px(1.0))
            .border_b(px(1.0))
            .border_color(move || theme().border)
            .hover(|s| {
                s.bg(move || {
                    if ctl.node.get().map(|n| n.id).unwrap_or(-1) == id {
                        crate::ui::accent().opacity(0.2)
                    } else {
                        crate::ui::accent().opacity(0.08)
                    }
                })
            })
            .active(|s| s.opacity(crate::ui::PRESS_OPACITY))
            .on_press(move || ctl.select_node(id)),
        )
        // 展开的科目子项 = 父行的**兄弟**（旧 tbody 里父 tr 之后的 10 个 tr）：
        // 挂在行 tr 上会被 flex 横排；`when` 区域在此也不参与列向布局 → 用 dynamic 出列。
        .child(dynamic(move || {
            if ctl.is_expanded(id) {
                tree_children(ctl, node_for_children.clone())
            } else {
                Vec::new()
            }
        }))
        .into_element()
}

/// 折叠箭头（旧 .tree-toggle：▶ 展开转 90°；默认折叠）。
fn toggle_arrow(ctl: Ctl, id: i64) -> AnyElement {
    view()
        .w(px(20.0))
        .h(px(20.0))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(crate::ui::FIELD_RADIUS))
        .tooltip(crate::ui::tip(text(move || if ctl.is_expanded(id) { "折叠" } else { "展开" })))
        .cursor_pointer()
        // 旧 `.tree-toggle{background:transparent;color:var(--text-secondary)}` + `:hover{background:rgba(26,115,232,.1);color:var(--accent)}`
        // （hover 的**字色**在 NSH 做不到：hover 样式改不了子文本 → 只还原 hover 底色，字色常显 --text-secondary）
        .hover(|s| s.bg(crate::ui::tree_toggle_hover()))
        .on_press(move || ctl.toggle_expand(id))
        .child(
            text(move || if ctl.is_expanded(id) { "▼" } else { "▶" })
                .text_size(px(9.0))
                .text_color(crate::ui::ink_secondary()),
        )
        .into_element()
}

/// 操作列：年度行 = 支出管理图标按钮（16px，stopPropagation 由独立点击实现）。
fn ops_cell(ctl: Ctl, id: i64, year: Option<i64>) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .justify_center()
        .min_w(px(0.0))
        .child(match year {
            Some(y) => Some(icon_btn(
                24.0,
                "💰",
                "支出管理",
                move || false,
                move || ctl.enter_expense(id, y),
            )),
            None => None,
        })
        .into_element()
}

/// 10 科目子项行（缩进 32、普通字重、secondary 色；点击 → 科目支出明细弹窗）。
fn tree_children(ctl: Ctl, node: NodeVm) -> Vec<AnyElement> {
    node.items
        .iter()
        .map(|item| {
            let item_for_click = item.clone();
            let node_for_click = node.clone();
            let balance = item.amount - item.spent;
            grid_row(
                ctl,
                vec![
                    view()
                        .flex_row()
                        .items_center()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .pl(px(32.0))
                        .pr(px(8.0))
                        .child(
                            text(item.category.clone())
                                .tooltip(crate::ui::tip(text(item.category.clone())))
                                .text_size(px(crate::ui::FS_CELL))
                                .truncate()
                                // 旧 `tr.tree-child td{color:var(--text-secondary)}`
                                .text_color(move || crate::ui::ink_secondary()),
                        )
                        .into_element(),
                    g_cell(ctl, fmt(item.amount), true, false, true),
                    g_cell(ctl, fmt(item.spent), true, false, true),
                    g_cell(ctl, fmt(balance), true, false, true),
                    g_box(progress_cell(item.amount, item.spent), true),
                    view().into_element(),
                ],
                32.0,
            )
            .tooltip(crate::ui::tip(text("点击查看该科目支出明细")))
            .cursor_pointer()
            .hover(|s| s.bg(move || crate::ui::accent().opacity(0.08)))
            .on_press(move || {
                ctl.show_category(node_for_click.clone(), item_for_click.clone())
            })
            .into_element()
        })
        .collect()
}

// ───────────────── 右：饼图卡（旧 BudgetPieChart + pie-view-switch） ─────────

/// 旧 .pie-chart-card：边框卡 + 左上角绝对工具栏（.pie-chart-toolbar top/left 8）
/// + 居中 13px 标题（padding-top 34 给工具栏让位）+ 居中 body（flex:1）。
fn pie_card(ctl: Ctl) -> AnyElement {
    view()
        .relative()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .p(px(16.0))
        .child(
            view()
                .absolute()
                .top(px(8.0))
                .left(px(8.0))
                // 批次 I 修：后绘的图表/标题层压在按钮下半部上，点击被上层吞 ⇒ 只有上半能点。
                // 绝对定位行抬 z_index，命中测试归位。
                .z_index(10)
                .flex_row()
                .items_center()
                .gap_1()
                .child(icon_btn(
                    28.0,
                    "◕",
                    "类别分布",
                    move || !ctl.pie_time.get(),
                    move || ctl.pie_time.set(false),
                ))
                .child(icon_btn(
                    28.0,
                    "◷",
                    "时间分布",
                    move || ctl.pie_time.get(),
                    move || ctl.pie_time.set(true),
                )),
        )
        .child(
            text(move || match ctl.node.get() {
                Some(n) if n.year.is_none() => format!(
                    "总预算支出 - {}",
                    if ctl.pie_time.get() { "年度分布" } else { "类别分布" }
                ),
                Some(n) => format!(
                    "{}年度预算支出 - {}",
                    n.year.unwrap_or(0),
                    if ctl.pie_time.get() { "月度分布" } else { "类别分布" }
                ),
                None => "请选择项目以查看图表".to_string(),
            })
            .pt(px(34.0))
            .mb(px(8.0))
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_center()
            .truncate()
            .text_color(move || theme().foreground),
        )
        .child(dynamic(move || pie_body(ctl)))
        .into_element()
}

/// 旧 .pie-chart-body：flex:1 列 + 垂直水平居中、gap 12；total<=0 → .pie-empty「暂无数据」。
fn pie_body(ctl: Ctl) -> AnyElement {
    let entries: Vec<PieVm> = ctl
        .pie
        .get()
        .into_iter()
        .filter(|e| e.value > 0.0)
        .collect();
    let total: f64 = entries.iter().map(|e| e.value).sum();
    if total <= 0.0 {
        return view()
            .flex_1()
            .min_h(px(0.0))
            .items_center()
            .justify_center()
            .child(
                text("暂无数据")
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground),
            )
            .into_element();
    }
    view()
        .flex_1()
        .min_h(px(0.0))
        .items_center()
        .justify_center()
        .gap(px(12.0))
        .child(pie_mark(&entries, total))
        .child(pie_legend(&entries, total))
        .into_element()
}

/// 旧 svg.pie-svg：260×260，扇区从 12 点顺时针（10 色 pastel 调色板）。
fn pie_mark(entries: &[PieVm], total: f64) -> AnyElement {
    let values: Vec<f64> = entries.iter().map(|e| e.value.max(0.0)).collect();
    canvas(move || paint_pie(&values, total))
        .w(px(260.0))
        .h(px(260.0))
        .into_element()
}

/// 照旧 SVG 逐笔绘制：扇区 = 圆心 → 起点 → 顺时针 arc → closePath，fill + stroke
/// （描边取页面底色 --bg、1.5，同 .pie-svg path）；随后中心圆（0.55r，同底色）
/// 与「合计」11px / 金额 16px 600（旧 .pie-center-label / .pie-center-value）。
fn paint_pie(values: &[f64], total: f64) -> Painter {
    const SIZE: f32 = 260.0;
    const R: f32 = 105.0;
    let (cx, cy) = (SIZE * 0.5, SIZE * 0.5);
    let th = theme();
    let c_bg = color(th.background);
    let mut p = Painter::new().line_width(1.5).stroke_color(c_bg);
    let mut acc = 0.0f64;
    for (i, v) in values.iter().enumerate() {
        let start = acc / total * 360.0;
        acc += *v;
        let end = (acc / total * 360.0).min(360.0);
        let a0 = (start - 90.0).to_radians();
        let a1 = (end - 90.0).to_radians();
        p = p.fill_color(color(pie_swatch(i))).begin_path();
        if end - start >= 359.999 {
            // 单扇区 100%：拆两段整圆（旧 describeSlice 同样处理，防 arc 退化）
            let mid = a0 + std::f64::consts::PI;
            p = p
                .move_to(cx, cy - R)
                .arc(
                    cx,
                    cy,
                    R,
                    Radians(a0 as f32),
                    Radians(mid as f32),
                )
                .arc(
                    cx,
                    cy,
                    R,
                    Radians(mid as f32),
                    Radians((mid + std::f64::consts::PI) as f32),
                )
                .close_path();
        } else {
            p = p
                .move_to(cx, cy)
                .line_to(
                    cx + R * a0.cos() as f32,
                    cy + R * a0.sin() as f32,
                )
                .arc(cx, cy, R, Radians(a0 as f32), Radians(a1 as f32))
                .close_path();
        }
        p = p.fill().stroke();
    }
    p = p
        .fill_color(c_bg)
        .begin_path()
        .arc(
            cx,
            cy,
            R * 0.55,
            Radians(0.0),
            Radians(std::f32::consts::TAU),
        )
        .close_path()
        .fill();
    p = p
        .text_align(CanvasTextAlign::Center)
        .text_baseline(CanvasTextBaseline::Middle)
        .fill_color(color(th.muted_foreground))
        .font("11px sans-serif")
        .fill_text("合计", cx, cy - 6.0)
        .fill_color(color(th.foreground))
        .font("600 16px sans-serif");
    p.fill_text(&format!("{total:.2}"), cx, cy + 14.0)
}

/// 旧 ul.pie-legend：列 14 / 1fr / auto / auto，行 gap 4、列 gap 6、12px 字。
fn pie_legend(entries: &[PieVm], total: f64) -> AnyElement {
    view()
        .w_full()
        .px_1()
        .gap(px(4.0))
        .child(
            entries
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            view()
                                .w(px(14.0))
                                .flex_shrink_0()
                                .flex_row()
                                .justify_center()
                                .child(
                                    view()
                                        .w(px(10.0))
                                        .h(px(10.0))
                                        .flex_shrink_0()
                                        .rounded(px(2.0))
                                        .bg(move || pie_swatch(i))
                                        .into_element(),
                                )
                                .into_element(),
                        )
                        .child(
                            text(e.label.clone())
                                .text_size(px(12.0))
                                .flex_1()
                                .min_w(px(0.0))
                                .truncate()
                                .text_color(move || theme().foreground)
                                .into_element(),
                        )
                        .child(
                            text(format!("{:.2}", e.value))
                                .text_size(px(12.0))
                                .flex_shrink_0()
                                .text_color(move || theme().muted_foreground)
                                .into_element(),
                        )
                        .child(
                            text(format!("{:.1}%", e.value / total * 100.0))
                                .text_size(px(12.0))
                                .w(px(44.0))
                                .flex_shrink_0()
                                .text_right()
                                .text_color(move || theme().muted_foreground.opacity(0.8))
                                .into_element(),
                        )
                        .into_element()
                })
                .collect::<Vec<_>>(),
        )
        .into_element()
}

/// 弹窗层：预算表单 / 计划选择 / 科目明细 / 删除确认 / 支出表单 / 批量导入。
fn dialog_layer(ctl: Ctl) -> Vec<AnyElement> {
    vec![
        when(
            move || matches!(ctl.dlg.get(), Some(Dlg::Budget(_))),
            move || budget_dialog(ctl),
        )
        .into_element(),
        when(
            move || ctl.plan.get().is_some(),
            move || plan_dialog(ctl),
        )
        .into_element(),
        when(
            move || matches!(ctl.dlg.get(), Some(Dlg::Category(_))),
            move || category_dialog(ctl),
        )
        .into_element(),
        when(
            move || matches!(ctl.dlg.get(), Some(Dlg::Delete(_))),
            move || delete_dialog(ctl),
        )
        .into_element(),
        when(
            move || matches!(ctl.dlg.get(), Some(Dlg::Expense(_))),
            move || expense_dialog(ctl),
        )
        .into_element(),
        when(
            move || matches!(ctl.dlg.get(), Some(Dlg::Import(_))),
            move || import_dialog(ctl),
        )
        .into_element(),
        when(move || ctl.confirming_delete.get(), move || sub_delete_dialog(ctl)).into_element(),
    ]
}
// ═════════════════════════════════════════════════════════════════════════
// 支出管理子页（旧 ExpenseManagementPage.tsx 逐条）
// ═════════════════════════════════════════════════════════════════════════

/// 旧 ExpenseManagementPage：标题、工具栏、筛选行、支出表、底部统计表；整页不滚动，
/// 主表在边框容器内滚动，统计表锚底。
fn expense_mgmt(ctl: Ctl, project: ProjectVm, _budget_id: i64, year: i64) -> AnyElement {
    let code = if project.code.is_empty() {
        "项目".to_string()
    } else {
        project.code.clone()
    };
    let title = format!("支出管理-{code}-{year}");
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap(px(12.0))
        .child(sub_toolbar(ctl, title))
        // 这里**不再自绘透明背板**：两支菜单（凭证 / 导出）各自在页级 `overlay()` 里带了
        // `ui::menu_backdrop`；此前这块画在表格**之前**，表格区域上的点击根本落不到它身上。
        .child(dynamic(move || {
            let err = ctl.sub_error.get();
            if err.is_empty() {
                None
            } else {
                Some(error_note("操作失败：", move || err.clone()).into_element())
            }
        }))
        .child(sub_filter(ctl))
        .child(dynamic(move || sub_body(ctl)))
        // 旧页把 pointermove/pointerup 绑在把手元素上（setPointerCapture）；本壳的表头会随列宽
        // 重渲染，链子挂这里 = 等价 document 级 mousemove/mouseup（移出表格也能继续拖）
        .on_mouse_move({
            let c = ctl.xcols;
            move |e: &MouseEvent| c.move_to(e.page_position.x.0)
        })
        .on_press_up({
            let c = ctl.xcols;
            move |_: &PressEvent| c.end_drag()
        })
        .into_element()
}

fn sub_label(text_value: &'static str) -> AnyElement {
    text(text_value)
        .text_size(px(13.0))
        .flex_shrink_0()
        .text_color(move || crate::ui::ink_secondary())
        .into_element()
}

/// 旧 .expense-toolbar 去返回按钮（批次 I：返回统一走侧栏「返回」）：标题 + 添加/编辑/删除支出。
fn sub_toolbar(ctl: Ctl, title: String) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap_2()
        .flex_shrink_0()
        .child(
            text(title)
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .text_color(move || theme().foreground),
        )
        .child(btn(
            move || SharedString::from("添加支出"),
            Kind::Primary,
            || false,
            move || ctl.open_add_expense(),
        ))
        .child(btn(
            move || SharedString::from("编辑支出"),
            Kind::Normal,
            move || ctl.picked.get().len() != 1,
            move || ctl.open_edit_expense(),
        ))
        .child(btn(
            move || SharedString::from("删除支出"),
            Kind::Danger,
            move || ctl.picked.get().is_empty(),
            move || ctl.ask_delete_expenses(),
        ))
        .into_element()
}

/// 旧 .expense-filter：类别 / 金额范围 / 日期范围 / 关键词 / 重置 / 导出 ▾。
fn sub_filter(ctl: Ctl) -> AnyElement {
    let items = move || {
        let mut v = vec![SelectItem::new(FILTER_ALL, FILTER_ALL)];
        v.extend(CATS.iter().map(|c| SelectItem::new(c.label(), c.label())));
        v
    };
    crate::ui::filter_bar()
        .child(sub_label("费用类别:"))
        .child(
            select().popup_class(crate::ui::POPUP_CLASS)
                .item_class(crate::ui::ITEM_CLASS)
                .render_item(|i: &nsh_base::SelectEntry| crate::ui::sel_item(i))
                .offset(px(4.0))
                .items(items)
                .value(move || SelectValue::Controlled(Some(SharedString::from(ctl.f_cat.get()))))
                .trigger(sel_trigger(move || ctl.f_cat.get(), Some(110.0), 28.0))
                .w(px(110.0))
                .h(px(28.0))
                .on_change(move |v: &Option<SharedString>| {
                    if let Some(v) = v {
                        ctl.f_cat.set(v.to_string());
                    }
                }),
        )
        .child(sub_label("金额范围:"))
        .child(
            view()
                .w(px(90.0))
                .child(field(move || ctl.f_min.get(), move |v| ctl.f_min.set(v), "最小", true, || false).h(px(crate::ui::FILTER_FIELD_H))),
        )
        .child(sub_label("至"))
        .child(
            view()
                .w(px(90.0))
                .child(field(move || ctl.f_max.get(), move |v| ctl.f_max.set(v), "最大", true, || false).h(px(crate::ui::FILTER_FIELD_H))),
        )
        .child(sub_label("日期范围:"))
        .child(
            view()
                .w(px(120.0))
                .flex_shrink_0()
                .child(crate::ui::date_field(move || ctl.f_start.get(), move |v| ctl.f_start.set(v), "YYYY-MM-DD", crate::ui::FILTER_FIELD_H, -1.0, || {})),
        )
        .child(sub_label("至"))
        .child(
            view()
                .w(px(120.0))
                .flex_shrink_0()
                .child(crate::ui::date_field(move || ctl.f_end.get(), move |v| ctl.f_end.set(v), "YYYY-MM-DD", crate::ui::FILTER_FIELD_H, -1.0, || {})),
        )
        .child(sub_label("关键词:"))
        .child(
            view()
                .w(px(125.0))
                .child(field(move || ctl.f_kw.get(), move |v| ctl.f_kw.set(v), "开支内容/型号······", false, || false).h(px(crate::ui::FILTER_FIELD_H))),
        )
        .child(btn_str("重置", Kind::Filter, || false, move || ctl.reset_filters()))
        .child(view().flex_1())
        .child(export_dropdown(ctl))
        .into_element()
}

/// 旧 .filter-actions：导出 ▾ 下拉（导出Excel / 导出附件）。
fn export_dropdown(ctl: Ctl) -> AnyElement {
    // 触发器手画成 `Kind::Normal` 按钮的皮（`button()` 组件的 press 事件不带坐标，取不到锚点），
    // 弹层本身在 `export_menu_layer`（页面根 overlay）—— 画在筛选条里会被后面的表格盖住。
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_center()
                .px(px(14.0))
                .py(px(6.0))
                .rounded(px(crate::ui::FIELD_RADIUS))
                .border(px(1.0))
                .border_color(move || theme().border)
                .bg(move || crate::ui::field_bg())
                .cursor_pointer()
                .hover(|s| s.bg(move || crate::ui::hover_bg()))
                .active(|s| s.opacity(crate::ui::PRESS_OPACITY))
                .on_press_down(move |e: &PressEvent| {
                    let ctl = ctl;
                    ctl.export_xy.set((e.page_position.x.0, e.page_position.y.0));
                    let open = ctl.export_menu.get_untracked();
                    ctl.export_menu.set(!open);
                })
                .child(
                    text("导出 ▾")
                        .text_size(px(crate::ui::FS_BTN))
                        .text_color(move || theme().foreground),
                ),
        )
        .into_element()
}

/// 导出下拉（旧 `.context-menu` + `.dropdown-overlay`；页级定位，见 `export_dropdown` 上方注释）。
fn export_menu_layer(ctl: Ctl) -> AnyElement {
    dynamic(move || {
        if !ctl.export_menu.get() {
            return view().into_element();
        }
        let (x, y) = ctl.export_xy.get();
        overlay()
            .child(crate::ui::menu_backdrop({
                let ctl = ctl;
                move || ctl.export_menu.set(false)
            }))
            // 锚点 = 按下处：菜单画在按下点下方 4px（旧 `top: calc(100% + 4px)`），
            // 否则菜单正好盖住「导出 ▾」按钮本身，第二次点按钮点不到 = 关不掉。
            .child(crate::ui::menu_at(
                crate::ui::MenuKind::Context,
                x,
                y + 26.0,
                vec![
                    export_item(ctl, "导出Excel", {
                        let ctl = ctl;
                        move || ctl.export_excel()
                    }),
                    export_item(ctl, "导出附件", {
                        let ctl = ctl;
                        move || ctl.export_vouchers()
                    }),
                ],
            ))
            .into_element()
    })
}

/// 导出菜单条目 = `ui::menu_row`（旧 `.context-menu-item`：先关菜单再执行，与旧页同序）。
fn export_item(ctl: Ctl, label: &'static str, on: impl Fn() + 'static) -> AnyElement {
    crate::ui::menu_row(crate::ui::MenuKind::Context, label, false, move || {
        ctl.export_menu.set(false);
        on();
    })
}


/// 表体：支出表 + 底部统计表。
fn sub_body(ctl: Ctl) -> Vec<AnyElement> {
    vec![sub_table(ctl).into_element(), sub_stats(ctl).into_element()]
}

/// 可排序表头格（旧 `th.sortable`：点击切换排序、当前列 ▲▼；批次 D 起右侧带 `.th-resizer` 把手，
/// 拖过一下就把随后的点击吞掉 = 旧把手 `onClick` 的 stopPropagation）。
/// 旧 `<th>` 没有任何对齐声明 → 九列**全部居中**（此前「报账金额」表头右贴是抄歪了，本轮一并回正）。
fn sort_head(ctl: Ctl, i: usize, key: SortKey) -> AnyElement {
    let cols = ctl.xcols;
    ctl.xcols.head_box(
        i,
        text(move || {
            let mark = if ctl.sort_key.get() == key {
                if ctl.sort_asc.get() {
                    " ▲"
                } else {
                    " ▼"
                }
            } else {
                ""
            };
            format!("{}{}", key.label(), mark)
        })
        .truncate()
        .text_size(px(crate::ui::FS_CELL))
        .text_color(move || {
            if ctl.sort_key.get() == key {
                crate::ui::accent()
            } else {
                crate::ui::ink_secondary()
            }
        })
        .into_element(),
        crate::ui::Head::default()
            .tooltip("点击排序")
            .sortable(move || {
                if cols.swallow() {
                    return;
                }
                ctl.toggle_sort(key)
            }),
    )
    .into_element()
}

/// 旧 .expense-table：勾选 / 类别 / 内容 / 规格 / 供应商 / 金额 / 日期 / 备注 / 凭证。
fn sub_table(ctl: Ctl) -> AnyElement {
    // 旧 `<thead>`：全选框格 + 七枚 `.sortable` + 「凭证附件」，每格右侧一支 resizeHandle(i)
    let head = vec![
        ctl.xcols.head_box(
            0,
            view()
                .flex_row()
                .items_center()
                .w_full()
                .child(check_box(
                    {
                        let ctl = ctl;
                        move || {
                            let rows = ctl.filtered.get();
                            let picked = ctl.picked.get();
                            !rows.is_empty() && rows.iter().all(|r| picked.contains(&r.id))
                        }
                    },
                    move |_| ctl.toggle_select_all(),
                ))
                .into_element(),
            crate::ui::Head::default(),
        )
        .into_element(),
        sort_head(ctl, 1, SortKey::Category),
        sort_head(ctl, 2, SortKey::Content),
        sort_head(ctl, 3, SortKey::Specification),
        sort_head(ctl, 4, SortKey::Supplier),
        sort_head(ctl, 5, SortKey::Amount),
        sort_head(ctl, 6, SortKey::Date),
        sort_head(ctl, 7, SortKey::Remarks),
        ctl.xcols
            .head(8, "凭证附件", crate::ui::Head::default().last())
            .into_element(),
    ];
    table_frame(vec![
        crate::ui::head_row(ctl.xcols.row(head, crate::ui::ROW_MIN_H)).into_element(),
        scroll()
            .flex_1()
            .min_h(px(0.0))
            .child(dynamic(move || {
                let rows = ctl.filtered.get();
                if rows.is_empty() {
                    // 旧 `<td colSpan=9 class=hint style="textAlign:center;padding:24">`
                    return vec![crate::ui::empty_row("暂无支出记录").into_element()];
                }
                rows.into_iter().map(|e| sub_row(ctl, e)).collect()
            }))
            .into_element(),
    ])
    .into_element()
}

/// 一支支出行（含行内凭证按钮与弹出菜单）。
fn sub_row(ctl: Ctl, e: ExpenseVm) -> AnyElement {
    let id = e.id;

    let missing = e.missing;
    // 旧 `<tbody><tr>`：勾选格左贴（td 默认）+ 六枚带 title 的文本格 + 金额 `td.num` +
    // 日期居中 + 凭证格；行 hover = --hover
    let x = ctl.xcols;
    x.row(
        vec![
            x.cell_box(
                view()
                    .flex_row()
                    .items_center()
                    .child(check_box(
                        move || ctl.picked.get().iter().any(|p| *p == id),
                        move |_| ctl.toggle_select(id),
                    ))
                    .into_element(),
                crate::ui::Td::left(),
            )
            .into_element(),
            x.cell(e.category.clone(), crate::ui::Td::left()).into_element(),
            x.cell(e.content.clone(), crate::ui::Td::left()).into_element(),
            x.cell(
                e.specification.clone().unwrap_or_default(),
                crate::ui::Td::left(),
            )
            .into_element(),
            x.cell(
                e.supplier.clone().unwrap_or_default(),
                crate::ui::Td::left(),
            )
            .into_element(),
            x.cell(fmt(e.amount.unwrap_or(0.0)), crate::ui::Td::num())
                .into_element(),
            x.cell(
                e.date.clone().unwrap_or_default(),
                crate::ui::Td::center(),
            )
            .into_element(),
            x.cell(
                e.remarks.clone().unwrap_or_default(),
                crate::ui::Td::left(),
            )
            .into_element(),
            x.cell_box(
                view()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .child(voucher_btn(ctl, e.clone(), missing))
                    .into_element(),
                crate::ui::Td::center(),
            )
            .into_element(),
        ],
        crate::ui::ROW_MIN_H,
    )
    // 批次 I（用户点名）：整行即勾选热区（旧 React 版整行 onClick + 交互格 stopPropagation；
    // NSH 命中取最上层，勾选格/凭证按钮自-handling 天然不被行事件双触）。选中行淡蓝底。
    .cursor_pointer()
    // 状态阶梯（批次 I · 用户定档）：常态透明 → 悬停淡蓝 8%（同按钮 hover 一档）
    // → 选中 14% → 选中+悬停 20%。四档同族蓝递增，选中态永不被悬停“洗白”。
    .bg(move || {
        if ctl.picked.get().iter().any(|p| *p == id) {
            crate::ui::accent().opacity(0.14)
        } else {
            AdaptiveColor::TRANSPARENT
        }
    })
    .on_press(move || ctl.select_only(id))
    .hover(|s| {
        s.bg(move || {
            if ctl.picked.get().iter().any(|p| *p == id) {
                crate::ui::accent().opacity(0.2)
            } else {
                crate::ui::accent().opacity(0.08)
            }
        })
    })
    .into_element()
}

/// 凭证按钮（旧 .voucher-btn：有附件📎 / 无附件＋ / 缺失标红）。
///
/// 批次 F 两处按用户要求的改动（旧版**不管有没有附件都是先弹菜单**，空行的菜单里只有
/// 「上传附件」一项 = 等于多点一下）：① ＋号点击 = 直接开文件选择框；② ＋号可**直接拖文件
/// 上来**即上传（旧版无拖放），文件悬在上方时描 accent 边 + 6% 蓝底。📎（有附件）仍走旧菜单
/// （查看/下载/替换/路径/─/删除），缺失行照旧（点开菜单，动作里给提示）。
/// 落点只在这枚按钮：NSH 的拖放命中以 Modal 为界、按最内层往上找监听 ⇒ 这里在页面树里、
/// 监听就在命中链上，生效（弹窗内是另一套，见 `ui::dialog_shell_files`）。
fn voucher_btn(ctl: Ctl, vm: ExpenseVm, missing: bool) -> AnyElement {
    let id = vm.id;
    let has_voucher = vm.voucher.is_some();
    let press_vm = vm.clone();
    let title = if has_voucher {
        if missing {
            "附件文件缺失（点击查看处理）"
        } else {
            "管理附件"
        }
    } else {
        "添加附件（也可直接把文件拖到这里）"
    };
    let glyph = if has_voucher { "📎" } else { "＋" };
    let btn = view()
        .w(px(24.0))
        .h(px(24.0))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(crate::ui::FIELD_RADIUS))
        .border(px(1.0))
        // 批次 H（用户点名，四档重排）：常态（有无附件皆同）= 中性灰框；鼠标悬停 = accent
        // 蓝框 + 8% 淡蓝底；文件缺失 = 红边（悬停淡红提示）；文件正拖到上面 = accent 边 +
        // 12% 蓝底（重档，看得分出「现在松手就行」）。
        // 旧 `.voucher-btn` 只有字号 14 与手型，无边框无底色 = 有意偏差；边框走 border-box，
        // 24×24 不变 ⇒ 列宽与行高零位移。
        .border_color(move || {
            if ctl.voucher_drop.get() == id {
                crate::ui::accent()
            } else if missing {
                theme().destructive
            } else {
                theme().border
            }
        })
        .bg(move || {
            if ctl.voucher_drop.get() == id {
                crate::ui::accent().opacity(0.12)
            } else {
                crate::ui::accent().opacity(0.0)
            }
        })
        .tooltip(crate::ui::tip(text(title)))
        .cursor_pointer()
        .hover(|s| {
            if missing {
                s.bg(move || crate::ui::adaptive(0xFDECEA, 0xFDECEA).opacity(0.5))
            } else {
                // ＋（无附件）hover 与 📎 同款皮肤（批次 H 用户补要求）。
                s.border_color(move || crate::ui::accent())
                    .bg(move || crate::ui::accent().opacity(0.08))
            }
        })
        .active(|s| s.opacity(crate::ui::PRESS_OPACITY))
        .on_press_down(move |ev: &PressEvent| {
            if has_voucher {
                // 批次 I（未即时刷新）：开菜单前重拉本表，菜单拿到的行快照与库同步。
                ctl.reload_sub();
                let open = ctl.voucher_menu.get_untracked() == id;
                ctl.voucher_xy.set((ev.page_position.x.0, ev.page_position.y.0));
                ctl.voucher_menu.set(if open { -1 } else { id });
            } else {
                ctl.voucher_action(press_vm.clone(), "upload");
            }
        })
        .child(
            text(glyph)
                .text_size(px(14.0))
                .text_color(move || {
                    if missing {
                        theme().destructive
                    } else if has_voucher {
                        crate::ui::accent()
                    } else {
                        theme().muted_foreground
                    }
                }),
        );
    if has_voucher {
        return btn.into_element();
    }
    // ＋号 = 文件落点（不收扩展名白名单，与旧版选择器一致）。
    let drop_vm = vm.clone();
    btn.on_file_drag_enter(move |_: &FileDragEvent| ctl.voucher_drop.set(id))
        .on_file_drag_leave(move || ctl.voucher_drop.set(-1))
        .on_file_drop(move |ev: &FileDropEvent| {
            ctl.voucher_drop.set(-1);
            let Some(p) = crate::ui::first_dropped_any(&ev.uris) else {
                ctl.info("拖入的内容不受支持，请拖一个文件进来");
                return;
            };
            let vm2 = drop_vm.clone();
            spawn(async move { ctl.voucher_attach(vm2, std::path::Path::new(&p)) });
        })
        .into_element()
}

/// 凭证菜单层（旧 `.voucher-menu-backdrop` + `.voucher-menu`：从按钮处定位、挂在**页面根**，
/// 不再坐在支出表的 `overflow_hidden()+scroll()` 里 → 不会被裁、也不会被后面的行盖住）。
fn voucher_menu_layer(ctl: Ctl) -> AnyElement {
    dynamic(move || {
        let id = ctl.voucher_menu.get();
        if id < 0 {
            return view().into_element();
        }
        let Some(e) = ctl.filtered.get().into_iter().find(|e| e.id == id) else {
            return view().into_element();
        };
        let (x, y) = ctl.voucher_xy.get();
        let close = move || ctl.voucher_menu.set(-1);
        let mut items: Vec<AnyElement> = Vec::new();
        if e.voucher.is_some() {
            // 旧 ExpenseManagementPage 的条目顺序：查看 / 下载 / 替换 / 路径 / ─ / 删除
            for (label, act, danger) in [
                ("查看", "view", false),
                ("下载", "download", false),
                ("替换", "replace", false),
                ("路径", "open_path", false),
            ] {
                items.push(voucher_item(ctl, label, act, danger, e.clone(), close.clone()));
            }
            items.push(crate::ui::menu_divider());
            items.push(voucher_item(ctl, "删除", "delete", true, e.clone(), close.clone()));
        } else {
            items.push(voucher_item(ctl, "上传附件", "upload", false, e.clone(), close.clone()));
        }
        overlay()
            .child(crate::ui::menu_backdrop(close))
            .child(crate::ui::menu_at(crate::ui::MenuKind::Voucher, x, y, items))
            .into_element()
    })
}

/// 凭证菜单条目 = `ui::menu_row`（点完先关菜单再执行，与旧页同序）。
fn voucher_item(
    ctl: Ctl,
    label: &'static str,
    action: &'static str,
    danger: bool,
    e: ExpenseVm,
    close: impl Fn() + Clone + 'static,
) -> AnyElement {
    crate::ui::menu_row(crate::ui::MenuKind::Voucher, label, danger, move || {
        close();
        ctl.voucher_action(e.clone(), action);
    })
}

/// 全局返回命令钩子（批次 I）：tick 变动时按 arg 进/退支出子页。
/// 挂在页根离流壳里（零尺寸不占 gap）；只在状态不同步时动作，防自激。
fn nav_cmd_hook(ctl: Ctl) -> AnyElement {
    dynamic(move || {
        let Some((tick, arg)) = state::nav_fund_cmd() else {
            return view().into_element();
        };
        let _ = tick.get();
        match arg.get_untracked() {
            Some((b, y)) => {
                if ctl.expense_view.get_untracked() != Some((b, y)) {
                    ctl.enter_expense_impl(b, y);
                }
            }
            None => {
                if ctl.expense_view.get_untracked().is_some() {
                    ctl.back_from_expense();
                }
            }
        }
        view().into_element()
    })
    .into_element()
}

/// 旧底部统计表：分类统计 × 10 科目 + 合计（预算 / 支出，均万元）。
fn sub_stats(ctl: Ctl) -> AnyElement {
    let budget_id = ctl
        .expense_view
        .get()
        .map(|v| v.0)
        .unwrap_or(-1);
    view()
        .flex_shrink_0()
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .overflow_hidden()
        .child(dynamic(move || {
            let tree = ctl.tree.get();
            let node = tree.annual.iter().find(|b| b.id == budget_id);
            let rows = ctl.sub_rows.get();
            let mut spent: Vec<(String, f64)> = Vec::new();
            let mut total_spent = 0.0_f64;
            for e in &rows {
                let wan = e.amount.unwrap_or(0.0) / 10000.0;
                total_spent += wan;
                match spent.iter_mut().find(|(c, _)| *c == e.category) {
                    Some(hit) => hit.1 += wan,
                    None => spent.push((e.category.clone(), wan)),
                }
            }
            let budget_of = |cat: &str| -> f64 {
                node.and_then(|n| {
                    n.items
                        .iter()
                        .find(|i| i.category == cat)
                        .map(|i| i.amount)
                })
                .unwrap_or(0.0)
            };
            let spent_of = |cat: &str| -> f64 {
                spent
                    .iter()
                    .find(|(c, _)| *c == cat)
                    .map(|(_, v)| *v)
                    .unwrap_or(0.0)
            };
            // 批次 I（用户报：合计右侧大片空白）：科目列与合计列由死宽改弹性（min-w 兜底），
            // 三行同构 ⇒ 列列对齐，统计表随框宽铺满。
            let head: Vec<AnyElement> = std::iter::once(
                stat_cell("分类统计", 100.0, false, true, true, false).into_element(),
            )
            .chain(CATS.iter().map(|c| stat_cell(c.label(), 88.0, true, false, false, true).into_element()))
            .chain(std::iter::once(
                stat_cell("合计", 104.0, true, false, false, true).into_element(),
            ))
            .collect();
            let mut budget_cells: Vec<AnyElement> = vec![
                stat_cell("预算(万元)", 100.0, false, true, true, false).into_element()
            ];
            let mut spent_cells: Vec<AnyElement> = vec![
                stat_cell("支出(万元)", 100.0, false, true, true, false).into_element()
            ];
            for c in CATS.iter() {
                budget_cells.push(stat_cell(fmt(budget_of(c.label())), 88.0, true, false, false, true).into_element());
                spent_cells.push(stat_cell(fmt(spent_of(c.label())), 88.0, true, false, false, true).into_element());
            }
            budget_cells.push(stat_cell(fmt(node.map(|n| n.total).unwrap_or(0.0)), 104.0, true, false, false, true).into_element());
            spent_cells.push(stat_cell(fmt(total_spent), 104.0, true, false, false, true).into_element());
            vec![
                row_band(head, 26.0)
                    .bg(move || crate::ui::head_bg())
                    .into_element(),
                // 斑马 = 旧 `nth-child(odd)`：预算行上 `--hover`、支出行白（此前打反了，还用了 muted@.35）
                row_band(budget_cells, 26.0)
                    .bg(move || crate::ui::hover_bg())
                    .into_element(),
                row_band(spent_cells, 26.0).into_element(),
            ]
        }))
        .into_element()
}

fn stat_cell(
    value: impl IntoReactive<SharedString> + 'static,
    width: f32,
    right: bool,
    bold: bool,
    _head: bool,
    expand: bool,
) -> View {
    // expand 列（科目/合计）：flex_1 + 48 小下限。上一轮 min 用了 88/104 死宽兜底，
    // 窗口一窄列就顶在最小宽上被外框裁掉（用户报）；改小下限后窄窗等比压缩、全列都在，
    // 单元格文本本来 `truncate()`，极窄时出省略号而不是裁表。
    let v = if expand {
        view().flex_1().min_w(px(48.0))
    } else {
        view().w(px(width)).flex_shrink_0()
    }
    .flex_row()
        .items_center()
        .px_2()
        .when(right, |v| v.justify_end());
    // 批次 I 续（用户报：分类统计格底色和同行其它格不一样）：旧 `.stats-table th` 整行统一
    // `--header-bg`（= 表带 `head_bg()`），首格没有单独色 —— 此前给 head 格另铺 `--muted` 是多写的。
    // 去掉后整行由表带 `bg(head_bg())` 一处着色。
    v.child(
        text(value)
            .truncate()
            .text_size(px(12.0))
            .when(bold, |t| t.font_weight(FontWeight::SEMIBOLD))
            .text_color(move || {
                if right {
                    theme().foreground
                } else {
                    theme().foreground
                }
            }),
    )
}

/// 旧删除支出确认（400 宽）。
fn sub_delete_dialog(ctl: Ctl) -> AnyElement {
    modal(
        "确认删除",
        400.0,
        move || ctl.confirming_delete.set(false),
        view().child(
            text(move || format!(
                "确定要删除选中的 {} 条支出记录吗？此操作不可恢复。",
                ctl.picked.get().len()
            ))
            .text_size(px(13.5))
            .text_color(move || theme().foreground),
        ),
        footer_btns(vec![
            btn_str("取消", Kind::Normal, move || ctl.deleting.get(), {
                let ctl = ctl;
                move || ctl.confirming_delete.set(false)
            })
            .into_element(),
            btn_str("确认删除", Kind::Primary, move || ctl.deleting.get(), move || {
                ctl.confirm_delete_expenses()
            })
            .into_element(),
        ]),
    )
}
// ═════════════════════════════════════════════════════════════════════════
// 弹窗层与动作 —— 六个弹窗 + 凭证 / 导出 / 批量导入 / 预算导出参数
// ═════════════════════════════════════════════════════════════════════════

impl Ctl {
    /// 当前预算表单快照。
    fn budget_form(self) -> Option<BudgetForm> {
        match self.dlg.get_untracked() {
            Some(Dlg::Budget(f)) => Some(f),
            _ => None,
        }
    }

    fn set_budget_amount(self, index: usize, value: String) {
        self.dlg.update(|d| {
            if let Some(Dlg::Budget(f)) = d.as_mut() {
                if let Some(slot) = f.amounts.get_mut(index) {
                    *slot = value;
                }
            }
        });
    }

    fn set_budget_year(self, value: String) {
        self.update_budget_field(|f| f.year = value);
    }

    /// 表单实时合计（万元，旧 total = Σ 科目金额）。
    fn budget_total(self) -> f64 {
        let form = self.dlg.get();
        match form {
            Some(Dlg::Budget(f)) => f
                .amounts
                .iter()
                .fold(0.0_f64, |sum, v| sum + num_or_zero(v)),
            _ => 0.0,
        }
    }

    fn expense_str(self, get: impl Fn(&ExpenseForm) -> String) -> String {
        match self.dlg.get() {
            Some(Dlg::Expense(f)) => get(&f),
            _ => String::new(),
        }
    }

    fn set_expense(self, set: impl FnOnce(&mut ExpenseForm, String) + 'static, value: String) {
        self.dlg.update(|d| {
            if let Some(Dlg::Expense(f)) = d.as_mut() {
                set(f, value);
            }
        });
    }

    fn category_str(self, get: impl Fn(&CatDetail) -> String) -> String {
        match self.dlg.get() {
            Some(Dlg::Category(c)) => get(&c),
            _ => String::new(),
        }
    }

    fn import_str(self, get: impl Fn(&BatchImport) -> String) -> String {
        match self.dlg.get() {
            Some(Dlg::Import(x)) => get(&x),
            _ => String::new(),
        }
    }

    fn update_import(self, f: impl FnOnce(&mut BatchImport)) {
        self.dlg.update(|d| {
            if let Some(Dlg::Import(x)) = d.as_mut() {
                f(x);
            }
        });
    }

    fn update_category(self, f: impl FnOnce(&mut CatDetail)) {
        self.dlg.update(|d| {
            if let Some(Dlg::Category(c)) = d.as_mut() {
                f(c);
            }
        });
    }

    // ── 凭证（旧 handleVoucherAction 逐动作） ──

    /// 批次 F：把 `source` 落成该支出的凭证附件并回填路径 ——「上传 / 替换 / 拖到＋号」
    /// 三条入口共用（旧版上传与替换本就同一支 `save_attachment`，拖放只是省掉选择器一步）。
    fn voucher_attach(self, e: ExpenseVm, source: &std::path::Path) {
        let ctx = self.voucher_context(e.id, &e);
        match research_toolset_core::attachments::save_attachment(
            state::db().root_dir(),
            AttachmentKind::Expense,
            source,
            &ctx,
            e.voucher.as_ref().map(std::path::Path::new),
        ) {
            Ok(new_path) => {
                let text = new_path.display().to_string();
                if write_db("更新凭证路径失败", |c| {
                    expense::update_expense_voucher(c, e.id, Some(text))
                })
                .is_ok()
                {
                    self.reload_sub();
                }
            }
            Err(err) => self.info(format!("更新凭证失败：{err}")),
        }
    }

    fn voucher_action(self, e: ExpenseVm, action: &str) {
        // 批次 I（用户报：替换后点查看仍报错，返回重进才好）：菜单动作带着建菜单时的行快照
        // 执行，同一行刚被替换/删除过快照即过期 ⇒ 先回库重拉该行，再按最新值分派。
        self.reload_sub();
        let Some(e) = self.sub_rows.get_untracked().into_iter().find(|r| r.id == e.id) else {
            self.info("该支出记录已不存在");
            return;
        };
        let path = e.voucher.clone();
        let missing = e.missing;
        match action {
            "view" | "download" | "open_path" => {
                if missing {
                    self.info(
                        "该凭证附件文件已被删除（可能为程序外操作）。\n可通过「替换」重新上传附件，或「删除」清理此凭证记录。",
                    );
                    return;
                }
                let Some(p) = path else {
                    self.info("附件不存在");
                    return;
                };
                match action {
                    "view" => {
                        let ctl = self;
                        spawn(async move {
                            if let Err(err) = open_path(&p).await {
                                ctl.info(format!("无法打开附件：{err}"));
                            }
                        });
                    }
                    "open_path" => {
                        let ctl = self;
                        spawn(async move {
                            if reveal_path(&p).await.is_err() {
                                // 旧兜底：打开所在目录
                                let dir = std::path::Path::new(&p)
                                    .parent()
                                    .map(|d| d.to_path_buf())
                                    .unwrap_or_else(|| std::path::PathBuf::from(&p));
                                if let Err(err) = open_path(dir).await {
                                    ctl.info(format!("无法打开附件路径：{err}"));
                                }
                            }
                        });
                    }
                    _ => {
                        let ctl = self;
                        let name = file_name_of(&p);
                        spawn(async move {
                            let answer = pick_save_path(
                                SaveDialog::new()
                                    .title("另存附件")
                                    .file_name(&name)
                                    .filter(FileFilter::new("所有文件", ["*"])),
                            )
                            .await;
                            let Ok(Some(dest)) = answer else { return };
                            match copy_file(std::path::Path::new(&p), &dest) {
                                Ok(()) => ctl.info(format!("附件已保存到：\n{}", dest.display())),
                                Err(err) => ctl.info(format!("保存附件失败：{err}")),
                            }
                        });
                    }
                }
            }
            "upload" | "replace" => {
                let ctl = self;
                spawn(async move {
                    let answer = pick_paths(OpenDialog::files().title("选择凭证文件")).await;
                    let Ok(Some(paths)) = answer else { return };
                    let Some(source) = paths.first() else { return };
                    ctl.voucher_attach(e, source.as_path());
                });
            }
            _ => {
                // delete：先确认，再删文件 + 数据库置空
                let ctl = self;
                let Some(p) = path else {
                    self.info("没有可删除的附件");
                    return;
                };
                spawn(async move {
                    let answer = alert_dialog()
                        .title("确认删除")
                        .description("确定要删除此凭证附件吗？此操作不可恢复！")
                        .cancel("cancel", "取消")
                        .destructive("delete", "确认删除")
                        .show()
                        .await;
                    if answer.ok().and_then(|r| r.action).as_deref() != Some("delete") {
                        return;
                    }
                    if let Err(err) =
                        research_toolset_core::attachments::delete_attachment(std::path::Path::new(&p))
                    {
                        ctl.info(format!("删除凭证失败：{err}"));
                        return;
                    }
                    if write_db("更新凭证路径失败", |c| {
                        expense::update_expense_voucher(c, e.id, None)
                    })
                    .is_ok()
                    {
                        ctl.reload_sub();
                    }
                });
            }
        }
    }

    /// 旧 VoucherContext：财务编号 / 类别 / 金额 / 日期（生成落盘路径用）。
    fn voucher_context(self, _expense_id: i64, e: &ExpenseVm) -> AttachmentContext {
        let code = read_db("读取项目信息失败", |c| {
            let owner = budget_project(c, self.sub_budget_id())?;
            if owner < 0 {
                return Ok(None);
            }
            project_code(c, owner).map(Some)
        })
        .ok()
        .flatten()
        .flatten();
        AttachmentContext {
            financial_code: code.filter(|s: &String| !s.is_empty()),
            category: Some(e.category.clone()),
            amount: e.amount,
            date: e.date.clone(),
            base_folder: None,
        }
    }

    fn sub_budget_id(self) -> i64 {
        self.expense_view.get_untracked().map(|v| v.0).unwrap_or(-1)
    }

    // ── 导出（旧 handleExportExcel / handleExportVouchers） ──

    fn export_excel(self) {
        let Some((budget_id, year)) = self.expense_view.get_untracked() else {
            return;
        };
        let code = self.sub_code();
        let ctl = self;
        spawn(async move {
            let answer = pick_save_path(
                SaveDialog::new()
                    .title("导出支出记录")
                    .file_name(format!("支出记录_{code}_{year}.xlsx"))
                    .filter(xlsx_filter()),
            )
            .await;
            let Ok(Some(path)) = answer else { return };
            let rows = match read_db("查询支出失败", |c| {
                expense::list_expenses_by_budget(c, budget_id)
            }) {
                Ok(v) => v,
                Err(e) => {
                    ctl.info(format!("导出失败：{e}"));
                    return;
                }
            };
            match research_toolset_core::excel::export_expenses_to_xlsx(&path, &rows) {
                Ok(()) => ctl.info(format!("导出成功：{}", path.display())),
                Err(e) => ctl.info(format!("导出失败：{e}")),
            }
        });
    }

    /// 旧 projectFinancialCode ?? "项目"。
    fn sub_code(self) -> String {
        self.cur_project
            .get_untracked()
            .map(|p| if p.code.is_empty() { "项目".to_string() } else { p.code })
            .unwrap_or_else(|| "项目".to_string())
    }

    fn export_vouchers(self) {
        let Some((_, year)) = self.expense_view.get_untracked() else {
            return;
        };
        let rows: Vec<ExpenseVm> = self
            .filtered
            .get_untracked()
            .into_iter()
            .filter(|e| e.voucher.is_some())
            .collect();
        if rows.is_empty() {
            self.info("当前筛选结果中没有带凭证附件的支出");
            return;
        }
        let code = self.sub_code();
        let ctl = self;
        spawn(async move {
            let answer = pick_paths(OpenDialog::folders().title("选择凭证附件保存位置")).await;
            let Ok(Some(dirs)) = answer else { return };
            let Some(dir) = dirs.first() else { return };
            let base = dir.join(format!("凭证_{code}_{year}_{}", stamp()));
            let mut count = 0_usize;
            let mut skipped = 0_usize;
            let mut failure: Option<String> = None;
            for e in &rows {
                let Some(p) = e.voucher.as_deref() else { continue };
                if e.missing {
                    skipped += 1;
                    continue;
                }
                let dest = base.join(format!("{}_{}", e.id, file_name_of(p)));
                if let Err(err) = copy_file(std::path::Path::new(p), &dest) {
                    failure = Some(err);
                    break;
                }
                count += 1;
            }
            match failure {
                Some(err) => ctl.info(format!("导出附件失败：{err}")),
                None => {
                    let mut msg = format!("导出完成，共 {count} 个凭证附件");
                    if skipped > 0 {
                        msg.push_str(&format!("\n（{skipped} 个附件文件缺失，已跳过）"));
                    }
                    msg.push_str(&format!("\n保存位置：{}", base.display()));
                    ctl.info(msg);
                }
            }
        });
    }

    // ── 批量导入（旧 BatchImportDialog 四动作） ──

    fn open_batch_import(self) {
        let project_id = self.pid();
        let budget_id = self.sub_budget_id();
        if project_id <= 0 || budget_id <= 0 {
            return;
        }
        self.dlg.set(Some(Dlg::Import(BatchImport {
            project_id,
            budget_id,
            file_path: String::new(),
            rows: None,
            error: String::new(),
            parsing: false,
            importing: false,
            dragging: false,
            drag_error: String::new(),
        })));
    }

    fn import_select_file(self) {
        let ctl = self;
        spawn(async move {
            let answer = pick_paths(
                OpenDialog::files()
                    .title("选择支出导入文件")
                    .filter(FileFilter::new("Excel", ["xlsx", "xls"]))
                    .filter(FileFilter::new("CSV", ["csv"])),
            )
            .await;
            // 旧版：选择器出错就静默无反应；本壳把原因显示到弹窗里（用户取消不算错）
            if let Err(e) = &answer {
                let msg = format!("打开文件选择器失败：{e}");
                ctl.update_import(|x| x.drag_error = msg);
                return;
            }
            let Ok(Some(paths)) = answer else { return };
            let Some(path) = paths.first() else { return };
            // 批次 E：选定即自动解析（旧版这里只落路径，要再点一次「解析预览」）
            ctl.import_adopt(path.display().to_string());
        });
    }

    fn import_parse(self) {
        let path = self.import_str(|x| x.file_path.clone());
        if path.is_empty() {
            self.info("请先选择文件！");
            return;
        }
        self.import_parse_path(path);
    }

    /// 批次 E：「落定路径 + 立刻解析」，选择器与拖放共用一条路。
    fn import_adopt(self, path: String) {
        self.update_import(|x| {
            x.file_path = path.clone();
            x.rows = None;
            x.error = String::new();
            x.drag_error = String::new();
            x.dragging = false;
        });
        self.import_parse_path(path);
    }

    /// 批次 E：`onFileDrop` 的 uris → 白名单里第一个文件 → `import_adopt`；
    /// 一个都不合服 → 行内提示（不动已选路径）。
    fn import_dropped(self, uris: Vec<String>) {
        match crate::ui::first_dropped_file(&uris, &["xlsx", "xls", "csv"]) {
            Some(path) => self.import_adopt(path),
            None => self.update_import(|x| {
                x.dragging = false;
                x.drag_error = "拖入的内容不受支持，只认 .xlsx / .xls / .csv 文件".to_string();
            }),
        }
    }

    fn import_parse_path(self, path: String) {
        let ctl = self;
        ctl.update_import(|x| {
            x.parsing = true;
            x.error = String::new();
            x.rows = None;
        });
        spawn(async move {
            let out = research_toolset_core::excel::parse_expenses_from_xlsx(std::path::Path::new(&path))
                .map_err(|e| e.to_string());
            match out {
                Ok(rows) => ctl.update_import(|x| {
                    x.parsing = false;
                    x.rows = Some(rows);
                }),
                Err(e) => ctl.update_import(|x| {
                    x.parsing = false;
                    x.error = e;
                }),
            }
        });
    }

    fn import_download_template(self) {
        let ctl = self;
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
                ("设备费", "设备A采购", "型号X", "供应商A", 10000.0, &day, "示例数据1"),
                ("材料费", "材料B采购", "型号Y", "供应商B", 5000.0, "", "示例数据2"),
            ];
            match research_toolset_core::excel::generate_expense_import_template(&path, &rows) {
                Ok(()) => ctl.info(format!("模板已保存至：{}", path.display())),
                Err(e) => ctl.info(format!("保存模板失败：{e}")),
            }
        });
    }

    /// 旧 doImport：batch_add_expenses → 「成功导入 N 条记录！」 → onImported。
    fn import_confirm(self) {
        let Some(Dlg::Import(x)) = self.dlg.get_untracked() else {
            return;
        };
        let Some(rows) = x.rows.clone().filter(|v| !v.is_empty()) else {
            return;
        };
        let ctl = self;
        ctl.update_import(|v| v.importing = true);
        match read_db("批量导入支出失败", |c| {
            expense::batch_add_expenses(c, x.project_id, x.budget_id, &rows)
        }) {
            Ok(n) => {
                state::refresh();
                ctl.info(format!("成功导入 {n} 条记录！"));
                ctl.dlg.set(None);
            }
            Err(e) => {
                ctl.info(format!("批量导入支出失败：{e}"));
                ctl.update_import(|v| v.importing = false);
            }
        }
    }
}

/// 复制文件（旧 copy_attachment_file：目标父目录不存在则创建）。
fn copy_file(source: &std::path::Path, dest: &std::path::Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("创建目标目录失败（{}）: {e}", parent.display()))?;
    }
    std::fs::copy(source, dest)
        .map(|_| ())
        .map_err(|e| format!("复制文件失败（{} → {}）: {e}", source.display(), dest.display()))
}

// ───────────────────────── 弹窗 1：预算表单（560） ─────────────────────────

/// 旧表单体是 `<form onSubmit>`：单行框里回车 = 点「保存」；`<textarea>` 里回车是换行，不接（date 走日历弹层，同样不接）。
fn submit_budget_by_enter(ctl: Ctl) {
    if ctl.budget_busy() {
        return;
    }
    if let Some(f) = ctl.budget_form() {
        ctl.submit_budget(f);
    }
}

/// 同上（支出表单）。
fn submit_expense_by_enter(ctl: Ctl) {
    if ctl.expense_busy() {
        return;
    }
    if let Some(Dlg::Expense(f)) = ctl.dlg.get_untracked() {
        ctl.submit_expense(f);
    }
}

fn budget_dialog(ctl: Ctl) -> AnyElement {
    let Some(form) = ctl.budget_form() else {
        return view().into_element();
    };
    let is_total = form.mode == BMode::Total;
    let is_edit = form.mode != BMode::Add;
    let title = if is_total {
        "编辑总预算"
    } else if is_edit {
        "编辑年度预算"
    } else {
        "新增年度预算"
    };
    let mut body = view().gap(px(16.0));
    // 错误条 / 信息条
    body = body.child(form_error(move || match ctl.dlg.get() {
        Some(Dlg::Budget(f)) => f.error,
        _ => String::new(),
    }));
    // 顶部：年度（年度模式）或 总预算 / 项目总经费（总预算模式）
    if is_total {
        body = body.child(
            view()
                .flex_row()
                .items_end()
                .gap(px(24.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(sub_label("总预算"))
                        .child(
                            text(move || format!("{:.2} 万元", ctl.budget_total()))
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(sub_label("项目总经费"))
                        .child(
                            text(move || match ctl.cur_project.get().and_then(|p| p.total_budget) {
                                Some(v) => format!("{v:.2} 万元"),
                                None => "未设置".to_string(),
                            })
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || crate::ui::accent()),
                        ),
                ),
        );
    } else {
        body = body.child(
            view()
                .flex_row()
                .items_end()
                .gap(px(24.0))
                .child(
                    view()
                        .w(px(160.0))
                        .flex_shrink_0()
                        .gap(px(4.0))
                        .child(sub_label("年度 *"))
                        .child(field(
                            move || match ctl.dlg.get() {
                                Some(Dlg::Budget(f)) => f.year,
                                _ => String::new(),
                            },
                            move |v| ctl.set_budget_year(v),
                            "2024",
                            true,
                            move || is_edit,
                        )
                        .on_submit(move |_: &str| submit_budget_by_enter(ctl))),
                ),
        );
        if is_edit {
            body = body.child(muted("编辑时不可修改年度", 11.0));
        }
    }
    if !is_total {
        // 3 列表格：费用类别 / 预算金额 / 结余金额（+ 总计行）
        body = body.child(budget_table(ctl, is_total));
    } else {
        body = body.child(budget_grid(ctl));
    }
    // 底部：（新增模式）导入预算计划 + 取消 + 保存
    let mut footer: Vec<AnyElement> = Vec::new();
    if !is_edit {
        footer.push(
            btn(
                move || {
                    SharedString::from(if ctl.import_busy.get() {
                        "加载中…"
                    } else {
                        "导入预算计划"
                    })
                },
                Kind::Normal,
                move || ctl.import_busy.get(),
                move || ctl.import_budget_plan(),
            )
            .into_element(),
        );
        footer.push(view().flex_1().into_element());
    }
    footer.push(
        btn_str("取消", Kind::Normal, move || ctl.budget_busy(), {
            let ctl = ctl;
            move || ctl.dlg.set(None)
        })
        .into_element(),
    );
    footer.push(
        btn(
            move || SharedString::from(if ctl.budget_busy() { "保存中…" } else { "保存" }),
            Kind::Primary,
            move || ctl.budget_busy(),
            move || {
                if let Some(f) = ctl.budget_form() {
                    ctl.submit_budget(f);
                }
            },
        )
        .into_element(),
    );
    modal(title, 560.0, move || ctl.dlg.set(None), body, footer_btns(footer))
}

impl Ctl {
    fn budget_busy(self) -> bool {
        matches!(self.dlg.get(), Some(Dlg::Budget(f)) if f.busy)
    }
}

/// 年度模式：费用类别 / 预算金额 / 结余金额 三列（含总计行）。
fn budget_table(ctl: Ctl, _is_total: bool) -> AnyElement {
    let header = view()
        .flex_row()
        .items_center()
        .gap(px(24.0))
        .child(budget_col(sub_label("费用类别"), 1.1))
        .child(budget_col(sub_label("预算金额"), 1.0))
        .child(budget_col(sub_label("结余金额"), 1.1));
    let rows: Vec<AnyElement> = CATS
        .iter()
        .enumerate()
        .map(|(i, c)| {
            view()
                .flex_row()
                .items_center()
                .gap(px(24.0))
                .child(budget_col(
                    text(c.label())
                        .text_size(px(13.0))
                        .text_color(move || theme().foreground)
                        .into_element(),
                    1.1,
                ))
                .child(budget_col(
                    field(
                        move || match ctl.dlg.get() {
                            Some(Dlg::Budget(f)) => f.amounts.get(i).cloned().unwrap_or_default(),
                            _ => String::new(),
                        },
                        move |v| ctl.set_budget_amount(i, v),
                        "0.00",
                        true,
                        || false,
                    )
                    .on_submit(move |_: &str| submit_budget_by_enter(ctl))
                    .into_element(),
                    1.0,
                ))
                .child(budget_col(
                    text(move || category_balance(ctl, c.label()))
                        .text_size(px(12.0))
                        .text_right()
                        .text_color(move || theme().muted_foreground)
                        .into_element(),
                    1.1,
                ))
                .into_element()
        })
        .collect();
    let total_row = view()
        .flex_row()
        .items_center()
        .gap(px(24.0))
        .border_t(px(1.0))
        .border_color(move || theme().border)
        .pt(px(6.0))
        .child(budget_col(
            text("总计")
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .into_element(),
            1.1,
        ))
        .child(budget_col(
            text(move || format!("{:.2} 万元", ctl.budget_total()))
                .text_size(px(14.0))
                .text_right()
                .font_weight(FontWeight::SEMIBOLD)
                .into_element(),
            1.0,
        ))
        .child(budget_col(
            text(move || match ctl.balances.get() {
                Some((total, _)) => format!("{total:.2} 万元"),
                None => "未设置总预算".to_string(),
            })
            .text_size(px(12.0))
            .text_right()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || theme().muted_foreground)
            .into_element(),
            1.1,
        ));
    view().gap(px(4.0)).child(header).child(rows).child(total_row).into_element()
}

fn budget_col(item: impl IntoElement, grow: f32) -> View {
    view()
        .flex_grow(grow)
        .flex_shrink(1.0)
        .basis(px(0.0))
        .flex_row()
        .items_center()
        .child(item)
}

/// 科目结余文案（无总预算 → 「未设置总预算」）。
fn category_balance(ctl: Ctl, cat: &str) -> String {
    match ctl.balances.get() {
        Some((_, list)) => list
            .iter()
            .find(|(c, _)| c == cat)
            .map(|(_, v)| format!("{v:.2} 万元"))
            .unwrap_or_else(|| "未设置总预算".to_string()),
        None => "未设置总预算".to_string(),
    }
}

/// 总预算模式：科目金额两列网格。
fn budget_grid(ctl: Ctl) -> AnyElement {
    view()
        .gap(px(10.0))
        .child(
            CATS.iter()
                .enumerate()
                .collect::<Vec<_>>()
                .chunks(2)
                .map(|pair| {
                    let cells: Vec<AnyElement> = pair
                        .iter()
                        .map(|(i, c)| {
                            let index = *i;
                            budget_col(
                                f_row(
                                    c.label(),
                                    field(
                                        move || match ctl.dlg.get() {
                                            Some(Dlg::Budget(f)) => {
                                                f.amounts.get(index).cloned().unwrap_or_default()
                                            }
                                            _ => String::new(),
                                        },
                                        move |v| ctl.set_budget_amount(index, v),
                                        "0.00",
                                        true,
                                        || false,
                                    )
                                    .on_submit(move |_: &str| submit_budget_by_enter(ctl)),
                                )
                                .into_element(),
                                1.0,
                            )
                            .into_element()
                        })
                        .collect();
                    let cells2: Vec<AnyElement> = cells
                        .into_iter()
                        .map(|c| view().flex_grow(1.0).flex_shrink(1.0).basis(px(0.0)).child(c).into_element())
                        .collect();
                    view().flex_row().gap(px(24.0)).child(cells2).into_element()
                })
                .collect::<Vec<_>>(),
        )
        .into_element()
}

// ─────────────────── 弹窗 2：选择预算计划导入（420） ───────────────────

fn plan_dialog(ctl: Ctl) -> AnyElement {
    let Some(_pick) = ctl.plan.get() else {
        return view().into_element();
    };
    let items = move || {
        ctl.plan
            .get()
            .map(|p| {
                p.plans
                    .iter()
                    .map(|plan| SelectItem::new(plan.id.to_string(), plan.name.clone()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    modal(
        "选择预算计划导入",
        420.0,
        move || ctl.plan.set(None),
        view()
            .gap(px(8.0))
            .child(
                text("请选择要导入的预算计划：")
                    .text_size(px(13.5))
                    .text_color(move || theme().foreground),
            )
            .child(
                select().popup_class(crate::ui::POPUP_CLASS)
                    .item_class(crate::ui::ITEM_CLASS)
                    .render_item(|i: &nsh_base::SelectEntry| crate::ui::sel_item(i))
                    .offset(px(4.0))
                    .items(items)
                    .value(move || {
                        SelectValue::Controlled(
                            ctl.plan.get().map(|p| SharedString::from(p.sel.to_string())),
                        )
                    })
                    .trigger(sel_trigger(
                        move || {
                            let sel = ctl.plan.get().map(|p| p.sel).unwrap_or(-1);
                            ctl.plan
                                .get()
                                .and_then(|p| {
                                    p.plans.iter().find(|x| x.id == sel).map(|x| x.name.clone())
                                })
                                .unwrap_or_else(|| "请选择预算计划…".to_string())
                        },
                        None,
                        32.0,
                    ))
                    .w_full()
                    .h(px(32.0))
                    .on_change(move |v: &Option<SharedString>| {
                        if let Some(v) = v {
                            let id = v.parse::<i64>().unwrap_or(-1);
                            ctl.plan.update(|p| {
                                if let Some(p) = p.as_mut() {
                                    p.sel = id;
                                }
                            });
                        }
                    }),
            ),
        footer_btns(vec![
            btn_str("取消", Kind::Normal, || false, {
                let ctl = ctl;
                move || ctl.plan.set(None)
            })
            .into_element(),
            btn_str("确定", Kind::Primary, || false, move || ctl.confirm_import_plan())
                .into_element(),
        ]),
    )
}

// ─────────────────── 弹窗 3：科目支出明细（760） ───────────────────

fn category_dialog(ctl: Ctl) -> AnyElement {
    let head_fn = move || {
        vec![
            head_cell("年度", 70.0, false, false).into_element(),
            cat_sort_head(ctl, SortKey::Date, 110.0, "日期"),
            cat_sort_head(ctl, SortKey::Content, 0.0, "支出内容"),
            head_cell("供应商", 110.0, false, false).into_element(),
            cat_sort_head(ctl, SortKey::Amount, 120.0, "金额(元)"),
            head_cell_last("备注", 110.0, false, false).into_element(),
        ]
    };
    let body = view()
        .gap(px(8.0))
        .child(
            text(move || {
                let detail = match ctl.dlg.get() {
                    Some(Dlg::Category(c)) => c,
                    _ => return String::new(),
                };
                let n = detail.rows.len();
                let prefix = if detail.scope_label.is_empty() {
                    "项目全部年度中".to_string()
                } else {
                    format!("{}中", detail.scope_label)
                };
                format!(
                    "{prefix}「{}」科目的支出记录，共 {n} 笔；科目预算 {} 万元。",
                    detail.category,
                    fmt(detail.budget_amount)
                )
            })
            .text_size(px(12.5))
            .text_color(move || theme().muted_foreground),
        )
        .child(dynamic(move || {
            let err = ctl.category_str(|c| c.error.clone());
            if err.is_empty() {
                None
            } else {
                Some(error_note("加载失败：", move || err.clone()).into_element())
            }
        }))
        .child(table_frame(vec![
            table_head(head_fn()).into_element(),
            dynamic(move || category_rows(ctl)).into_element(),
        ]));
    modal(
        move || {
            let scope = ctl.category_str(|c| c.scope_label.clone());
            let cat = ctl.category_str(|c| c.category.clone());
            SharedString::from(if scope.is_empty() {
                format!("{cat} · 支出明细")
            } else {
                format!("{cat} · 支出明细（{scope}）")
            })
        },
        760.0,
        move || ctl.dlg.set(None),
        body,
        footer_btns(vec![btn_str("关闭", Kind::Normal, || false, {
            let ctl = ctl;
            move || ctl.dlg.set(None)
        })
        .into_element()]),
    )
}

/// 科目明细表体（排序 + 合计行）。
fn category_rows(ctl: Ctl) -> Vec<AnyElement> {
    let Some(detail) = (match ctl.dlg.get() {
        Some(Dlg::Category(c)) => Some(c),
        _ => None,
    }) else {
        return Vec::new();
    };
    if detail.rows.is_empty() {
        return vec![view()
            .w_full()
            .items_center()
            .py(px(16.0))
            .child(
                text("该科目暂无支出记录")
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground),
            )
            .into_element()];
    }
    let mut rows = detail.rows.clone();
    let mul = if detail.asc { 1 } else { -1 };
    rows.sort_by(|a, b| {
        let cmp = if detail.by_amount {
            a.amount
                .unwrap_or(0.0)
                .partial_cmp(&b.amount.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        } else {
            a.date
                .clone()
                .unwrap_or_default()
                .cmp(&b.date.clone().unwrap_or_default())
        };
        let cmp = match mul {
            1 => cmp,
            _ => cmp.reverse(),
        };
        cmp.then(b.id.cmp(&a.id))
    });
    let mut out: Vec<AnyElement> = rows
        .iter()
        .map(|r| {
            row_band(
                vec![
                    cell_text(
                        r.year.map(|y| y.to_string()).unwrap_or_else(|| "—".to_string()),
                        70.0,
                        false,
                        false,
                        false,
                    )
                    .into_element(),
                    cell_text(
                        r.date.clone().unwrap_or_else(|| "—".to_string()),
                        110.0,
                        false,
                        false,
                        false,
                    )
                    .into_element(),
                    cell_text(r.content.clone(), 0.0, false, false, true).into_element(),
                    cell_text(
                        r.supplier.clone().unwrap_or_else(|| "—".to_string()),
                        110.0,
                        false,
                        false,
                        false,
                    )
                    .into_element(),
                    cell_text(fmt(r.amount.unwrap_or(0.0)), 120.0, true, false, false).into_element(),
                    cell_text(
                        r.remarks.clone().unwrap_or_else(|| "—".to_string()),
                        110.0,
                        false,
                        false,
                        false,
                    )
                    .into_element(),
                ],
                32.0,
            )
            .into_element()
        })
        .collect::<Vec<_>>();
    out.push(
        row_band(
            vec![
                view()
                    .flex_grow(1.0)
                    .flex_shrink(1.0)
                    .basis(px(0.0))
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .px_2()
                    .child(
                        text("合计")
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .into_element(),
                cell_text(
                    fmt(detail.rows.iter().map(|r| r.amount.unwrap_or(0.0)).sum()),
                    120.0,
                    true,
                    false,
                    false,
                )
                .into_element(),
                view().w(px(110.0)).flex_shrink_0().into_element(),
            ],
            32.0,
        )
        .bg(move || theme().muted)
        .into_element(),
    );
    out
}

fn cat_sort_head(ctl: Ctl, key: SortKey, width: f32, label: &'static str) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .px_2()
        .flex_shrink_0()
        .when(width > 0.0, |v| v.w(px(width)))
        .when(width == 0.0, |v| {
            v.flex_grow(1.0).flex_shrink(1.0).basis(px(0.0))
        })
        .cursor_pointer()
        .on_press(move || {
            ctl.update_category(|c| {
                let by_amount = matches!(key, SortKey::Amount);
                if c.by_amount == by_amount {
                    c.asc = !c.asc;
                } else {
                    c.by_amount = by_amount;
                    c.asc = false;
                }
            });
        })
        .child(
            text(move || {
                let by_amount = matches!(key, SortKey::Amount);
                let mark = match ctl.dlg.get() {
                    Some(Dlg::Category(c)) if c.by_amount == by_amount => {
                        if c.asc { " ▲" } else { " ▼" }
                    }
                    _ => "",
                };
                format!("{label}{mark}")
            })
            .text_size(px(12.0))
            .text_color(move || theme().muted_foreground),
        )
        .into_element()
}
// ─────────────────── 弹窗 4：删除预算确认（420） ───────────────────

fn delete_dialog(ctl: Ctl) -> AnyElement {
    let Some(target) = (match ctl.dlg.get_untracked() {
        Some(Dlg::Delete(t)) => Some(t),
        _ => None,
    }) else {
        return view().into_element();
    };
    let label = target.label.clone();
    modal(
        "确认删除",
        420.0,
        move || ctl.dlg.set(None),
        view().gap(px(8.0)).child(
            view()
                .flex_row()
                .flex_wrap()
                .gap(px(4.0))
                .child(
                    text("确定要删除选中的预算")
                        .text_size(px(13.5))
                        .text_color(move || theme().foreground),
                )
                .child(
                    text(format!(" {label} "))
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    text("及其所有相关数据（包括支出记录）吗？")
                        .text_size(px(13.5))
                        .text_color(move || theme().foreground),
                ),
        ).child(muted("此操作不可恢复！", 12.5)),
        footer_btns(vec![
            btn_str("取消", Kind::Normal, || false, {
                let ctl = ctl;
                move || ctl.dlg.set(None)
            })
            .into_element(),
            btn_str("确认删除", Kind::Danger, || false, move || {
                if let Some(Dlg::Delete(t)) = ctl.dlg.get_untracked() {
                    ctl.confirm_delete_budget(t);
                }
            })
            .into_element(),
        ]),
    )
}

// ─────────────────── 弹窗 5：支出表单（520） ───────────────────

fn expense_dialog(ctl: Ctl) -> AnyElement {
    let Some(form) = (match ctl.dlg.get_untracked() {
        Some(Dlg::Expense(f)) => Some(f),
        _ => None,
    }) else {
        return view().into_element();
    };
    let title = if form.id > 0 { "编辑支出信息" } else { "新增支出信息" };
    let body = view()
        .gap(px(12.0))
        .child(form_error(move || match ctl.dlg.get() {
            Some(Dlg::Expense(f)) => f.error,
            _ => String::new(),
        }))
        .child(form_info(
            move || matches!(ctl.dlg.get(), Some(Dlg::Expense(f)) if f.loading),
            "正在加载支出数据…",
        ))
        .child(f_row(
            "费用类别 *",
            {
                let items = move || {
                    CATS.iter()
                        .map(|c| SelectItem::new(c.label(), c.label()))
                        .collect::<Vec<_>>()
                };
                select().popup_class(crate::ui::POPUP_CLASS)
                    .item_class(crate::ui::ITEM_CLASS)
                    .render_item(|i: &nsh_base::SelectEntry| crate::ui::sel_item(i))
                    .offset(px(4.0))
                    .items(items)
                    .value(move || {
                        SelectValue::Controlled(Some(SharedString::from(
                            ctl.expense_str(|f| f.category.clone()),
                        )))
                    })
                    .trigger(sel_trigger(
                        move || ctl.expense_str(|f| f.category.clone()),
                        None,
                        32.0,
                    ))
                    .h(px(32.0))
                    .on_change(move |v: &Option<SharedString>| {
                        if let Some(v) = v {
                            let owned = v.to_string();
                            ctl.set_expense(|f, x| f.category = x, owned);
                        }
                    })
            },
        ))
        .child(f_row(
            "开支内容 *",
            field(
                move || ctl.expense_str(|f| f.content.clone()),
                move |v| ctl.set_expense(|f, x| f.content = x, v),
                "请输入开支内容",
                false,
                || false,
            )
            .on_submit(move |_: &str| submit_expense_by_enter(ctl)),
        ))
        .child(f_row(
            "规格型号",
            field(
                move || ctl.expense_str(|f| f.specification.clone()),
                move |v| ctl.set_expense(|f, x| f.specification = x, v),
                "可选",
                false,
                || false,
            )
            .on_submit(move |_: &str| submit_expense_by_enter(ctl)),
        ))
        .child(f_row(
            "供应商",
            field(
                move || ctl.expense_str(|f| f.supplier.clone()),
                move |v| ctl.set_expense(|f, x| f.supplier = x, v),
                "可选",
                false,
                || false,
            )
            .on_submit(move |_: &str| submit_expense_by_enter(ctl)),
        ))
        .child(f_row(
            "报账金额（元） *",
            field(
                move || ctl.expense_str(|f| f.amount.clone()),
                move |v| ctl.set_expense(|f, x| f.amount = x, v),
                "单位：元",
                true,
                || false,
            )
            .on_submit(move |_: &str| submit_expense_by_enter(ctl)),
        ))
        .child(f_row(
            "报账日期 *",
            crate::ui::date_field(
                move || ctl.expense_str(|f| f.date.clone()),
                move |v| ctl.set_expense(|f, x| f.date = x, v),
                "YYYY-MM-DD",
                30.0,
                -1.0,
                || {},
            ),
        ))
        .child(f_row(
            "备注",
            field(
                move || ctl.expense_str(|f| f.remarks.clone()),
                move |v| ctl.set_expense(|f, x| f.remarks = x, v),
                "可选",
                false,
                || false,
            )
            .on_submit(move |_: &str| submit_expense_by_enter(ctl)),
        ))
        .child(voucher_field(ctl));
    let mut footer: Vec<AnyElement> = Vec::new();
    footer.push(
        btn_str("批量导入", Kind::Normal, move || ctl.expense_busy(), {
            let ctl = ctl;
            move || ctl.open_batch_import()
        })
        .into_element(),
    );
    footer.push(view().flex_1().into_element());
    footer.push(
        btn_str("取消", Kind::Normal, move || ctl.expense_busy(), {
            let ctl = ctl;
            move || ctl.dlg.set(None)
        })
        .into_element(),
    );
    footer.push(
        btn(
            move || SharedString::from(if ctl.expense_busy() { "保存中…" } else { "保存" }),
            Kind::Primary,
            move || ctl.expense_busy(),
            move || {
                if let Some(Dlg::Expense(f)) = ctl.dlg.get_untracked() {
                    ctl.submit_expense(f);
                }
            },
        )
        .into_element(),
    );
    modal(title, 520.0, move || ctl.dlg.set(None), body, footer_btns(footer))
}

impl Ctl {
    fn expense_busy(self) -> bool {
        matches!(self.dlg.get(), Some(Dlg::Expense(f)) if f.busy)
    }

    /// 支出表单里的「选择凭证文件」（旧只记路径，不搬文件）。
    fn pick_voucher_for_form(self) {
        let ctl = self;
        spawn(async move {
            let answer = pick_paths(
                OpenDialog::files()
                    .title("选择凭证文件")
                    .filter(FileFilter::new(
                        "支持的文件",
                        ["pdf", "jpg", "jpeg", "png", "doc", "docx", "xls", "xlsx"],
                    )),
            )
            .await;
            let Ok(Some(paths)) = answer else { return };
            let Some(path) = paths.first() else { return };
            let text = path.display().to_string();
            ctl.set_expense(|f, x| f.voucher = x, text);
        });
    }
}

/// 凭证字段：按钮（选择/重新选择）+ 文件名 + 完整路径提示。
fn voucher_field(ctl: Ctl) -> AnyElement {
    view()
        .gap(px(4.0))
        .child(
            text("支出凭证")
                .text_size(px(13.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(btn(
                    move || {
                        SharedString::from(if !ctl.expense_str(|f| f.voucher.clone()).is_empty() {
                            "重新选择文件"
                        } else {
                            "选择凭证文件"
                        })
                    },
                    Kind::Normal,
                    || false,
                    move || ctl.pick_voucher_for_form(),
                ))
                .child(dynamic(move || {
                    let path = ctl.expense_str(|f| f.voucher.clone());
                    if path.is_empty() {
                        None
                    } else {
                        Some(
                            text(file_name_of(&path))
                                .text_size(px(13.0))
                                .truncate()
                                .text_color(move || theme().foreground)
                                .into_element(),
                        )
                    }
                })),
        )
        .child(dynamic(move || {
            let path = ctl.expense_str(|f| f.voucher.clone());
            if path.is_empty() {
                None
            } else {
                Some(muted(format!("已选: {path}"), 12.0).into_element())
            }
        }))
        .into_element()
}

// ─────────────────── 弹窗 6：批量导入支出（760） ───────────────────

fn import_dialog(ctl: Ctl) -> AnyElement {
    let head_fn = move || {
        vec![
            head_cell("费用类别", X_CAT, false, false).into_element(),
            head_cell("开支内容", X_CONTENT, false, true).into_element(),
            head_cell("规格型号", X_SPEC, false, false).into_element(),
            head_cell("供应商", X_SUP, false, false).into_element(),
            head_cell("报账金额(元)", X_AMT, true, false).into_element(),
            head_cell("报账日期", X_DATE, false, false).into_element(),
            head_cell_last("备注", X_REMARK, false, false).into_element(),
        ]
    };
    let body = view()
        .gap(px(10.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                // 落点高亮：拖文件在窗口上方时（监听挂页根，见 `fund()`）整行描 accent 边。
                // NSH 没有虚线边框能力 → 实线 accent + 6% 底色（记 NOTES-API.md 批次 E）。
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(crate::ui::FIELD_RADIUS))
                .border(px(1.0))
                .border_color(move || {
                    if ctl.import_dragging() {
                        crate::ui::accent()
                    } else {
                        theme().border
                    }
                })
                .bg(move || {
                    if ctl.import_dragging() {
                        crate::ui::accent().opacity(0.06)
                    } else {
                        crate::ui::field_bg()
                    }
                })
                .child(sub_label("选择文件:"))
                .child(
                    text(move || {
                        let p = ctl.import_str(|x| x.file_path.clone());
                        if p.is_empty() {
                            "未选择文件".to_string()
                        } else {
                            p
                        }
                    })
                    .text_size(px(13.0))
                    .flex_1()
                    .min_w(px(0.0))
                    .truncate()
                    .text_color(move || {
                        if ctl.import_str(|x| x.file_path.clone()).is_empty() {
                            theme().muted_foreground
                        } else {
                            theme().foreground
                        }
                    }),
                )
                .child(btn_str("选择", Kind::Normal, || false, {
                    let ctl = ctl;
                    move || ctl.import_select_file()
                })),
        )
        .child(
            text(move || {
                if ctl.import_dragging() {
                    "松开鼠标即可载入该文件并自动解析预览"
                } else {
                    "也可直接把 .xlsx / .xls / .csv 文件拖到这个弹窗上，选定后自动解析预览"
                }
            })
            .text_size(px(12.0))
            .text_color(move || {
                if ctl.import_dragging() {
                    crate::ui::accent()
                } else {
                    theme().muted_foreground
                }
            }),
        )
        .child(dynamic(move || {
            let err = ctl.import_str(|x| x.drag_error.clone());
            if err.is_empty() {
                None
            } else {
                Some(error_note("无法导入：", move || err.clone()).into_element())
            }
        }))
        .child(
            text("注意事项：\n1. 费用类别、开支内容和报账金额为必填项\n2. 费用类别必须是系统预设的类别之一\n3. 报账金额必须大于0\n4. 报账日期格式为YYYY-MM-DD，可为空")
                .text_size(px(12.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(dynamic(move || {
            let err = ctl.import_str(|x| x.error.clone());
            if err.is_empty() {
                None
            } else {
                Some(error_note("导入文件校验失败：", move || err.clone()).into_element())
            }
        }))
        .child(dynamic(move || {
            let rows: Vec<ParsedExpense> = match ctl.dlg.get() {
                Some(Dlg::Import(x)) => x.rows.clone().unwrap_or_default(),
                _ => Vec::new(),
            };
            if rows.is_empty() {
                return Vec::<AnyElement>::new();
            }
            vec![
                {
                    let mut cells = vec![table_head(head_fn()).into_element()];
                    cells.extend(rows.iter().map(|p| {
                        row_band(
                            vec![
                                cell_text(p.category.clone(), X_CAT, false, false, false)
                                    .into_element(),
                                cell_text(p.content.clone(), X_CONTENT, false, false, true)
                                    .into_element(),
                                cell_text(
                                    p.specification.clone().unwrap_or_default(),
                                    X_SPEC,
                                    false,
                                    false,
                                    false,
                                )
                                .into_element(),
                                cell_text(
                                    p.supplier.clone().unwrap_or_default(),
                                    X_SUP,
                                    false,
                                    false,
                                    false,
                                )
                                .into_element(),
                                cell_text(fmt(p.amount), X_AMT, true, false, false).into_element(),
                                cell_text(p.date.clone(), X_DATE, false, false, false)
                                    .into_element(),
                                cell_text(
                                    p.remarks.clone().unwrap_or_default(),
                                    X_REMARK,
                                    false,
                                    false,
                                    false,
                                )
                                .into_element(),
                            ],
                            32.0,
                        )
                        .into_element()
                    }));
                    table_frame(cells).into_element()
                },
                muted(
                    format!("共解析 {} 条支出，确认无误后点击「确认导入」。", rows.len()),
                    12.5,
                )
                .into_element(),
            ]
        }));
    let mut footer: Vec<AnyElement> = Vec::new();
    footer.push(
        btn_str("下载模板", Kind::Normal, || false, {
            let ctl = ctl;
            move || ctl.import_download_template()
        })
        .into_element(),
    );
    footer.push(
        btn(
            move || {
                SharedString::from(if ctl.import_busy_flag() { "解析中…" } else { "解析预览" })
            },
            Kind::Normal,
            move || ctl.import_busy_flag(),
            move || ctl.import_parse(),
        )
        .into_element(),
    );
    footer.push(view().flex_1().into_element());
    footer.push(
        btn_str("取消", Kind::Normal, move || ctl.importing_flag(), {
            let ctl = ctl;
            move || ctl.dlg.set(None)
        })
        .into_element(),
    );
    footer.push(
        btn(
            move || {
                SharedString::from(if ctl.importing_flag() { "导入中…" } else { "确认导入" })
            },
            Kind::Primary,
            move || !ctl.import_ready(),
            move || ctl.import_confirm(),
        )
        .into_element(),
    );
    modal_files(
        "批量导入支出信息",
        760.0,
        move || ctl.dlg.set(None),
        body,
        footer_btns(footer),
        ctl,
    )
}

/// 批次 E：导入弹窗专用外壳 = `ui::dialog_shell_files`（**卡片**接文件拖放）。
///
/// 为什么必须挂在弹窗子树里：NSH 的拖放命中从最内层视图往上找 `onFileDrop` 监听，
/// 撞见 `ViewKind::Modal` 就返回 None（`nsh-platform-windows::input::file_drop_target`）
/// ⇒ 原生弹窗开着时，监听挂页根/窗口永远不会被选中，OLE 回 `DROPEFFECT_NONE`，
/// 光标就是你看到的那个🚫（本轮先挂页根，实测拖不进，才改到这里）。
fn modal_files(
    title: &'static str,
    width: f32,
    on_close: impl Fn() + Clone + 'static,
    body: impl IntoElement,
    footer: Vec<AnyElement>,
    ctl: Ctl,
) -> AnyElement {
    use std::sync::Arc;
    let hooks = crate::ui::FileDropHooks {
        on_files: Arc::new(move |uris| ctl.import_dropped(uris)),
        on_enter: Arc::new(move || ctl.update_import(|x| x.dragging = true)),
        on_leave: Arc::new(move || ctl.update_import(|x| x.dragging = false)),
    };
    crate::ui::dialog_shell_files(title, width, on_close, body, footer, hooks)
}

impl Ctl {
    fn import_busy_flag(self) -> bool {
        matches!(self.dlg.get(), Some(Dlg::Import(x)) if x.parsing)
    }
    fn import_dragging(self) -> bool {
        matches!(self.dlg.get(), Some(Dlg::Import(x)) if x.dragging)
    }
    fn importing_flag(self) -> bool {
        matches!(self.dlg.get(), Some(Dlg::Import(x)) if x.importing)
    }
    fn import_ready(self) -> bool {
        match self.dlg.get() {
            Some(Dlg::Import(x)) => x.rows.as_ref().is_some_and(|v| !v.is_empty()) && !x.importing,
            _ => false,
        }
    }
}

// ─────────────── 预算导出配置（旧 BudgetExportDialog；入口在旧版属预算编制页） ───────────────

/// 旧 BudgetExportDialog 的 460 宽参数弹窗：导出形式（明细/汇总）→ 汇总子选项
/// （细分年度 1~10、设置比例 / 比例留空平均分配）→ 单位（元 / 万元）。
///
/// 旧 React 版该弹窗只挂在预算编制页（BudgetingPage.tsx），经费页从无入口，
/// 故这里仅照抄弹窗本体，`dlg` 通道保留但不接线（见页面上方注释）。
#[allow(dead_code)]
fn export_dialog(ctl: Ctl, form: ExportForm) -> AnyElement {
    let state = signal(form);
    let body = view()
        .gap(px(14.0))
        .child(
            view()
                .gap(px(6.0))
                .child(section_label("导出形式："))
                .child(check_line(
                    move || state.get().export_detail,
                    "预算明细",
                    move |on| state.update(|f| f.export_detail = on),
                ))
                .child(check_line(
                    move || state.get().export_summary,
                    "预算汇总",
                    move |on| {
                        state.update(|f| {
                            f.export_summary = on;
                            if !on {
                                f.year_detail = false;
                            }
                        })
                    },
                ))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .gap(px(6.0))
                        .pl(px(18.0))
                        .child(check_line(
                            move || state.get().export_summary && state.get().year_detail,
                            "细分年度：",
                            move |on| {
                                state.update(|f| {
                                    if f.export_summary {
                                        f.year_detail = on;
                                    }
                                })
                            },
                        ))
                        .child(
                            view()
                                .w(px(56.0))
                                .child(field(
                                    move || state.get().year_count.to_string(),
                                    move |v| {
                                        let n = v.parse::<usize>().unwrap_or(1).clamp(1, 10);
                                        state.update(|f| {
                                            f.year_count = n;
                                            while f.proportions.len() < n {
                                                let i = f.proportions.len();
                                                f.proportions.push(if i == 1 { 40 } else { 30 });
                                            }
                                            f.proportions.truncate(n);
                                        })
                                    },
                                    "1",
                                    true,
                                    move || !(state.get().export_summary && state.get().year_detail),
                                )),
                        )
                        .child(sub_label_shown("年")),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .flex_wrap()
                        .gap(px(6.0))
                        .pl(px(42.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .child(radio(
                                    move || {
                                        state.get().export_summary
                                            && state.get().year_detail
                                            && state.get().set_proportion
                                    },
                                    move || {
                                        state.update(|f| {
                                            if f.export_summary && f.year_detail {
                                                f.set_proportion = true;
                                            }
                                        })
                                    },
                                ))
                                .child(sub_label_shown("设置比例：")),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .child(radio(
                                    move || !state.get().set_proportion,
                                    move || {
                                        state.update(|f| {
                                            if f.export_summary && f.year_detail {
                                                f.set_proportion = false;
                                            }
                                        })
                                    },
                                ))
                                .child(sub_label_shown("比例留空")),
                        )
                        .child(dynamic(move || {
                            let f = state.get();
                            let year_on = f.export_summary && f.year_detail;
                            f.proportions
                                .iter()
                                .enumerate()
                                .map(|(i, _p)| {
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            text(format!("第{}年", i + 1))
                                                .text_size(px(13.0))
                                                .text_color(move || theme().muted_foreground),
                                        )
                                        .child(
                                            view()
                                                .w(px(56.0))
                                                .child(field(
                                                    move || {
                                                        state
                                                            .get()
                                                            .proportions
                                                            .get(i)
                                                            .map(|v| v.to_string())
                                                            .unwrap_or_default()
                                                    },
                                                    move |v| {
                                                        let n = v
                                                            .parse::<u32>()
                                                            .unwrap_or(0)
                                                            .clamp(0, 100);
                                                        state.update(|f| {
                                                            if let Some(slot) =
                                                                f.proportions.get_mut(i)
                                                            {
                                                                *slot = n;
                                                            }
                                                        })
                                                    },
                                                    "0",
                                                    true,
                                                    move || {
                                                        !year_on || !state.get().set_proportion
                                                    },
                                                )),
                                        )
                                        .child(sub_label_shown("%"))
                                        .into_element()
                                })
                                .collect::<Vec<_>>()
                        })),
                ),
        )
        .child(
            view()
                .gap(px(6.0))
                .child(section_label("设置单位："))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(14.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .child(radio(
                                    move || !state.get().unit_wan,
                                    move || state.update(|f| f.unit_wan = false),
                                ))
                                .child(sub_label_shown("元")),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .child(radio(
                                    move || state.get().unit_wan,
                                    move || state.update(|f| f.unit_wan = true),
                                ))
                                .child(sub_label_shown("万元")),
                        ),
                ),
        );
    modal(
        "导出预算数据",
        460.0,
        move || ctl.dlg.set(None),
        body,
        footer_btns(vec![
            btn_str("取消", Kind::Normal, || false, {
                let ctl = ctl;
                move || ctl.dlg.set(None)
            })
            .into_element(),
            btn_str("导出", Kind::Primary, || false, move || {
                let f = state.get_untracked();
                run_budget_export(f);
            })
            .into_element(),
        ]),
    )
}

fn section_label(text_value: &'static str) -> AnyElement {
    text(text_value)
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || theme().foreground)
        .into_element()
}

fn sub_label_shown(text_value: &'static str) -> AnyElement {
    text(text_value)
        .text_size(px(13.0))
        .text_color(move || theme().foreground)
        .into_element()
}

fn check_line(
    checked: impl Fn() -> bool + Clone + 'static,
    label: &'static str,
    on_toggle: impl Fn(bool) + Clone + 'static,
) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .cursor_pointer()
        .on_press({
            let checked = checked.clone();
            let on_toggle = on_toggle.clone();
            move || on_toggle(!checked())
        })
        .child(check_box(checked, on_toggle))
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
        .into_element()
}

/// 旧 BudgetExportDialog 确认后走的 core 导出（万元/元换算、分年度分摊）。
#[allow(dead_code)]
fn run_budget_export(f: ExportForm) {
    if f.project_id <= 0 {
        state::report_error("请先选择项目");
        return;
    }
    let year_on = f.export_summary && f.year_detail;
    // core 明细/汇总按「元」记账，单位换算交给 BudgetExportConfig::unit_wan
    let data = BudgetExportData {
        project_name: f.project_name.clone(),
        total_amount: f.total_wan * 10000.0,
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
        export_detail: f.export_detail,
        export_summary: f.export_summary,
        year_detail: year_on,
        year_count: if year_on { f.year_count.max(1) } else { 1 },
        set_proportion: year_on && f.set_proportion,
        proportions: if year_on && f.set_proportion {
            f.proportions.clone()
        } else {
            Vec::new()
        },
        unit_wan: f.unit_wan,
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
