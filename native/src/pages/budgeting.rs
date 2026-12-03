//! 预算编制（Native Shell 复刻 React `src/pages/BudgetingPage.tsx` +
//! `src/components/BudgetExportDialog.tsx`，样式逐条抄 `fluent.css` 的
//! `.expense-mgmt/.expense-toolbar/.bt-*` 与 `:root` 色板）。
//!
//! 旧页功能面（本文件全覆盖）：
//! - 单棵大树同屏渲染**全部**预算计划：计划（一级）→ 预算类别（二级）→ 预算条目（三级）；
//! - 6 列：课题/预算名称 | 型号规格|简要内容 | 单价（元）| 数量 | 经费数额（元）| 备注；
//! - 单价×数量联动条目金额；类别金额 = Σ条目金额；计划合计 = Σ类别金额（旧 recalcPlan）；
//! - 工具栏按钮：添加预算 / 增加同级 / 增加子级（最多三级）/ 删除该级 / ─ / 保存数据 / 导出数据；
//! - 校验与提示逐字照抄（「最多只能添加三级预算项！」「预算类别项不可删除！」…）；
//! - 删除走自绘确认框（旧页不用 window.confirm，这里同样自绘 dialog）；
//! - 保存 = 整树一次事务 `save_budget_plans`；导出 = 10 标准类别顺序组装
//!   [`BudgetExportData`] + 导出配置 → core `excel::export_budget_data`；
//! - 持久化语义与旧页一致：删除/保存后**不重读库**（只改 UI + 让别的页失效重查）。
//!
//! NSH 约定（详见 native/NOTES-API.md）：
//! - 信号只在 `#[component]` 体内创建，`dynamic`/行闭包只读模型（重渲染会销毁区内信号）；
//! - 回调一律 `Fn`，句柄 [`Ctl`] 全字段 `Copy`；
//! - 表格用 CSS grid 行：表头与每个数据行按「同一 depth 的同一 px 轨道串」布局
//!   （`1fr`/`minmax()` 会按 track MAX 撑开，故轨道用 `on_layout` 实测宽现算）。

use nsh_base::{alert_dialog, button, dialog, input, theme};
use nsh_core::file_dialog::{FileFilter, SaveDialog};
use nsh_core::prelude::*;
use research_toolset_core::excel::{
    self, BudgetExportCategory, BudgetExportConfig, BudgetExportData, BudgetExportItem,
};
use research_toolset_core::services::budget_plan::{
    self, BudgetCategoryNode, BudgetCategorySave, BudgetPlanItemNode, BudgetPlanItemSave,
    BudgetPlanNode, BudgetPlanSave, BUDGET_CATEGORY_LABELS,
};

use crate::state;

// ─────────────────────────────────────────────────────────────────────────────
// 旧页常量（逐字照抄）
// ─────────────────────────────────────────────────────────────────────────────

/// 旧 `emptyPlan().name`。
const NEW_PLAN_NAME: &str = "请输入课题名称";
/// 旧 `emptyItem().name` / `emptyCategory("请输入该级预算名称")`。
const NEW_NODE_NAME: &str = "请输入该级预算名称";
/// 旧 `alert("最多只能添加三级预算项！")`。
const MAX_LEVEL_MSG: &str = "最多只能添加三级预算项！";
/// 旧 `alert("请选择要删除的预算项！")`。
const PICK_DELETE_MSG: &str = "请选择要删除的预算项！";
/// 旧 `alert("预算类别项不可删除！")`。
const CAT_UNDELETABLE_MSG: &str = "预算类别项不可删除！";
/// 旧 `alert("请先选择要导出的预算项目")`。
const PICK_EXPORT_MSG: &str = "请先选择要导出的预算项目";
/// 旧 `alert("预算数据保存成功！")`。
const SAVED_MSG: &str = "预算数据保存成功！";
/// 旧删除确认框正文 `<p>` 逐字。
const DELETE_BODY: &str = "确定要删除该预算项吗？此操作不可恢复！";

/// 6 列的 flex-grow（旧 `.bt-name{flex:3}` `.bt-spec{flex:2}` `.bt-num{flex:1}`
/// `.bt-num{flex:1}` `.bt-num{flex:1}` `.bt-note{flex:2}`）。
const GROWS: [f32; 6] = [3.0, 2.0, 1.0, 1.0, 1.0, 2.0];
/// 6 列的 min-width（旧 180 / 120 / 90 / 90 / 90 / 120）。
const MINS: [f32; 6] = [180.0, 120.0, 90.0, 90.0, 90.0, 120.0];
/// 旧 `.bt-row` 内联 `paddingLeft: 8 + indent * 26`。
const ROW_PAD: f32 = 8.0;
const INDENT: f32 = 26.0;
/// 旧 `.bt-cell{padding:4px 8px; min-height:30px}` + 行 1px 下边线。
const ROW_H: f32 = 31.0;
/// 选中行左侧 3px 竖条（旧 `box-shadow: inset 3px 0 0 var(--accent)` 的等价实现）。
const SEL_BAR: f32 = 3.0;

/// 旧 `--row-selected-bg`（浅色 #cfe3f5 / 深色 #1d3a55）。
fn row_selected() -> AdaptiveColor {
    AdaptiveColor::rgb(0xCFE3F5, 0x1D3A55)
}

// ─────────────────────────────────────────────────────────────────────────────
// 界面模型（对应旧 PlanNode / CategoryNode / ItemNode）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Plan,
    Category,
    Item,
}

/// 旧 `Selection`（pi/ci/ii 三级下标；usize::MAX = 该级不适用）。
#[derive(Clone, Copy, PartialEq)]
struct Sel {
    kind: Kind,
    pi: usize,
    ci: usize,
    ii: usize,
}

const NONE: usize = usize::MAX;

/// 旧 ItemNode：单价/数量存输入原文（旧页是受控 number 输入，0 显示空），
/// 金额是**独立字段**——只在单价/数量变化时按「单价×数量」重算（同旧 onPriceQty）。
#[derive(Clone, PartialEq)]
struct ItemNode {
    uid: u64,
    #[allow(dead_code)]
    id: i64,
    name: String,
    spec: String,
    price: String,
    qty: String,
    amount: f64,
    remarks: String,
}

#[derive(Clone, PartialEq)]
struct CategoryNode {
    uid: u64,
    label: String,
    remarks: String,
    expanded: bool,
    items: Vec<ItemNode>,
}

#[derive(Clone, PartialEq)]
struct PlanNode {
    uid: u64,
    #[allow(dead_code)]
    id: i64,
    name: String,
    remarks: String,
    expanded: bool,
    categories: Vec<CategoryNode>,
}

/// 扁平行（`each` 的行数据；uid 作键，pi/ci/ii 供增删）。
#[derive(Clone, PartialEq)]
struct Row {
    uid: u64,
    kind: Kind,
    depth: u32,
    pi: usize,
    ci: usize,
    ii: usize,
    name: String,
    spec: String,
    price: String,
    qty: String,
    amount: f64,
    remarks: String,
    expanded: bool,
    has_children: bool,
    selected: bool,
    /// 计划行有子级时名称加粗（旧 fontWeight: categories.length>0 ? 700 : 400）。
    bold: bool,
}

/// 可编辑的列。
#[derive(Clone, Copy)]
enum Col {
    Name,
    Spec,
    Price,
    Qty,
    Remarks,
}

// ─────────────────────────────────────────────────────────────────────────────
// 数值 / 文本工具
// ─────────────────────────────────────────────────────────────────────────────

/// 旧 `num(v)`：Number() 非有限值一律 0。
fn parse_num(text: &str) -> f64 {
    match text.trim().parse::<f64>() {
        Ok(v) if v.is_finite() => v,
        _ => 0.0,
    }
}

/// 旧 `String(num(v) || "")`：0 显示空，其余按 JS Number 的最短形态。
fn fmt_num(value: f64) -> String {
    if value == 0.0 {
        String::new()
    } else {
        format!("{value}")
    }
}

/// 同 `fmt_num`，但 0 显示 "0"（导出比例输入框照旧 `<input type=number value={p}>`）。
fn fmt_count(value: f64) -> String {
    format!("{value}")
}

/// 旧 `fmt2`（金额显示：两位小数，非有限值当 0）。
fn fmt2(value: f64) -> String {
    format!("{:.2}", if value.is_finite() { value } else { 0.0 })
}

/// 旧 `x.trim() ? x : null`。
fn blank(text: &str) -> Option<String> {
    (!text.trim().is_empty()).then(|| text.to_string())
}

/// 旧 `Math.round(num(quantity))`（保存时数量取整）。
fn qty_int(text: &str) -> i64 {
    parse_num(text).round() as i64
}

/// 类别金额 = Σ条目金额（旧 recalcPlan）。
fn cat_amount(cat: &CategoryNode) -> f64 {
    cat.items.iter().map(|it| it.amount).sum()
}

/// 计划合计 = Σ类别金额。
fn plan_total(plan: &PlanNode) -> f64 {
    plan.categories.iter().map(cat_amount).sum()
}

fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d_%H%M%S").to_string()
}

fn is_std_category(label: &str) -> bool {
    BUDGET_CATEGORY_LABELS.contains(&label)
}

// ─────────────────────────────────────────────────────────────────────────────
// core 树 ↔ 界面模型（旧 refresh() 的 DTO 转换）
// ─────────────────────────────────────────────────────────────────────────────

/// 非响应式 uid 发号（只作 each 的键；get_untracked 不建订阅）。
fn uid_of(counter: &Signal<u64>) -> u64 {
    let v = counter.get_untracked() + 1;
    counter.set(v);
    v
}

fn ui_item(node: BudgetPlanItemNode, counter: &Signal<u64>) -> ItemNode {
    ItemNode {
        uid: uid_of(counter),
        id: node.id,
        name: node.name,
        spec: node.specification,
        price: fmt_num(node.unit_price),
        qty: if node.quantity == 0 {
            String::new()
        } else {
            node.quantity.to_string()
        },
        amount: node.amount,
        remarks: node.remarks,
    }
}

fn ui_category(node: BudgetCategoryNode, counter: &Signal<u64>) -> CategoryNode {
    CategoryNode {
        uid: uid_of(counter),
        label: node.category,
        remarks: node.remarks,
        expanded: true,
        items: node.items.into_iter().map(|i| ui_item(i, counter)).collect(),
    }
}

fn ui_plan(node: BudgetPlanNode, counter: &Signal<u64>) -> PlanNode {
    PlanNode {
        uid: uid_of(counter),
        id: node.id,
        name: node.name,
        remarks: node.remarks,
        expanded: true,
        categories: node
            .categories
            .into_iter()
            .map(|c| ui_category(c, counter))
            .collect(),
    }
}

/// 旧 `emptyPlan()`：新计划自带 10 个标准类别。
fn new_plan(counter: &Signal<u64>) -> PlanNode {
    PlanNode {
        uid: uid_of(counter),
        id: 0,
        name: NEW_PLAN_NAME.to_string(),
        remarks: String::new(),
        expanded: true,
        categories: BUDGET_CATEGORY_LABELS
            .iter()
            .map(|label| new_category(*label, counter))
            .collect(),
    }
}

/// 旧 `emptyCategory(label)`。
fn new_category(label: &str, counter: &Signal<u64>) -> CategoryNode {
    CategoryNode {
        uid: uid_of(counter),
        label: label.to_string(),
        remarks: String::new(),
        expanded: true,
        items: Vec::new(),
    }
}

/// 旧 `emptyItem()`。
fn new_item(counter: &Signal<u64>) -> ItemNode {
    ItemNode {
        uid: uid_of(counter),
        id: 0,
        name: NEW_NODE_NAME.to_string(),
        spec: String::new(),
        price: String::new(),
        qty: String::new(),
        amount: 0.0,
        remarks: String::new(),
    }
}

/// 整树 → 保存载荷（旧 handleSave 的 payload；非标准类别照旧一并提交，
/// 由 core 按 label 识别、不认识的整类跳过）。
fn assemble(plans: &[PlanNode]) -> Vec<BudgetPlanSave> {
    plans
        .iter()
        .map(|p| BudgetPlanSave {
            name: p.name.clone(),
            total_amount: plan_total(p),
            remarks: blank(&p.remarks),
            categories: p
                .categories
                .iter()
                .map(|c| BudgetCategorySave {
                    category: c.label.clone(),
                    amount: cat_amount(c),
                    remarks: blank(&c.remarks),
                    items: c
                        .items
                        .iter()
                        .map(|it| BudgetPlanItemSave {
                            name: it.name.clone(),
                            specification: blank(&it.spec),
                            unit_price: parse_num(&it.price),
                            quantity: qty_int(&it.qty),
                            amount: it.amount,
                            remarks: blank(&it.remarks),
                        })
                        .collect(),
                })
                .collect(),
        })
        .collect()
}

/// 单个计划 → 导出用数据（旧 handleExportConfirm：固定 10 标准类别顺序，
/// 按 label 取节点，缺类金额 0 条目空）。
fn export_data(plan: &PlanNode) -> BudgetExportData {
    let categories = BUDGET_CATEGORY_LABELS
        .iter()
        .map(|label| {
            let node = plan.categories.iter().find(|c| c.label == *label);
            BudgetExportCategory {
                name: (*label).to_string(),
                amount: node.map(cat_amount).unwrap_or(0.0),
                remarks: node.map(|c| c.remarks.clone()).unwrap_or_default(),
                items: node
                    .map(|c| {
                        c.items
                            .iter()
                            .map(|it| BudgetExportItem {
                                name: it.name.clone(),
                                specification: it.spec.clone(),
                                unit_price: parse_num(&it.price),
                                quantity: parse_num(&it.qty),
                                amount: it.amount,
                                remarks: it.remarks.clone(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            }
        })
        .collect();
    BudgetExportData {
        project_name: plan.name.clone(),
        total_amount: plan_total(plan),
        categories,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 扁平化（旧 plans.map(...) 的三层展开渲染；折叠处跳过子树）
// ─────────────────────────────────────────────────────────────────────────────

/// 旧 `renderRow` 的 isSel 判据。
fn is_sel(sel: Option<Sel>, kind: Kind, pi: usize, ci: usize, ii: usize) -> bool {
    match sel {
        Some(s) => {
            s.kind == kind
                && s.pi == pi
                && (ci == NONE || s.ci == ci)
                && (ii == NONE || s.ii == ii)
        }
        None => false,
    }
}

fn push_row(
    rows: &mut Vec<Row>,
    uid: u64,
    kind: Kind,
    depth: u32,
    pi: usize,
    ci: usize,
    ii: usize,
    name: String,
    spec: String,
    price: String,
    qty: String,
    amount: f64,
    remarks: String,
    expanded: bool,
    has_children: bool,
    bold: bool,
    sel: Option<Sel>,
) {
    rows.push(Row {
        uid,
        kind,
        depth,
        pi,
        ci,
        ii,
        name,
        spec,
        price,
        qty,
        amount,
        remarks,
        expanded,
        has_children,
        selected: is_sel(sel, kind, pi, ci, ii),
        bold,
    });
}

/// 全部计划摊平成渲染行（同旧页：一棵树画完所有顶层计划）。
fn build_rows(plans: &[PlanNode], sel: Option<Sel>) -> Vec<Row> {
    let mut rows = Vec::new();
    for (pi, p) in plans.iter().enumerate() {
        push_row(
            &mut rows,
            p.uid,
            Kind::Plan,
            0,
            pi,
            NONE,
            NONE,
            p.name.clone(),
            String::new(),
            String::new(),
            String::new(),
            plan_total(p),
            p.remarks.clone(),
            p.expanded,
            !p.categories.is_empty(),
            !p.categories.is_empty(),
            sel,
        );
        if !p.expanded {
            continue;
        }
        for (ci, c) in p.categories.iter().enumerate() {
            push_row(
                &mut rows,
                c.uid,
                Kind::Category,
                1,
                pi,
                ci,
                NONE,
                c.label.clone(),
                String::new(),
                String::new(),
                String::new(),
                cat_amount(c),
                c.remarks.clone(),
                c.expanded,
                !c.items.is_empty(),
                false,
                sel,
            );
            if !c.expanded {
                continue;
            }
            for (ii, it) in c.items.iter().enumerate() {
                push_row(
                    &mut rows,
                    it.uid,
                    Kind::Item,
                    2,
                    pi,
                    ci,
                    ii,
                    it.name.clone(),
                    it.spec.clone(),
                    it.price.clone(),
                    it.qty.clone(),
                    it.amount,
                    it.remarks.clone(),
                    true,
                    false,
                    false,
                    sel,
                );
            }
        }
    }
    rows
}

// ─────────────────────────────────────────────────────────────────────────────
// 导出配置（对齐 BudgetExportDialog.tsx）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq)]
struct ExportCfg {
    detail: bool,
    summary: bool,
    year_detail: bool,
    year_count: usize,
    set_proportion: bool,
    proportions: Vec<String>,
    unit_wan: bool,
}

impl Default for ExportCfg {
    /// 旧 useState 初值：明细/汇总都不勾、细分年度不勾、年数 3、比例 [30,40,30]、单位元。
    fn default() -> Self {
        Self {
            detail: false,
            summary: false,
            year_detail: false,
            year_count: 3,
            set_proportion: false,
            proportions: vec!["30".to_string(), "40".to_string(), "30".to_string()],
            unit_wan: false,
        }
    }
}

impl ExportCfg {
    /// 旧 `yearOn = summaryOn && yearDetail`。
    fn year_on(&self) -> bool {
        self.summary && self.year_detail
    }

    /// 旧 `handleYearCount`：钳到 1~10，扩容补默认（第 2 年 40，其余 30），缩容截断。
    fn set_year_count(&mut self, count: usize) {
        let count = count.clamp(1, 10);
        if count > self.proportions.len() {
            for i in self.proportions.len()..count {
                self.proportions.push(if i == 1 { "40" } else { "30" }.to_string());
            }
        } else {
            self.proportions.truncate(count);
        }
        self.year_count = count;
    }

    /// 旧 confirm()：汇总未勾 → 其下子选项整体失效。
    fn to_core(&self) -> BudgetExportConfig {
        let year_on = self.year_on();
        let set_prop = year_on && self.set_proportion;
        let count = self.year_count.clamp(1, 10);
        BudgetExportConfig {
            export_detail: self.detail,
            export_summary: self.summary,
            year_detail: year_on,
            year_count: if year_on { count } else { 1 },
            set_proportion: set_prop,
            proportions: if set_prop {
                (0..count)
                    .map(|i| {
                        parse_num(self.proportions.get(i).map(String::as_str).unwrap_or(""))
                            .clamp(0.0, 100.0)
                            .round() as u32
                    })
                    .collect()
            } else {
                Vec::new()
            },
            unit_wan: self.unit_wan,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 交互句柄（全字段 Copy：闭包是 Fn，只能按值复制捕获）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Ctl {
    tree: Signal<Vec<PlanNode>>,
    sel: Signal<Option<Sel>>,
    loading: Signal<bool>,
    error: Signal<String>,
    confirm: Signal<Option<Sel>>,
    export_open: Signal<bool>,
    export_cfg: Signal<ExportCfg>,
    counter: Signal<u64>,
    table_w: Signal<f32>,
    version: Signal<u64>,
    /// 本次写库触发的 refresh 不再重读本页（旧页保存/删除后只改 UI，不 reload）。
    skip_version: Signal<Option<u64>>,
}

impl Ctl {
    /// 旧 `alert(...)` → NSH 原生提示窗（同壳另几页的写法）。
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

    /// 写库后让别的页失效重查，但本页保持编辑态（旧页语义）。
    fn touch_others(self) {
        self.skip_version.set(Some(self.version.get_untracked() + 1));
        state::refresh();
    }

    fn load(self) {
        self.loading.set(true);
        let counter = self.counter;
        let result = state::db().with(|conn| {
            let trees = budget_plan::list_budget_plans(conn).map_err(|e| e.to_string())?;
            Ok(trees.into_iter().map(|t| ui_plan(t, &counter)).collect::<Vec<_>>())
        });
        match result {
            Ok(plans) => {
                self.tree.set(plans);
                self.error.set(String::new());
            }
            Err(error) => {
                self.error.set(error);
                self.tree.set(Vec::new());
            }
        }
        self.sel.set(None);
        self.loading.set(false);
    }

    fn plans(&self) -> Vec<PlanNode> {
        self.tree.get_untracked()
    }

    // —— 单元格编辑（旧 patchItem / patchCategory / patchPlan） ——

    fn patch_row(self, row: ReadSignal<Row>, col: Col, value: String) {
        let r = row.get_untracked();
        self.tree.update(|plans| {
            let Some(plan) = plans.get_mut(r.pi) else { return };
            match r.kind {
                Kind::Plan => match col {
                    Col::Name => plan.name = value,
                    Col::Remarks => plan.remarks = value,
                    _ => {}
                },
                Kind::Category => {
                    let Some(cat) = plan.categories.get_mut(r.ci) else { return };
                    match col {
                        Col::Name => cat.label = value,
                        Col::Remarks => cat.remarks = value,
                        _ => {}
                    }
                }
                Kind::Item => {
                    let Some(item) = plan
                        .categories
                        .get_mut(r.ci)
                        .and_then(|c| c.items.get_mut(r.ii))
                    else {
                        return;
                    };
                    match col {
                        Col::Name => item.name = value,
                        Col::Spec => item.spec = value,
                        // 旧 onPriceQty：改单价/数量即 amount = price × qty
                        Col::Price => {
                            item.price = value;
                            item.amount = parse_num(&item.price) * parse_num(&item.qty);
                        }
                        Col::Qty => {
                            item.qty = value;
                            item.amount = parse_num(&item.price) * parse_num(&item.qty);
                        }
                        Col::Remarks => item.remarks = value,
                    }
                }
            }
        });
    }

    fn toggle_row(self, row: ReadSignal<Row>) {
        let r = row.get_untracked();
        self.tree.update(|plans| {
            let Some(plan) = plans.get_mut(r.pi) else { return };
            match r.kind {
                Kind::Plan => plan.expanded = !plan.expanded,
                Kind::Category => {
                    if let Some(cat) = plan.categories.get_mut(r.ci) {
                        cat.expanded = !cat.expanded;
                    }
                }
                Kind::Item => {}
            }
        });
    }

    fn select_row(self, row: ReadSignal<Row>) {
        let r = row.get_untracked();
        self.sel.set(Some(Sel {
            kind: r.kind,
            pi: r.pi,
            ci: r.ci,
            ii: r.ii,
        }));
    }

    fn selected(&self) -> Option<Sel> {
        self.sel.get_untracked()
    }

    // —— 工具栏动作 ——

    /// 旧 `addBudget`：追加一个自带 10 类别的空计划（不改选中）。
    fn add_budget(self) {
        let counter = self.counter;
        let fresh = new_plan(&counter);
        self.tree.update(|plans| plans.push(fresh));
    }

    /// 旧 `addSameLevel`：同级下插入到选中项**之后**（`splice(x + 1, 0, …)`）。
    fn add_same_level(self) {
        let Some(s) = self.selected() else { return };
        let counter = self.counter;
        self.tree.update(|plans| match s.kind {
            Kind::Plan => {
                let at = (s.pi + 1).min(plans.len());
                plans.insert(at, new_plan(&counter));
            }
            Kind::Category => {
                if let Some(plan) = plans.get_mut(s.pi) {
                    let at = (s.ci + 1).min(plan.categories.len());
                    plan.categories.insert(at, new_category(NEW_NODE_NAME, &counter));
                }
            }
            Kind::Item => {
                if let Some(cat) = plans
                    .get_mut(s.pi)
                    .and_then(|p| p.categories.get_mut(s.ci))
                {
                    let at = (s.ii + 1).min(cat.items.len());
                    cat.items.insert(at, new_item(&counter));
                }
            }
        });
    }

    /// 旧 `addSubLevel`：条目层提示「最多三级」；计划/类别往末尾追加子级并展开。
    fn add_sub_level(self) {
        let Some(s) = self.selected() else { return };
        if s.kind == Kind::Item {
            self.info(MAX_LEVEL_MSG);
            return;
        }
        let counter = self.counter;
        self.tree.update(|plans| match s.kind {
            Kind::Plan => {
                if let Some(plan) = plans.get_mut(s.pi) {
                    plan.categories.push(new_category(NEW_NODE_NAME, &counter));
                    plan.expanded = true;
                }
            }
            Kind::Category => {
                if let Some(cat) = plans
                    .get_mut(s.pi)
                    .and_then(|p| p.categories.get_mut(s.ci))
                {
                    cat.items.push(new_item(&counter));
                    cat.expanded = true;
                }
            }
            Kind::Item => {}
        });
    }

    /// 旧 `requestDelete`：未选中 / 标准类别 两条校验 → alert；否则弹确认框。
    fn request_delete(self) {
        let Some(s) = self.selected() else {
            self.info(PICK_DELETE_MSG);
            return;
        };
        if s.kind == Kind::Category {
            let label = self
                .plans()
                .get(s.pi)
                .and_then(|p| p.categories.get(s.ci))
                .map(|c| c.label.clone());
            if let Some(label) = label {
                if is_std_category(&label) {
                    self.info(CAT_UNDELETABLE_MSG);
                    return;
                }
            }
        }
        self.confirm.set(Some(s));
    }

    /// 旧 `executeDelete`：先入库，失败不摘 UI；成功才改 UI 并清空选中。
    fn execute_delete(self) {
        let Some(s) = self.confirm.get_untracked() else { return };
        self.confirm.set(None);
        let plans = self.plans();
        // 摘除前先取库内定位信息（计划名 / 类别 label / 条目名）
        let (plan_name, cat_label, item_name) = match s.kind {
            Kind::Plan => (plans.get(s.pi).map(|p| p.name.clone()), None, None),
            Kind::Category => (
                plans.get(s.pi).map(|p| p.name.clone()),
                plans
                    .get(s.pi)
                    .and_then(|p| p.categories.get(s.ci))
                    .map(|c| c.label.clone()),
                None,
            ),
            Kind::Item => (
                plans.get(s.pi).map(|p| p.name.clone()),
                plans
                    .get(s.pi)
                    .and_then(|p| p.categories.get(s.ci))
                    .map(|c| c.label.clone()),
                plans
                    .get(s.pi)
                    .and_then(|p| p.categories.get(s.ci))
                    .and_then(|c| c.items.get(s.ii))
                    .map(|i| i.name.clone()),
            ),
        };
        let Some(plan_name) = plan_name else { return };

        let result: Result<(), String> = match s.kind {
            // 顶层：删除整个计划（按 name，级联 items）
            Kind::Plan => state::db().with_mut(|conn| {
                budget_plan::delete_budget_plan(conn, &plan_name)
                    .map_err(|e| format!("删除预算计划失败: {e}"))
            }),
            // 条目：非标准类别行不入库，只删 UI（旧逻辑逐字）
            Kind::Item => match &cat_label {
                Some(label) if is_std_category(label) && item_name.is_some() => {
                    state::db().with(|conn| {
                        budget_plan::delete_budget_plan_item(
                            conn,
                            &plan_name,
                            label,
                            item_name.as_deref().unwrap_or_default(),
                        )
                        .map_err(|e| format!("删除预算条目失败: {e}"))
                    })
                }
                _ => Ok(()),
            },
            // 类别（仅自定义类别能走到这里）：UI-only
            Kind::Category => Ok(()),
        };
        if let Err(error) = result {
            self.error.set(error); // 旧页：入库失败 → setError + return
            return;
        }

        self.tree.update(|plans| match s.kind {
            Kind::Plan => {
                if s.pi < plans.len() {
                    plans.remove(s.pi);
                }
            }
            Kind::Category => {
                if let Some(plan) = plans.get_mut(s.pi) {
                    if s.ci < plan.categories.len() {
                        plan.categories.remove(s.ci);
                    }
                }
            }
            Kind::Item => {
                if let Some(cat) = plans
                    .get_mut(s.pi)
                    .and_then(|p| p.categories.get_mut(s.ci))
                {
                    if s.ii < cat.items.len() {
                        cat.items.remove(s.ii);
                    }
                }
            }
        });
        self.sel.set(None);
        self.touch_others();
    }

    /// 旧 `handleSave`：整树一次提交。
    fn save(self) {
        let payload = assemble(&self.plans());
        let result = state::db().with_mut(|conn| {
            budget_plan::save_budget_plans(conn, &payload)
                .map_err(|e| format!("保存预算编制失败: {e}"))
        });
        match result {
            Ok(()) => {
                self.error.set(String::new());
                self.touch_others();
                self.info(SAVED_MSG);
            }
            Err(error) => self.error.set(error),
        }
    }

    /// 旧 `requestExport`：未选中提示；选中任意层级都可导（取其所属顶层计划）。
    fn open_export(self) {
        if self.selected().is_none() {
            self.info(PICK_EXPORT_MSG);
            return;
        }
        self.export_cfg.set(ExportCfg::default());
        self.export_open.set(true);
    }

    /// 旧 `handleExportConfirm` + save() 落盘。
    fn run_export(self) {
        let Some(s) = self.selected() else {
            self.export_open.set(false);
            self.info(PICK_EXPORT_MSG);
            return;
        };
        let Some(plan) = self.plans().get(s.pi).cloned() else { return };
        let data = export_data(&plan);
        let config = self.export_cfg.get_untracked().to_core();
        let file_name = format!("预算数据_{}.xlsx", stamp());
        self.export_open.set(false);
        let ctl = self;
        spawn(async move {
            let picked = pick_save_path(
                SaveDialog::new()
                    .file_name(file_name)
                    .filter(FileFilter::new("Excel", ["xlsx"])),
            )
            .await;
            match picked {
                Ok(Some(path)) => match excel::export_budget_data(&path, &data, &config) {
                    Ok(()) => {
                        ctl.info(format!("导出成功：\n{}", path.display()));
                    }
                    Err(error) => ctl.info(format!("导出失败：{error}")),
                },
                Ok(None) => {} // 旧页：取消保存框 = 什么都不做
                Err(error) => ctl.info(format!("导出失败：{error}")),
            }
        });
    }

    /// 导出对话框里的比例输入（旧 handleProportion：`Math.min(100, Math.max(0, v || 0))`，
    /// 输入即刻钳到 0~100；非数字按 0）。允许保留小数中间态「12.」以免吞字。
    fn set_proportion(self, i: usize, value: &str) {
        self.export_cfg.update(|cfg| {
            if let Some(slot) = cfg.proportions.get_mut(i) {
                let t = value.trim();
                let keep_dot = t.ends_with('.') && !t[..t.len() - 1].trim().is_empty();
                *slot = if keep_dot {
                    t.to_string()
                } else {
                    fmt_count(parse_num(t).clamp(0.0, 100.0))
                };
            }
        });
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 皮层积木（样式抄 fluent.css；定高按钮一律 flex_row + items_center）
// ─────────────────────────────────────────────────────────────────────────────

/// 6 列 flex 轨道（按 grow 分配剩余宽度，撞 min-width 的列锁最小宽后重分配）。
fn flex_tracks(avail: f32) -> [f32; 6] {
    let mut sizes = MINS;
    let mut done = [false; 6];
    let mut rem = avail;
    let mut grow_sum: f32 = GROWS.iter().sum();
    loop {
        let mut clamped = false;
        if grow_sum > 0.0 {
            for i in 0..6 {
                if done[i] {
                    continue;
                }
                let want = rem * GROWS[i] / grow_sum;
                if want < MINS[i] {
                    sizes[i] = MINS[i];
                    done[i] = true;
                    rem -= MINS[i];
                    grow_sum -= GROWS[i];
                    clamped = true;
                }
            }
        }
        if !clamped {
            if grow_sum > 0.0 {
                for i in 0..6 {
                    if !done[i] {
                        sizes[i] = if grow_sum > 0.0 {
                            rem * GROWS[i] / grow_sum
                        } else {
                            MINS[i]
                        };
                    }
                }
            }
            break;
        }
        if rem <= 0.0 {
            for i in 0..6 {
                if !done[i] {
                    sizes[i] = MINS[i];
                }
            }
            break;
        }
    }
    sizes
}

/// grid 列模板：与旧页同——行的 `paddingLeft = 8 + depth*26` 先扣掉，
/// 剩下的宽度按 `.bt-*` 的 flex 比例分给 6 列；**表头与数据行按同一 depth
/// 共用同一串**（只写 px 轨道，不用 `1fr`/`minmax()`）。
fn cols_tpl(width: f32, depth: u32) -> SharedString {
    let pad = ROW_PAD + depth as f32 * INDENT;
    let min_sum: f32 = MINS.iter().sum();
    let avail = (width - pad).max(min_sum);
    let t = flex_tracks(avail);
    SharedString::from(format!(
        "{:.1}px {:.1}px {:.1}px {:.1}px {:.1}px {:.1}px",
        t[0], t[1], t[2], t[3], t[4], t[5]
    ))
}

/// 一个表格单元格（旧 `.bt-cell`：padding 4/8、min-height 30、flex 居中、溢出隐藏）。
fn cell(inner: Vec<AnyElement>, right: bool) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .when(right, |v| v.justify_end())
        .px(px(8.0))
        .py(px(2.0))
        .min_h(px(30.0))
        .min_w(px(0.0))
        .overflow_hidden()
        .child(inner)
        .into_element()
}

/// 空单元格（旧计划/类别行的 col1~col3 `<span />` / `""`）。
fn blank_cell() -> AnyElement {
    cell(vec![view().into_element()], false)
}

/// 表头一格（旧 `.bt-header .bt-cell`：12px/600 --text-secondary）。
fn head_cell(label: &'static str, right: bool) -> AnyElement {
    cell(
        vec![text(label)
            .text_size(px(12.0))
            .font_weight(FontWeight(600))
            .text_color(move || theme().muted_foreground)
            .into_element()],
        right,
    )
}

/// 树表头（旧 `.bt-row.bt-header`；sticky 由「表头在滚动区之外」等价实现）。
fn tree_header(ctl: Ctl) -> AnyElement {
    view()
        .grid()
        .grid_template_columns(move || cols_tpl(ctl.table_w.get(), 0))
        .items_center()
        .gap_0()
        .w_full()
        .flex_shrink_0()
        .h(px(ROW_H))
        .border_l(px(SEL_BAR))
        .border_l_color(move || theme().border.opacity(0.0))
        .pl(px(ROW_PAD - SEL_BAR))
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().muted)
        .child(vec![
            head_cell("课题/预算名称", false),
            head_cell("型号规格|简要内容", false),
            head_cell("单价（元）", true),
            head_cell("数量", true),
            head_cell("经费数额（元）", true),
            head_cell("备注", false),
        ])
        .into_element()
}

/// 展开/折叠箭头（旧 `.bt-expand`：20×20、▾/▸、hover 淡蓝底 + accent 字色）；
/// 无子级时是 `.bt-expand-spacer`（22×20 占位）。
fn expand_toggle(row: ReadSignal<Row>, ctl: Ctl) -> AnyElement {
    when(
        move || row.get().has_children,
        move || {
            button()
                .w(px(20.0))
                .h(px(20.0))
                .flex_shrink_0()
                .mr(px(2.0))
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .bg(move || theme().background.opacity(0.0))
                .hover(|s| s.bg(AdaptiveColor::rgb(0x1A73E8, 0x4CC2FF).opacity(0.10)))
                .active(|s| s.opacity(0.7))
                .on_press(move || ctl.toggle_row(row))
                .child(
                    text(move || if row.get().expanded { "▾" } else { "▸" })
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                )
                .into_element()
        },
    )
    .otherwise(move || {
        view()
            .w(px(22.0))
            .h(px(20.0))
            .flex_shrink_0()
            .mr(px(2.0))
            .into_element()
    })
    .into_element()
}

/// 单元格内输入框（旧 `.bt-input`：透明底无边框、hover 现边框、13px、撑满格）。
fn cell_input(
    row: ReadSignal<Row>,
    ctl: Ctl,
    col: Col,
    right: bool,
    bold: bool,
) -> AnyElement {
    let mut el = input()
        .value(move || cell_text(row.get(), col))
        .on_change(move |text: &str| {
            let owned = text.to_string();
            ctl.patch_row(row, col, owned);
        })
        .placeholder("")
        .flex_1()
        .min_w(px(0.0))
        .h(px(24.0))
        .px(px(6.0))
        .py(px(2.0))
        .text_size(px(13.0))
        .rounded(px(4.0))
        .border(px(1.0))
        .bg(move || theme().background.opacity(0.0))
        .text_color(move || theme().foreground)
        .border_color(move || theme().border.opacity(0.0))
        .hover(|s| {
            s.bg(move || theme().card)
                .border_color(move || theme().border)
        });
    if right {
        el = el.text_right().tabular_nums();
    }
    if bold {
        el = el.font_weight(FontWeight(700));
    }
    el.into_element()
}

fn cell_text(row: Row, col: Col) -> String {
    match col {
        Col::Name => row.name,
        Col::Spec => row.spec,
        Col::Price => row.price,
        Col::Qty => row.qty,
        Col::Remarks => row.remarks,
    }
}

/// 金额只读格（旧 `.bt-amount-read`：12px --text、右对齐、tabular）。
fn amount_cell(row: ReadSignal<Row>) -> AnyElement {
    cell(
        vec![text(move || fmt2(row.get().amount))
            .text_size(px(12.0))
            .tabular_nums()
            .text_color(move || theme().foreground)
            .into_element()],
        true,
    )
}

/// 一行（旧 `.bt-row`：hover --hover、选中 --row-selected-bg + 左 3px accent 条、
/// 行间 1px --border 分隔；点击整行 = 选中）。
fn tree_row(row: ReadSignal<Row>, ctl: Ctl) -> AnyElement {
    let r = row.get_untracked();
    let depth = r.depth;
    let kind = r.kind;
    let bold = r.bold;
    view()
        .grid()
        .grid_template_columns(move || cols_tpl(ctl.table_w.get(), depth))
        .items_center()
        .gap_0()
        .w_full()
        .flex_shrink_0()
        .h(px(ROW_H))
        .border_l(px(SEL_BAR))
        .border_l_color(move || {
            if row.get().selected {
                theme().primary
            } else {
                theme().border.opacity(0.0)
            }
        })
        .pl(px(ROW_PAD - SEL_BAR + depth as f32 * INDENT))
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .bg(move || {
            if row.get().selected {
                row_selected()
            } else {
                theme().card
            }
        })
        .hover(|s| {
            s.bg(move || {
                if row.get().selected {
                    row_selected()
                } else {
                    theme().accent
                }
            })
        })
        .cursor_pointer()
        .on_press(move || ctl.select_row(row))
        .child(vec![
            // col0：箭头/占位 + 名称输入（计划行按有无子级加粗）
            cell(vec![expand_toggle(row, ctl), cell_input(row, ctl, Col::Name, false, bold)], false),
            // col1：型号规格（仅条目可编）
            if kind == Kind::Item {
                cell_input(row, ctl, Col::Spec, false, false)
            } else {
                blank_cell()
            },
            // col2 / col3：单价、数量（仅条目可编，右对齐）
            if kind == Kind::Item {
                cell(vec![cell_input(row, ctl, Col::Price, true, false)], true)
            } else {
                blank_cell()
            },
            if kind == Kind::Item {
                cell(vec![cell_input(row, ctl, Col::Qty, true, false)], true)
            } else {
                blank_cell()
            },
            // col4：经费数额（三级都是只读合计）
            amount_cell(row),
            // col5：备注（三级都可编）
            cell(vec![cell_input(row, ctl, Col::Remarks, false, false)], false),
        ])
        .into_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    /// 旧 `button`（--surface 底 + --border 描边）
    Normal,
    /// 旧 `.primary-btn`（--accent 底白字）
    Primary,
    /// 旧 `.danger-btn`（#d13438 底白字）
    Danger,
}

/// 工具栏按钮（旧 `button{padding:6px 14px;border-radius:4px;font-size:12px}`）。
fn btn(
    label: &'static str,
    tone: Tone,
    disabled: impl Fn() -> bool + Clone + 'static,
    on: impl Fn() + 'static,
) -> AnyElement {
    button()
        .h(px(30.0))
        .px(px(14.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .disabled({
            let disabled = disabled.clone();
            move || disabled()
        })
        .opacity(move || if disabled() { 0.5_f32 } else { 1.0_f32 })
        .cursor_pointer()
        .bg(move || match tone {
            Tone::Primary => theme().primary,
            Tone::Danger => AdaptiveColor::rgb(0xD13438, 0xD13438),
            Tone::Normal => theme().card,
        })
        .border(px(1.0))
        .border_color(move || match tone {
            Tone::Primary => theme().primary,
            Tone::Danger => AdaptiveColor::rgb(0xD13438, 0xD13438),
            Tone::Normal => theme().border,
        })
        .hover(|s| {
            s.bg(move || match tone {
                Tone::Primary => AdaptiveColor::rgb(0x005A9E, 0x2A7FB5),
                Tone::Danger => AdaptiveColor::rgb(0xA4262C, 0xA4262C),
                Tone::Normal => theme().accent,
            })
        })
        .active(|s| s.opacity(0.85))
        .on_press(move || on())
        .child(
            text(label)
                .text_size(px(12.0))
                .text_color(move || match tone {
                    Tone::Primary | Tone::Danger => AdaptiveColor::rgb(0xFFFFFF, 0xFFFFFF),
                    Tone::Normal => theme().foreground,
                }),
        )
        .into_element()
}

/// 旧 `.bt-btn-sep`（1×20 竖线，左右 2px）。
fn btn_sep() -> AnyElement {
    view()
        .w(px(1.0))
        .h(px(20.0))
        .flex_shrink_0()
        .mx(px(2.0))
        .bg(move || theme().border)
        .into_element()
}

/// 工具栏（旧 `.expense-toolbar`：标题 margin-right:auto → 按钮组靠右）。
fn toolbar(ctl: Ctl) -> AnyElement {
    let no_sel = {
        move || ctl.sel.get().is_none()
    };
    view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap_2()
        .flex_shrink_0()
        .child(
            text("预算编制")
                .text_size(px(16.0))
                .font_weight(FontWeight(600))
                .flex_shrink_0(),
        )
        .child(view().flex_1().min_w(px(0.0)))
        .child(
            view()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap_2()
                .flex_shrink_0()
                .child(btn("添加预算", Tone::Primary, || false, move || {
                    ctl.add_budget()
                }))
                .child(btn("增加同级", Tone::Normal, {
                    let no_sel = no_sel.clone();
                    move || no_sel()
                }, move || ctl.add_same_level()))
                .child(btn("增加子级", Tone::Normal, {
                    let no_sel = no_sel.clone();
                    move || no_sel()
                }, move || ctl.add_sub_level()))
                .child(btn("删除该级", Tone::Danger, {
                    let no_sel = no_sel.clone();
                    move || no_sel()
                }, move || ctl.request_delete()))
                .child(btn_sep())
                .child(btn("保存数据", Tone::Primary, || false, move || {
                    ctl.save()
                }))
                .child(btn("导出数据", Tone::Primary, || false, move || {
                    ctl.open_export()
                })),
        )
        .into_element()
}

/// 旧 `.placeholder-card`（错误红字用内联 #c62828）。
fn placeholder_card(msg: impl Into<SharedString>, red: bool) -> AnyElement {
    let msg = msg.into();
    view()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .rounded(px(8.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            text(msg)
                .text_size(px(12.0))
                .text_color(move || {
                    if red {
                        AdaptiveColor::rgb(0xC62828, 0xC62828)
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
        .into_element()
}

/// 旧 `.bt-empty`（padding 20 居中提示）。
fn empty_hint() -> AnyElement {
    view()
        .items_center()
        .justify_center()
        .p(px(20.0))
        .child(
            text("暂无预算计划，点击「添加预算」创建")
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

// ─────────────────────── 弹窗外壳（旧 .dialog-overlay / .dialog-container） ───────────────────────

/// 旧 `.dialog-container`：头（16px/600 + ×）/ 体（padding 20）/ 足（右贴按钮组）。
///
/// ⚠️ 体用 `.flex_auto()`（`flex:1 1 auto`）而非 `.flex_1()`（`flex:1 1 0`）——卡片只有
/// `max_h` 没有确定高度，basis=0 会让体算成 0 高、表单被夹掉。详见 `fund.rs::modal` 注释。
fn modal(
    title: &'static str,
    width: f32,
    on_close: impl Fn() + Clone + 'static,
    body: impl IntoElement,
    footer: Vec<AnyElement>,
) -> AnyElement {
    let close_cancel = on_close.clone();
    let close_backdrop = on_close.clone();
    dialog()
        .animation(ModalAnimation::Fade)
        .on_cancel(move || close_cancel())
        .flex_row()
        .items_center()
        .justify_center()
        .child(
            view()
                .absolute()
                .inset(px(0.0))
                .bg(rgba(0x0000_0066))
                .on_press(move || close_backdrop()),
        )
        .child(
            view()
                .w(px(width))
                .max_w(percentage(0.9))
                .max_h(percentage(0.9))
                .flex_col()
                .rounded(px(8.0))
                .bg(move || theme().card)
                .text_color(move || theme().card_foreground)
                .overflow_hidden()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .pl(px(20.0))
                        .pr(px(20.0))
                        .py(px(16.0))
                        .flex_shrink_0()
                        .border_b(px(1.0))
                        .border_color(move || theme().border)
                        .child(
                            text(title)
                                .text_size(px(16.0))
                                .font_weight(FontWeight(600)),
                        )
                        .child(close_button({
                            let on_close = on_close.clone();
                            move || on_close()
                        })),
                )
                .child(
                    scroll()
                        .flex_auto()
                        .min_h(px(0.0))
                        .p(px(20.0))
                        .child(view().gap(px(14.0)).child(body)),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .pl(px(20.0))
                        .pr(px(20.0))
                        .py(px(12.0))
                        .flex_shrink_0()
                        .border_t(px(1.0))
                        .border_color(move || theme().border)
                        .child(footer),
                ),
        )
        .into_element()
}

/// 旧 `.close-btn`（透明底 × 号）。
fn close_button(on_close: impl Fn() + 'static) -> AnyElement {
    view()
        .w(px(24.0))
        .h(px(24.0))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .cursor_pointer()
        .hover(|s| s.bg(move || theme().accent))
        .on_press(move || on_close())
        .child(
            text("×")
                .text_size(px(18.0))
                .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

/// 旧删除确认框（width 400；取消 / 确认删除）。
fn delete_dialog(ctl: Ctl) -> AnyElement {
    modal(
        "确认删除",
        400.0,
        move || ctl.confirm.set(None),
        text(DELETE_BODY)
            .text_size(px(13.0))
            .text_color(move || theme().foreground)
            .into_element(),
        vec![
            btn("取消", Tone::Normal, || false, move || {
                ctl.confirm.set(None);
            }),
            btn("确认删除", Tone::Primary, || false, move || {
                ctl.execute_delete();
            }),
        ],
    )
}

// ─────────────────────────── 导出配置对话框 ───────────────────────────

/// 旧 `.export-section-label`（13px/600 --text）。
fn section_label(label: &'static str) -> AnyElement {
    text(label)
        .text_size(px(13.0))
        .font_weight(FontWeight(600))
        .flex_shrink_0()
        .text_color(move || theme().foreground)
        .into_element()
}

/// 旧 `.export-check`（inline-flex gap 5 + 16px 原生勾选框；未使能时变灰不可点）。
fn check_line(
    label: &'static str,
    checked: impl Fn() -> bool + Clone + 'static,
    enabled: impl Fn() -> bool + Clone + 'static,
    on: impl Fn() + 'static,
) -> AnyElement {
    button()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .pr(px(14.0))
        .py(px(2.0))
        .flex_shrink_0()
        .disabled({
            let enabled = enabled.clone();
            move || !enabled()
        })
        .opacity({
            let enabled = enabled.clone();
            move || if enabled() { 1.0_f32 } else { 0.55_f32 }
        })
        .cursor_pointer()
        .on_press(move || {
            if enabled() {
                on();
            }
        })
        .child(
            view()
                .w(px(16.0))
                .h(px(16.0))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(3.0))
                .border(px(1.0))
                .border_color(move || theme().border)
                .bg({
                    let checked = checked.clone();
                    move || {
                        if checked() {
                            theme().primary
                        } else {
                            theme().card
                        }
                    }
                })
                .child(
                    text(move || if checked() { "✓" } else { "" })
                        .text_size(px(11.0))
                        .text_color(move || theme().primary_foreground),
                )
                .into_element(),
        )
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
        .into_element()
}

/// 旧 `.export-check`（radio 形状；同样支持禁用态）。
fn radio_line(
    label: &'static str,
    on: impl Fn() -> bool + Clone + 'static,
    enabled: impl Fn() -> bool + Clone + 'static,
    pick: impl Fn() + 'static,
) -> AnyElement {
    button()
        .flex_row()
        .items_center()
        .gap(px(5.0))
        .pr(px(14.0))
        .py(px(2.0))
        .flex_shrink_0()
        .disabled({
            let enabled = enabled.clone();
            move || !enabled()
        })
        .opacity({
            let enabled = enabled.clone();
            move || if enabled() { 1.0_f32 } else { 0.55_f32 }
        })
        .cursor_pointer()
        .on_press(move || {
            if enabled() {
                pick();
            }
        })
        .child(
            view()
                .w(px(16.0))
                .h(px(16.0))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(999.0))
                .border(px(1.0))
                .border_color({
                    let on = on.clone();
                    move || {
                        if on() {
                            theme().primary
                        } else {
                            theme().input
                        }
                    }
                })
                .bg(move || theme().card)
                .child(
                    dynamic({
                        let on = on.clone();
                        move || {
                            if on() {
                                Some(
                                    view()
                                        .w(px(8.0))
                                        .h(px(8.0))
                                        .rounded(px(999.0))
                                        .bg(move || theme().primary)
                                        .into_element(),
                                )
                            } else {
                                None
                            }
                        }
                    }),
                )
                .into_element(),
        )
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
        .into_element()
}

/// 旧 `.export-spin`（56px 宽、右对齐、13px；禁用时 --hover 底 + 次要字色）。
fn spin(
    value: impl Fn() -> String + Clone + 'static,
    enabled: impl Fn() -> bool + Clone + 'static,
    on_change: impl Fn(String) + 'static,
) -> AnyElement {
    input()
        .value(move || value())
        .on_change(move |text: &str| {
            let owned = text.to_string();
            on_change(owned);
        })
        .readonly({
            let enabled = enabled.clone();
            move || !enabled()
        })
        .w(px(56.0))
        .flex_shrink_0()
        .h(px(26.0))
        .px(px(6.0))
        .text_size(px(13.0))
        .text_right()
        .tabular_nums()
        .rounded(px(4.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg({
            let enabled = enabled.clone();
            move || {
                if enabled() {
                    theme().card
                } else {
                    theme().muted
                }
            }
        })
        .text_color(move || {
            if enabled() {
                theme().foreground
            } else {
                theme().muted_foreground
            }
        })
        .into_element()
}

/// 1~10 的年数输入（旧 type=number min=1 max=10）。
fn year_input(cfg: Signal<ExportCfg>) -> AnyElement {
    spin(
        {
            let cfg = cfg;
            move || cfg.get().year_count.to_string()
        },
        {
            let cfg = cfg;
            move || cfg.get().year_on()
        },
        move |text| {
            let parsed: usize = text.trim().parse::<f64>().map(|v| v.round() as usize).unwrap_or(0);
            cfg.update(|c| c.set_year_count(parsed));
        },
    )
}

/// 导出预算对话框（照 BudgetExportDialog.tsx：460 宽、点遮罩即关）。
fn export_dialog(ctl: Ctl) -> AnyElement {
    let cfg = ctl.export_cfg;
    let summary_on = {
        let cfg = cfg;
        move || cfg.get().summary
    };
    let year_on = {
        let cfg = cfg;
        move || cfg.get().year_on()
    };
    let prop_on = {
        let cfg = cfg;
        move || {
            let c = cfg.get();
            c.year_on() && c.set_proportion
        }
    };
    let set_prop = {
        let cfg = cfg;
        move || cfg.get().set_proportion
    };
    let unit_wan = {
        let cfg = cfg;
        move || cfg.get().unit_wan
    };

    // 「第 N 年 x%」列表：条数随 year_count 变化，用 when 控显隐
    // （不用 dynamic 重建整块，避免输入焦点丢失）。
    let mut prop_rows: Vec<AnyElement> = Vec::new();
    for i in 0..10usize {
        prop_rows.push(
            when(
                move || cfg.get().year_count > i,
                move || {
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            text(format!("第{}年", i + 1))
                                .text_size(px(13.0))
                                .text_color(move || theme().muted_foreground)
                                .flex_shrink_0(),
                        )
                        .child(spin(
                            {
                                let cfg = cfg;
                                move || {
                                    cfg.get()
                                        .proportions
                                        .get(i)
                                        .cloned()
                                        .unwrap_or_else(|| "0".to_string())
                                }
                            },
                            {
                                let cfg = cfg;
                                move || {
                                    let c = cfg.get();
                                    c.year_on() && c.set_proportion
                                }
                            },
                            move |text| ctl.set_proportion(i, &text),
                        ))
                        .child(
                            text("%")
                                .text_size(px(13.0))
                                .text_color(move || theme().muted_foreground)
                                .flex_shrink_0(),
                        )
                        .into_element()
                },
            )
            .otherwise(move || view().into_element())
            .into_element(),
        );
    }

    let body = view()
        .flex_col()
        .gap(px(14.0))
        // —— 导出形式 ——
        .child(section_label("导出形式："))
        .child(
            view().flex_row().items_center().flex_wrap().gap_2().child(vec![
                check_line(
                    "预算明细",
                    {
                        let cfg = cfg;
                        move || cfg.get().detail
                    },
                    || true,
                    move || cfg.update(|c| c.detail = !c.detail),
                ),
                check_line(
                    "预算汇总",
                    {
                        let cfg = cfg;
                        move || cfg.get().summary
                    },
                    || true,
                    // 旧：取消勾选汇总 → 细分年度同时取消
                    move || {
                        cfg.update(|c| {
                            c.summary = !c.summary;
                            if !c.summary {
                                c.year_detail = false;
                            }
                        })
                    },
                ),
            ]),
        )
        .child(
            view()
                .flex_col()
                .ml(px(18.0))
                .gap(px(6.0))
                .child(
                    view().flex_row().items_center().flex_wrap().gap(px(6.0)).child(vec![
                        check_line(
                            "细分年度：",
                            {
                                let cfg = cfg;
                                move || cfg.get().year_on()
                            },
                            summary_on.clone(),
                            move || cfg.update(|c| c.year_detail = !c.year_detail),
                        ),
                        year_input(cfg),
                        text("年")
                            .text_size(px(13.0))
                            .flex_shrink_0()
                            .text_color(move || theme().foreground)
                            .into_element(),
                    ]),
                )
                .child(
                    view()
                        .flex_col()
                        .ml(px(24.0))
                        .gap(px(6.0))
                        .child(
                            view().flex_row().items_center().flex_wrap().gap(px(6.0)).child(vec![
                                radio_line(
                                    "设置比例：",
                                    prop_on.clone(),
                                    year_on.clone(),
                                    move || cfg.update(|c| c.set_proportion = true),
                                ),
                                radio_line(
                                    "比例留空",
                                    {
                                        let set_prop = set_prop.clone();
                                        move || !set_prop()
                                    },
                                    year_on.clone(),
                                    move || cfg.update(|c| c.set_proportion = false),
                                ),
                            ]),
                        )
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .gap(px(8.0))
                                .mt(px(6.0))
                                .child(prop_rows),
                        ),
                ),
        )
        // —— 设置单位 ——
        .child(section_label("设置单位："))
        .child(
            view().flex_row().items_center().gap(px(14.0)).child(vec![
                radio_line(
                    "元",
                    {
                        let unit_wan = unit_wan.clone();
                        move || !unit_wan()
                    },
                    || true,
                    move || cfg.update(|c| c.unit_wan = false),
                ),
                radio_line("万元", unit_wan.clone(), || true, move || {
                    cfg.update(|c| c.unit_wan = true);
                }),
            ]),
        );

    modal(
        "导出预算数据",
        460.0,
        move || ctl.export_open.set(false),
        body,
        vec![
            btn("取消", Tone::Normal, || false, move || {
                ctl.export_open.set(false);
            }),
            btn("导出", Tone::Primary, || false, move || ctl.run_export()),
        ],
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// 页面
// ─────────────────────────────────────────────────────────────────────────────

#[component]
pub fn Page() -> impl IntoElement {
    let tree = signal(Vec::<PlanNode>::new());
    let sel = signal(None::<Sel>);
    let loading = signal(true);
    let error = signal(String::new());
    let confirm = signal(None::<Sel>);
    let export_open = signal(false);
    let export_cfg = signal(ExportCfg::default());
    let counter = signal(0_u64);
    let table_w = signal(0_f32);
    let skip_version = signal(None::<u64>);

    let ctl = Ctl {
        tree,
        sel,
        loading,
        error,
        confirm,
        export_open,
        export_cfg,
        counter,
        table_w,
        version: state::ctx().version,
        skip_version,
    };

    // 旧 useEffect(refresh, [])：首挂载读库；此后只有别的页写了库才重读
    // （本页保存/删除后不 reload，保持编辑态）。
    effect(move || {
        let version = state::touch();
        if skip_version.get_untracked() == Some(version) {
            return;
        }
        ctl.load();
    });

    view()
        .flex_1()
        .min_h(px(0.0))
        .overflow_hidden()
        .gap(px(12.0))
        .child(toolbar(ctl))
        // 旧 `{error && <placeholder-card> 操作失败：…}`
        .child(dynamic(move || match ctl.error.get() {
            e if e.is_empty() => vec![],
            e => vec![placeholder_card(format!("操作失败：{e}"), true)],
        }))
        // 旧 `{loading ? <placeholder-card> : <div class="bt-tree">…}`
        .child(
            when(move || ctl.loading.get(), move || {
                placeholder_card("正在加载预算数据…", false).into_element()
            })
            .otherwise(move || tree_frame(ctl))
            .into_element(),
        )
        .child(when(move || ctl.confirm.get().is_some(), move || {
            delete_dialog(ctl).into_element()
        }))
        .child(when(move || ctl.export_open.get(), move || {
            export_dialog(ctl).into_element()
        }))
        .into_element()
}

/// 旧 `.bt-tree`：1px 边框圆角容器，内部滚动，表头常驻顶部（sticky 等价）。
fn tree_frame(ctl: Ctl) -> AnyElement {
    view()
        .flex_1()
        .min_h(px(0.0))
        .rounded(px(8.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .overflow_hidden()
        .child(tree_header(ctl))
        .child(
            // 旧 `.bt-empty`（plans.length===0）
            when(move || ctl.tree.get().is_empty(), move || empty_hint())
                .otherwise(move || {
                    scroll().flex_1().min_h(px(0.0)).child(
                        each(
                            move || build_rows(&ctl.tree.get(), ctl.sel.get()),
                            |row| row.uid,
                            move |row, _index| tree_row(row, ctl).into_element(),
                        ),
                    )
                })
                .into_element(),
        )
        .on_layout({
            move |b: &Bounds<Points>| {
                // 减掉左右 1px 边框，和旧页 flex 可用宽一致
                let w = (b.size.width.0 - 2.0).round();
                if ctl.table_w.get_untracked() != w {
                    ctl.table_w.set(w);
                }
            }
        })
        .into_element()
}
