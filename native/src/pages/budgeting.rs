//! 预算编制：多计划并存 + 三级可编辑预算树（计划 → 10 类别占位节点 → 条目叶子）。
//!
//! 对齐 `src/pages/BudgetingPage.tsx` 的功能面：
//! - 6 列树表（课题/预算名称 | 型号规格|简要内容 | 单价 | 数量 | 经费数额 | 备注）；
//! - 行内可编辑，单价×数量实时联动金额，类别小计 / 计划合计由模型递归算出（不落字段）；
//! - 多计划并存：顶部计划条切换 + 新增/删除计划；
//! - 保存：整树组装 [`BudgetPlanSave`] → `save_budget_plans`（core 内单事务）→ `state::refresh()`；
//! - 导出：与 React 页同一通道 —— 界面侧组装 [`BudgetExportData`] + 导出配置，
//!   走 core `excel::export_budget_data`，保存路径用 `pick_save_path`。
//!
//! 数据协议照壳约定：渲染期读数据一律 `computed` + `state::touch()` 订阅版本；
//! 写库后 `state::refresh()`，失败 `state::report_error()`（根组件横幅）。
//! 交互句柄 [`Ctl`] 全字段 `Copy`，闭包按值复制捕获（NSH 的闭包是 `Fn`，不能搬走捕获）。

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
// 界面模型（金额不落字段，一律由单价/数量文本递归算出）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Plan,
    Category,
    Item,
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

#[derive(Clone, PartialEq)]
enum Patch {
    Name(String),
    Spec(String),
    Price(String),
    Qty(String),
    Remarks(String),
    /// 展开/折叠。
    Toggle,
}

#[derive(Clone, PartialEq)]
struct ItemNode {
    uid: u64,
    /// 库内 id；0 = 尚未入库的新行。
    id: i64,
    name: String,
    spec: String,
    /// 单价原文（用户输入的文本；金额取解析后的乘积）。
    price: String,
    qty: String,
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

/// 扁平化后的一棵树行（`each` 的行数据；键 = uid）。
#[derive(Clone, PartialEq)]
struct Row {
    uid: u64,
    kind: Kind,
    depth: u32,
    name: String,
    spec: String,
    price: String,
    qty: String,
    amount: f64,
    remarks: String,
    expanded: bool,
    has_children: bool,
    selected: bool,
}

/// 一次渲染所需的全部快照。
#[derive(Clone, PartialEq)]
struct Snap {
    loading: bool,
    dirty: bool,
    rows: Vec<Row>,
    chips: Vec<(u64, String)>,
    active: Option<u64>,
    sel: Option<u64>,
    sel_kind: Option<Kind>,
    total: f64,
}

// ─────────────────────────────────────────────────────────────────────────────
// 数值/文本工具
// ─────────────────────────────────────────────────────────────────────────────

fn parse_num(text: &str) -> f64 {
    text.trim().replace(',', "").parse::<f64>().unwrap_or(0.0)
}

/// 数字 → 输入框文本（0 显示为空，对齐 React 页的空单元格观感）。
fn fmt_num(value: f64) -> String {
    if value == 0.0 {
        String::new()
    } else {
        format!("{value}")
    }
}

fn fmt2(value: f64) -> String {
    format!("{:.2}", if value.is_finite() { value } else { 0.0 })
}

fn blank(text: &str) -> Option<String> {
    if text.trim().is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

fn item_amount(item: &ItemNode) -> f64 {
    parse_num(&item.price) * parse_num(&item.qty)
}

fn category_amount(cat: &CategoryNode) -> f64 {
    cat.items.iter().map(item_amount).sum()
}

fn plan_total(plan: &PlanNode) -> f64 {
    plan.categories.iter().map(category_amount).sum()
}

fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d_%H%M%S").to_string()
}

// ─────────────────────────────────────────────────────────────────────────────
// core 树 ↔ 界面模型
// ─────────────────────────────────────────────────────────────────────────────

/// 非响应式的 uid 计数器（只生成 key，不参与渲染）：信号写入不通知任何订阅者。
fn uid_of(counter: &Signal<u64>) -> u64 {
    let value = counter.get_untracked() + 1;
    counter.set(value);
    value
}

fn load_plans(counter: &Signal<u64>) -> Result<Vec<PlanNode>, String> {
    state::db().with(|conn| {
        let trees = budget_plan::list_budget_plans(conn).map_err(|e| e.to_string())?;
        Ok(trees.into_iter().map(|t| ui_plan(t, counter)).collect::<Vec<_>>())
    })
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

fn ui_category(node: BudgetCategoryNode, counter: &Signal<u64>) -> CategoryNode {
    CategoryNode {
        uid: uid_of(counter),
        label: node.category,
        remarks: node.remarks,
        expanded: true,
        items: node.items.into_iter().map(|i| ui_item(i, counter)).collect(),
    }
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
        remarks: node.remarks,
    }
}

fn new_plan(counter: &Signal<u64>) -> PlanNode {
    PlanNode {
        uid: uid_of(counter),
        id: 0,
        name: "未命名课题".to_string(),
        remarks: String::new(),
        expanded: true,
        categories: BUDGET_CATEGORY_LABELS
            .iter()
            .map(|label| CategoryNode {
                uid: uid_of(counter),
                label: (*label).to_string(),
                remarks: String::new(),
                expanded: true,
                items: Vec::new(),
            })
            .collect(),
    }
}

fn new_item(counter: &Signal<u64>) -> ItemNode {
    ItemNode {
        uid: uid_of(counter),
        id: 0,
        name: String::new(),
        spec: String::new(),
        price: String::new(),
        qty: String::new(),
        remarks: String::new(),
    }
}

/// 整树 → 保存载荷（合计在此递归算出；空文本字段转 None）。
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
                    amount: category_amount(c),
                    remarks: blank(&c.remarks),
                    items: c
                        .items
                        .iter()
                        .map(|it| BudgetPlanItemSave {
                            name: it.name.clone(),
                            specification: blank(&it.spec),
                            unit_price: parse_num(&it.price),
                            quantity: parse_num(&it.qty).round() as i64,
                            amount: item_amount(it),
                            remarks: blank(&it.remarks),
                        })
                        .collect(),
                })
                .collect(),
        })
        .collect()
}

/// 单个计划 → 导出用数据（固定 10 个标准类别顺序，对齐 React 页组装法）。
fn export_data(plan: &PlanNode) -> BudgetExportData {
    let categories = BUDGET_CATEGORY_LABELS
        .iter()
        .map(|label| {
            let node = plan.categories.iter().find(|c| c.label == *label);
            BudgetExportCategory {
                name: (*label).to_string(),
                amount: node.map(category_amount).unwrap_or(0.0),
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
                                amount: item_amount(it),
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
// 树定位/改写（按 uid）
// ─────────────────────────────────────────────────────────────────────────────

fn plan_of<'a>(plans: &'a [PlanNode], uid: u64) -> Option<&'a PlanNode> {
    plans.iter().find(|p| {
        p.uid == uid
            || p.categories
                .iter()
                .any(|c| c.uid == uid || c.items.iter().any(|i| i.uid == uid))
    })
}

fn category_of<'a>(plans: &'a [PlanNode], uid: u64) -> Option<&'a CategoryNode> {
    plan_of(plans, uid)?.categories.iter().find(|c| c.uid == uid)
}

fn kind_of(plans: &[PlanNode], uid: u64) -> Option<Kind> {
    let plan = plan_of(plans, uid)?;
    if plan.uid == uid {
        Some(Kind::Plan)
    } else if plan.categories.iter().any(|c| c.uid == uid) {
        Some(Kind::Category)
    } else {
        Some(Kind::Item)
    }
}

fn patch_plan(plan: &mut PlanNode, uid: u64, patch: &Patch) -> bool {
    if plan.uid == uid {
        return patch_group(&mut Group::Plan(plan), patch);
    }
    plan.categories.iter_mut().any(|c| patch_category(c, uid, patch))
}

fn patch_category(cat: &mut CategoryNode, uid: u64, patch: &Patch) -> bool {
    if cat.uid == uid {
        return patch_group(&mut Group::Category(cat), patch);
    }
    for item in cat.items.iter_mut() {
        if item.uid == uid {
            match patch {
                Patch::Name(v) => item.name = v.clone(),
                Patch::Spec(v) => item.spec = v.clone(),
                Patch::Price(v) => item.price = v.clone(),
                Patch::Qty(v) => item.qty = v.clone(),
                Patch::Remarks(v) => item.remarks = v.clone(),
                Patch::Toggle => return false,
            }
            return true;
        }
    }
    false
}

/// 计划与类别的公共改写面（二者只接受名称/备注/折叠）。
enum Group<'a> {
    Plan(&'a mut PlanNode),
    Category(&'a mut CategoryNode),
}

fn patch_group(node: &mut Group, patch: &Patch) -> bool {
    match patch {
        Patch::Name(value) => match node {
            Group::Plan(p) => p.name = value.clone(),
            Group::Category(c) => c.label = value.clone(),
        },
        Patch::Remarks(value) => match node {
            Group::Plan(p) => p.remarks = value.clone(),
            Group::Category(c) => c.remarks = value.clone(),
        },
        Patch::Toggle => match node {
            Group::Plan(p) => p.expanded = !p.expanded,
            Group::Category(c) => c.expanded = !c.expanded,
        },
        _ => return false,
    }
    true
}

fn patch_tree(plans: &mut Vec<PlanNode>, uid: u64, patch: &Patch) -> bool {
    plans.iter_mut().any(|p| patch_plan(p, uid, patch))
}

/// 从树中摘掉一个节点，返回它在库内的对应信息（供删库）。
enum Detached {
    Plan { name: String },
    Category { label: String },
    Item { plan: String, category: String, name: String },
}

fn detach(plans: &mut Vec<PlanNode>, uid: u64) -> Option<Detached> {
    for pi in 0..plans.len() {
        if plans[pi].uid == uid {
            let plan = plans.remove(pi);
            return Some(Detached::Plan { name: plan.name });
        }
        let mut found: Option<(usize, Option<usize>)> = None;
        'scan: for ci in 0..plans[pi].categories.len() {
            if plans[pi].categories[ci].uid == uid {
                found = Some((ci, None));
                break 'scan;
            }
            for ii in 0..plans[pi].categories[ci].items.len() {
                if plans[pi].categories[ci].items[ii].uid == uid {
                    found = Some((ci, Some(ii)));
                    break 'scan;
                }
            }
        }
        let Some((ci, ii)) = found else { continue };
        if let Some(ii) = ii {
            let item = plans[pi].categories[ci].items.remove(ii);
            return Some(Detached::Item {
                plan: plans[pi].name.clone(),
                category: plans[pi].categories[ci].label.clone(),
                name: item.name,
            });
        }
        let cat = plans[pi].categories.remove(ci);
        return Some(Detached::Category { label: cat.label });
    }
    None
}

fn push_item(plans: &mut Vec<PlanNode>, cat_uid: u64, fresh: &ItemNode) -> bool {
    for p in plans.iter_mut() {
        for c in p.categories.iter_mut() {
            if c.uid == cat_uid {
                c.expanded = true;
                c.items.push(fresh.clone());
                return true;
            }
        }
    }
    false
}

/// 把选中计划摊平成渲染行（折叠处跳过）。
fn build_rows(plan: &PlanNode, sel: Option<u64>, rows: &mut Vec<Row>) {
    rows.push(Row {
        uid: plan.uid,
        kind: Kind::Plan,
        depth: 0,
        name: plan.name.clone(),
        spec: String::new(),
        price: String::new(),
        qty: String::new(),
        amount: plan_total(plan),
        remarks: plan.remarks.clone(),
        expanded: plan.expanded,
        has_children: !plan.categories.is_empty(),
        selected: sel == Some(plan.uid),
    });
    if !plan.expanded {
        return;
    }
    for cat in &plan.categories {
        rows.push(Row {
            uid: cat.uid,
            kind: Kind::Category,
            depth: 1,
            name: cat.label.clone(),
            spec: String::new(),
            price: String::new(),
            qty: String::new(),
            amount: category_amount(cat),
            remarks: cat.remarks.clone(),
            expanded: cat.expanded,
            has_children: !cat.items.is_empty(),
            selected: sel == Some(cat.uid),
        });
        if !cat.expanded {
            continue;
        }
        for item in &cat.items {
            rows.push(Row {
                uid: item.uid,
                kind: Kind::Item,
                depth: 2,
                name: item.name.clone(),
                spec: item.spec.clone(),
                price: item.price.clone(),
                qty: item.qty.clone(),
                amount: item_amount(item),
                remarks: item.remarks.clone(),
                expanded: true,
                has_children: false,
                selected: sel == Some(item.uid),
            });
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 导出配置（对齐 src/components/BudgetExportDialog.tsx）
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
    fn default() -> Self {
        Self {
            detail: true,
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
    fn year_on(&self) -> bool {
        self.summary && self.year_detail
    }

    fn set_year_count(&mut self, count: usize) {
        let count = count.clamp(1, 10);
        if count > self.proportions.len() {
            for i in self.proportions.len()..count {
                self.proportions.push(if i == 1 {
                    "40".to_string()
                } else {
                    "30".to_string()
                });
            }
        } else {
            self.proportions.truncate(count);
        }
        self.year_count = count;
    }

    /// → core 配置（未勾汇总时其子选项整体失效，同 React 对话框的 confirm）。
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
                            .clamp(0.0, 100.0) as u32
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
// 交互句柄（全字段 Copy：NSH 闭包是 Fn，只能按值复制捕获）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Ctl {
    tree: Signal<Vec<PlanNode>>,
    sel: Signal<Option<u64>>,
    sel_name: Signal<Option<String>>,
    dirty: Signal<bool>,
    status: Signal<Option<String>>,
    export_open: Signal<bool>,
    export_busy: Signal<bool>,
    export_cfg: Signal<ExportCfg>,
    export_target: Signal<Option<u64>>,
    counter: Signal<u64>,
}

impl Ctl {
    fn counter(self) -> Signal<u64> {
        self.counter
    }

    fn patch(self, uid: u64, patch: Patch) {
        let mut hit = false;
        self.tree.update(|plans| hit = patch_tree(plans, uid, &patch));
        if hit {
            self.dirty.set(true);
        }
    }

    fn select(self, uid: u64) {
        self.sel.set(Some(uid));
        let plans = self.tree.get_untracked();
        self.sel_name.set(plan_of(&plans, uid).map(|p| p.name.clone()));
    }

    fn active_uid(self) -> Option<u64> {
        let plans = self.tree.get_untracked();
        if let Some(uid) = self.sel.get_untracked() {
            if let Some(plan) = plan_of(&plans, uid) {
                return Some(plan.uid);
            }
        }
        plans.first().map(|p| p.uid)
    }

    /// 导出/删除目标计划：优先取指定 uid，否则上溯选中项所属计划。
    fn plan_of_uid(self, uid: Option<u64>) -> Option<PlanNode> {
        let plans = self.tree.get_untracked();
        let uid = uid.or(self.sel.get_untracked()).or_else(|| self.active_uid())?;
        if let Some(plan) = plans.iter().find(|p| p.uid == uid) {
            return Some(plan.clone());
        }
        plan_of(&plans, uid).cloned()
    }

    fn add_plan(self) {
        let counter = self.counter();
        let fresh = new_plan(&counter);
        let mut plans = self.tree.get_untracked();
        plans.push(fresh.clone());
        self.tree.set(plans);
        self.dirty.set(true);
        self.select(fresh.uid);
    }

    /// 往某类别末尾追加一条条目（对齐 React「增加子级」的追加语义）。
    fn add_item_to_cat(self, cat_uid: u64) {
        let counter = self.counter();
        let fresh = new_item(&counter);
        let mut plans = self.tree.get_untracked();
        if !push_item(&mut plans, cat_uid, &fresh) {
            return;
        }
        self.tree.set(plans);
        self.dirty.set(true);
        self.select(fresh.uid);
    }

    fn add_item_to_selected(self) {
        let plans = self.tree.get_untracked();
        let Some(sel) = self.sel.get_untracked() else {
            state::report_error("请先选择要添加条目的预算类别");
            return;
        };
        match kind_of(&plans, sel) {
            Some(Kind::Category) => self.add_item_to_cat(sel),
            Some(Kind::Item) => {
                if let Some(cat) = category_of(&plans, sel) {
                    let uid = cat.uid;
                    self.add_item_to_cat(uid);
                }
            }
            _ => state::report_error("请先选择要添加条目的预算类别"),
        }
    }

    /// 整树单事务保存。
    fn save(self) {
        let plans = self.tree.get_untracked();
        if plans.is_empty() {
            self.status.set(Some("没有可保存的预算计划".to_string()));
            return;
        }
        let payload = assemble(&plans);
        let keep = payload.first().map(|p| p.name.clone());
        let result = state::db().with_mut(|conn| {
            budget_plan::save_budget_plans(conn, &payload)
                .map_err(|e| format!("保存预算编制失败: {e}"))
        });
        match result {
            Ok(()) => {
                self.sel_name.set(keep);
                self.sel.set(None);
                self.dirty.set(false);
                self.status.set(Some("预算数据保存成功！".to_string()));
                state::refresh();
            }
            Err(error) => state::report_error(error),
        }
    }

    /// 删除（计划/类别/条目皆可）：先弹原生确认框，确认后删库再摘 UI。
    fn confirm_delete(self, uid: u64) {
        spawn(async move {
            let answer = alert_dialog()
                .title("确认删除")
                .description("此操作不可恢复，确定删除该预算项吗？")
                .destructive("delete", "确认删除")
                .cancel("cancel", "取消")
                .show()
                .await;
            if matches!(&answer, Ok(result) if result.action.as_deref() == Some("delete")) {
                self.delete_now(uid);
            }
        });
    }

    fn delete_now(self, uid: u64) {
        let mut plans = self.tree.get_untracked();
        let Some(detached) = detach(&mut plans, uid) else {
            state::report_error("要删除的预算项已不在列表中");
            return;
        };
        let result = match &detached {
            Detached::Plan { name } => state::db().with_mut(|conn| {
                budget_plan::delete_budget_plan(conn, name)
                    .map_err(|e| format!("删除预算计划失败: {e}"))
            }),
            Detached::Item { plan, category, name } => state::db().with(|conn| {
                budget_plan::delete_budget_plan_item(conn, plan, category, name)
                    .map_err(|e| format!("删除预算条目失败: {e}"))
            }),
            Detached::Category { label } => {
                if BUDGET_CATEGORY_LABELS.contains(&label.as_str()) {
                    Err("标准预算类别不可删除".to_string())
                } else {
                    Ok(())
                }
            }
        };
        if let Err(error) = result {
            state::report_error(error);
            return; // 删库失败则不摘 UI
        }
        self.tree.set(plans);
        self.dirty.set(true);
        self.sel.set(None);
        state::refresh();
    }

    /// 打开导出配置对话框（未选中任何行时只提示）。
    fn open_export(self) {
        let plans = self.tree.get_untracked();
        let uid = self.sel.get_untracked().or_else(|| self.active_uid());
        let Some(target) = uid.and_then(|uid| plan_of(&plans, uid).map(|p| p.uid)) else {
            state::report_error("请先选择要导出的预算项目");
            return;
        };
        self.export_target.set(Some(target));
        self.status.set(None);
        self.export_open.set(true);
    }

    /// 按当前配置导出（选路径 → core excel 写盘）。
    fn run_export(self) {
        let config = self.export_cfg.get_untracked();
        if !config.detail && !config.summary {
            state::report_error("请至少勾选一种导出形式（预算明细/预算汇总）");
            return;
        }
        let Some(plan) = self.plan_of_uid(self.export_target.get_untracked()) else {
            state::report_error("请先选择要导出的预算项目");
            return;
        };
        let data = export_data(&plan);
        let core = config.to_core();
        let file_name = format!("预算数据_{}.xlsx", stamp());
        self.export_open.set(false);
        self.export_busy.set(true);
        self.status.set(None);
        let ctl = self;
        spawn(async move {
            let picked = pick_save_path(
                SaveDialog::new()
                    .file_name(file_name)
                    .filter(FileFilter::new("Excel", ["xlsx"])),
            )
            .await;
            ctl.export_busy.set(false);
            match picked {
                Ok(Some(path)) => match excel::export_budget_data(&path, &data, &core) {
                    Ok(()) => ctl.status.set(Some(format!("导出成功：{}", path.display()))),
                    Err(error) => state::report_error(format!("导出预算失败: {error}")),
                },
                Ok(None) => {}
                Err(error) => state::report_error(format!("导出预算失败: {error}")),
            }
        });
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 视图积木（样式在本文件内自排，共享层 ui.rs 不改）
// ─────────────────────────────────────────────────────────────────────────────

const NAME_GROW: f32 = 3.0;
const NAME_MIN: f32 = 190.0;
const SPEC_GROW: f32 = 2.0;
const SPEC_MIN: f32 = 110.0;
const PRICE_GROW: f32 = 1.2;
const PRICE_MIN: f32 = 96.0;
const QTY_GROW: f32 = 0.9;
const QTY_MIN: f32 = 78.0;
const AMOUNT_GROW: f32 = 1.2;
const AMOUNT_MIN: f32 = 110.0;
const NOTE_GROW: f32 = 2.0;
const NOTE_MIN: f32 = 130.0;
const ACTION_W: f32 = 128.0;

/// 单元格容器：按比例伸缩 + 最小宽。
fn cell(grow: f32, min: f32, content: impl IntoElement) -> View {
    view()
        .flex_grow(grow)
        .flex_shrink(1.0)
        .basis(px(0.0))
        .min_w(px(min))
        .flex_row()
        .items_center()
        .px_2()
        .py(px(2.0))
        .child(content)
}

fn right(v: View) -> View {
    v.justify_end().text_right()
}

/// 只读文本（金额、类别名、表头等）。
fn plain(value: impl IntoReactive<SharedString>, strong: bool, muted: bool) -> View {
    let text = text(value)
        .text_size(px(13.0))
        .text_color(move || if muted { theme().muted_foreground } else { theme().foreground });
    view()
        .flex_1()
        .min_w(px(0.0))
        .child(if strong {
            text.font_weight(FontWeight(600))
        } else {
            text
        })
}

/// 受控文本输入（填充整格）。
fn text_input(
    value: impl IntoReactive<String>,
    placeholder: &'static str,
    on_change: impl Fn(&str) + 'static,
) -> Input {
    input()
        .value(value)
        .placeholder(placeholder)
        .on_change(move |text: &str| on_change(text))
        .flex_1()
        .min_w(px(0.0))
        .h(px(26.0))
        .px_2()
        .text_size(px(13.0))
        .rounded(px(4.0))
        .border(px(1.0))
        .border_color(move || theme().input)
        .bg(move || theme().card)
        .text_color(move || theme().foreground)
}

fn to_patch(col: Col, value: &str) -> Patch {
    match col {
        Col::Name => Patch::Name(value.to_string()),
        Col::Spec => Patch::Spec(value.to_string()),
        Col::Price => Patch::Price(value.to_string()),
        Col::Qty => Patch::Qty(value.to_string()),
        Col::Remarks => Patch::Remarks(value.to_string()),
    }
}

fn read_col(row: ReadSignal<Row>, col: Col) -> String {
    let row = row.get();
    match col {
        Col::Name => row.name,
        Col::Spec => row.spec,
        Col::Price => row.price,
        Col::Qty => row.qty,
        Col::Remarks => row.remarks,
    }
}

/// 一个可编辑格。
fn edit_cell(row: ReadSignal<Row>, ctl: Ctl, col: Col, placeholder: &'static str) -> AnyElement {
    let uid = row.get_untracked().uid;
    let read = {
        let row = row;
        move || read_col(row, col)
    };
    text_input(read, placeholder, move |text| {
        ctl.patch(uid, to_patch(col, text));
    })
    .into_element()
}

fn amount_cell(row: ReadSignal<Row>) -> View {
    let strong = row.get_untracked().kind != Kind::Item;
    right(cell(
        AMOUNT_GROW,
        AMOUNT_MIN,
        plain(move || fmt2(row.get().amount), strong, false),
    ))
}

fn toggle(row: ReadSignal<Row>, ctl: Ctl) -> AnyElement {
    let uid = row.get_untracked().uid;
    let has = {
        let row = row;
        move || row.get().has_children
    };
    when(has, move || {
        button()
            .w(px(22.0))
            .h(px(22.0))
            .flex_shrink_0()
            .flex_row()
            .items_center()
            .justify_center()
            .rounded(px(4.0))
            .active(|s| s.opacity(0.7))
            .on_press(move || ctl.patch(uid, Patch::Toggle))
            .child(dynamic(move || {
                text(if row.get().expanded { "▾" } else { "▸" })
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground)
            }))
            .into_element()
    })
    .otherwise(move || view().w(px(22.0)).flex_shrink_0().into_element())
    .into_element()
}

fn name_cell(row: ReadSignal<Row>, ctl: Ctl) -> View {
    let kind = row.get_untracked().kind;
    let depth = row.get_untracked().depth;
    let field = match kind {
        Kind::Category => plain(move || row.get().name, true, false).into_element(),
        _ => edit_cell(row, ctl, Col::Name, "请输入该级预算名称"),
    };
    cell(
        NAME_GROW,
        NAME_MIN,
        view()
            .flex_row()
            .items_center()
            .gap_1()
            .flex_1()
            .min_w(px(0.0))
            .pl(px(depth as f32 * 22.0))
            .child(toggle(row, ctl))
            .child(field),
    )
}

fn is_item(row: ReadSignal<Row>) -> bool {
    row.get_untracked().kind == Kind::Item
}

fn spec_cell(row: ReadSignal<Row>, ctl: Ctl) -> View {
    if is_item(row) {
        cell(
            SPEC_GROW,
            SPEC_MIN,
            edit_cell(row, ctl, Col::Spec, "型号规格|简要内容"),
        )
    } else {
        cell(SPEC_GROW, SPEC_MIN, plain("", false, false))
    }
}

fn price_cell(row: ReadSignal<Row>, ctl: Ctl) -> View {
    if is_item(row) {
        right(cell(PRICE_GROW, PRICE_MIN, edit_cell(row, ctl, Col::Price, "0")))
    } else {
        right(cell(PRICE_GROW, PRICE_MIN, plain("", false, false)))
    }
}

fn qty_cell(row: ReadSignal<Row>, ctl: Ctl) -> View {
    if is_item(row) {
        right(cell(QTY_GROW, QTY_MIN, edit_cell(row, ctl, Col::Qty, "0")))
    } else {
        right(cell(QTY_GROW, QTY_MIN, plain("", false, false)))
    }
}

fn note_cell(row: ReadSignal<Row>, ctl: Ctl) -> View {
    cell(
        NOTE_GROW,
        NOTE_MIN,
        edit_cell(row, ctl, Col::Remarks, "备注"),
    )
}

#[derive(Clone, Copy)]
enum Tone {
    Primary,
    Ghost,
    Danger,
}

fn tool_button(
    label: impl IntoReactive<SharedString>,
    tone: Tone,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .px_3()
        .py(px(6.0))
        .rounded(move || theme().radius)
        .bg(move || match tone {
            Tone::Primary => theme().primary,
            Tone::Ghost => theme().secondary,
            Tone::Danger => theme().destructive,
        })
        .active(|s| s.opacity(0.85))
        .on_press(move || on_press())
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || match tone {
                    Tone::Primary => theme().primary_foreground,
                    Tone::Ghost => theme().secondary_foreground,
                    Tone::Danger => AdaptiveColor::rgb(0xFFFFFF, 0xFFFFFF),
                }),
        )
}

/// 行内操作（类别行加条目 / 条目行删除）。
fn action_cell(row: ReadSignal<Row>, ctl: Ctl) -> View {
    let uid = row.get_untracked().uid;
    let kind = row.get_untracked().kind;
    cell(
        0.0,
        ACTION_W,
        view()
            .flex_row()
            .items_center()
            .gap_1()
            .flex_shrink_0()
            .child(
                when(kind == Kind::Category, move || {
                    tool_button("＋条目", Tone::Ghost, move || ctl.add_item_to_cat(uid)).into_element()
                })
                .otherwise(move || view().into_element()),
            )
            .child(
                when(kind == Kind::Item, move || {
                    tool_button("删除", Tone::Danger, move || ctl.confirm_delete(uid)).into_element()
                })
                .otherwise(move || view().into_element()),
            ),
    )
}

fn tree_header() -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_2()
        .h(px(34.0))
        .flex_shrink_0()
        .bg(move || theme().muted)
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .child(cell(NAME_GROW, NAME_MIN, plain("课题/预算名称", true, true)))
        .child(cell(SPEC_GROW, SPEC_MIN, plain("型号规格|简要内容", true, true)))
        .child(right(cell(PRICE_GROW, PRICE_MIN, plain("单价（元）", true, true))))
        .child(right(cell(QTY_GROW, QTY_MIN, plain("数量", true, true))))
        .child(right(cell(AMOUNT_GROW, AMOUNT_MIN, plain("经费数额（元）", true, true))))
        .child(cell(NOTE_GROW, NOTE_MIN, plain("备注", true, true)))
        .child(
            view()
                .w(px(ACTION_W))
                .flex_shrink_0()
                .px_2()
                .child(plain("操作", true, true)),
        )
}

fn tree_row(row: ReadSignal<Row>, ctl: Ctl) -> impl IntoElement {
    let uid = row.get_untracked().uid;
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .min_h(px(34.0))
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .bg(move || {
            if row.get().selected {
                theme().accent.opacity(0.4)
            } else {
                theme().card
            }
        })
        .on_press(move || ctl.select(uid))
        .child(name_cell(row, ctl))
        .child(spec_cell(row, ctl))
        .child(price_cell(row, ctl))
        .child(qty_cell(row, ctl))
        .child(amount_cell(row))
        .child(note_cell(row, ctl))
        .child(action_cell(row, ctl))
}

fn hint_row(msg: &'static str) -> impl IntoElement {
    view()
        .items_center()
        .justify_center()
        .py(px(40.0))
        .child(
            text(msg)
                .text_size(px(14.0))
                .text_color(move || theme().muted_foreground),
        )
}

fn badge(text_value: &'static str) -> impl IntoElement {
    view()
        .px_2()
        .py(px(2.0))
        .rounded(px(999.0))
        .bg(move || theme().muted)
        .child(
            text(text_value)
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
}

/// 计划切换胶囊。
fn plan_tab(uid: u64, label: impl IntoReactive<SharedString>, ctl: Ctl, active: bool) -> impl IntoElement {
    button()
        .flex_row()
        .items_center()
        .px_3()
        .py(px(6.0))
        .max_w(px(280.0))
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || if active { theme().primary } else { theme().card })
        .active(|s| s.opacity(0.85))
        .on_press(move || ctl.select(uid))
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || {
                    if active {
                        theme().primary_foreground
                    } else {
                        theme().foreground
                    }
                }),
        )
}

// ─────────────────────────────────────────────────────────────────────────────
// 导出对话框
// ─────────────────────────────────────────────────────────────────────────────

fn check_row(
    label: &'static str,
    checked: bool,
    enabled: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .flex_row()
        .items_center()
        .gap_2()
        .py(px(2.0))
        .disabled(!enabled)
        .active(|s| s.opacity(0.8))
        .on_press(move || on_press())
        .child(
            view()
                .w(px(16.0))
                .h(px(16.0))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .border(px(1.0))
                .border_color(move || if checked { theme().primary } else { theme().input })
                .child(when(checked, move || {
                    view()
                        .w(px(9.0))
                        .h(px(9.0))
                        .rounded(px(2.0))
                        .bg(move || theme().primary)
                        .into_element()
                })),
        )
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || {
                    if enabled {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}

fn radio_row(
    label: &'static str,
    on: bool,
    enabled: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .flex_row()
        .items_center()
        .gap_2()
        .py(px(2.0))
        .disabled(!enabled)
        .active(|s| s.opacity(0.8))
        .on_press(move || on_press())
        .child(
            view()
                .w(px(16.0))
                .h(px(16.0))
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(999.0))
                .border(px(1.0))
                .border_color(move || if on { theme().primary } else { theme().input })
                .child(when(on, move || {
                    view()
                        .w(px(8.0))
                        .h(px(8.0))
                        .rounded(px(999.0))
                        .bg(move || theme().primary)
                        .into_element()
                })),
        )
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || {
                    if enabled {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}

fn section_label(label: &'static str) -> impl IntoElement {
    text(label)
        .text_size(px(13.0))
        .font_weight(FontWeight(600))
        .text_color(move || theme().foreground)
}

fn export_dialog(ctl: Ctl) -> impl IntoElement {
    let cfg = ctl.export_cfg;
    let body = dynamic(move || {
        let c = cfg.get();
        let year_on = c.year_on();
        let proportions = c.proportions.clone();
        view()
            .flex_col()
            .gap_2()
            .child(section_label("导出形式："))
            .child(check_row("预算明细", c.detail, true, move || {
                cfg.update(|x| x.detail = !x.detail);
            }))
            .child(check_row("预算汇总", c.summary, true, move || {
                cfg.update(|x| {
                    x.summary = !x.summary;
                    if !x.summary {
                        x.year_detail = false;
                    }
                });
            }))
            .child(
                view()
                    .pl(px(20.0))
                    .child(check_row("细分年度", year_on, c.summary, move || {
                        cfg.update(|x| x.year_detail = !x.year_detail);
                    })),
            )
            .child(
                view()
                    .pl(px(20.0))
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        text("年度数：")
                            .text_size(px(13.0))
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(tool_button("－", Tone::Ghost, move || {
                        cfg.update(|x| x.set_year_count(x.year_count.saturating_sub(1)));
                    }))
                    .child(plain(move || cfg.get().year_count.to_string(), false, false))
                    .child(tool_button("＋", Tone::Ghost, move || {
                        cfg.update(|x| x.set_year_count(x.year_count + 1));
                    })),
            )
            .child(
                view()
                    .pl(px(20.0))
                    .flex_row()
                    .items_center()
                    .gap_4()
                    .child(radio_row("设置比例", c.set_proportion, year_on, move || {
                        cfg.update(|x| x.set_proportion = true);
                    }))
                    .child(radio_row("比例留空（平均分配）", !c.set_proportion, year_on, move || {
                        cfg.update(|x| x.set_proportion = false);
                    })),
            )
            .child(
                when(year_on && c.set_proportion, move || {
                    let rows: Vec<(usize, String)> = proportions
                        .clone()
                        .into_iter()
                        .enumerate()
                        .collect();
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        .pl(px(40.0))
                        .child(each(
                            move || rows.clone(),
                            |row| row.0,
                            move |item, _index| {
                                let i = item.get_untracked().0;
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        text(format!("第{}年", i + 1))
                                            .text_size(px(12.5))
                                            .text_color(move || theme().muted_foreground),
                                    )
                                    .child(
                                        view()
                                            .w(px(56.0))
                                            .flex_shrink_0()
                                            .child(text_input(
                                                move || item.get().1.clone(),
                                                "0",
                                                move |text| {
                                                    let text = text.to_string();
                                                    cfg.update(|x| {
                                                        if let Some(slot) = x.proportions.get_mut(i) {
                                                            *slot = text.clone();
                                                        }
                                                    });
                                                },
                                            )),
                                    )
                                    .child(text("%").text_size(px(12.5)))
                                    .into_element()
                            },
                        ))
                        .into_element()
                })
                .otherwise(move || view().into_element()),
            )
            .child(section_label("设置单位："))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_4()
                    .child(radio_row("元", !c.unit_wan, true, move || {
                        cfg.update(|x| x.unit_wan = false);
                    }))
                    .child(radio_row("万元", c.unit_wan, true, move || {
                        cfg.update(|x| x.unit_wan = true);
                    })),
            )
    });

    dialog()
        .animation(ModalAnimation::Fade)
        .role(AccessibilityRole::AlertDialog)
        .label("导出预算数据")
        .on_cancel(move || ctl.export_open.set(false))
        .flex_1()
        .child(
            view()
                .absolute()
                .inset_0()
                .bg(rgba(0x0000_0066))
                .on_press(move || ctl.export_open.set(false)),
        )
        .child(
            view()
                .m(auto())
                .w(px(480.0))
                .flex_col()
                .gap_3()
                .p_5()
                .rounded(px(10.0))
                .bg(move || theme().card)
                .text_color(move || theme().card_foreground)
                .border(px(1.0))
                .border_color(move || theme().border)
                .child(section_label("导出预算数据"))
                .child(body)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .child(tool_button("取消", Tone::Ghost, move || {
                            ctl.export_open.set(false);
                        }))
                        .child(tool_button("导出", Tone::Primary, move || ctl.run_export())),
                ),
        )
}

// ─────────────────────────────────────────────────────────────────────────────
// 页面
// ─────────────────────────────────────────────────────────────────────────────

#[component]
pub fn Page() -> impl IntoElement {
    let tree = signal(Vec::<PlanNode>::new());
    let sel = signal(None::<u64>);
    let sel_name = signal(None::<String>);
    let dirty = signal(false);
    let loading = signal(true);
    let applied = signal(None::<u64>);
    let status = signal(None::<String>);
    let export_open = signal(false);
    let export_busy = signal(false);
    let export_cfg = signal(ExportCfg::default());
    let export_target = signal(None::<u64>);

    let ctl = Ctl {
        tree,
        sel,
        sel_name,
        dirty,
        status,
        export_open,
        export_busy,
        export_cfg,
        export_target,
        counter: signal(0_u64),
    };

    // 数据版本变化 → 重载整树（保存/删除后的 state::refresh() 走这条路）；
    // 有未保存改动时先不打断编辑，保存落地后补做。
    {
        let counter = ctl.counter;
        effect(move || {
            let version = state::touch();
            if applied.get_untracked() == Some(version) || dirty.get() {
                return;
            }
            applied.set(Some(version));
            loading.set(true);
            let plans = match load_plans(&counter) {
                Ok(plans) => plans,
                Err(error) => {
                    state::report_error(format!("加载预算编制失败: {error}"));
                    Vec::new()
                }
            };
            let keep = {
                let name = sel_name.get_untracked();
                plans
                    .iter()
                    .find(|p| Some(&p.name) == name.as_ref())
                    .or(plans.first())
                    .map(|p| p.uid)
            };
            sel.set(keep);
            tree.set(plans);
            loading.set(false);
        });
    }

    let snap = computed(move || {
        let _ = state::touch();
        let plans = tree.get();
        let chosen = sel.get();
        let active = match chosen {
            Some(uid) => plan_of(&plans, uid).map(|p| p.uid),
            None => plans.first().map(|p| p.uid),
        };
        let active_plan = plans.iter().find(|p| Some(p.uid) == active);
        let mut rows = Vec::new();
        if let Some(plan) = active_plan {
            build_rows(plan, chosen, &mut rows);
        }
        Snap {
            loading: loading.get(),
            dirty: dirty.get(),
            total: active_plan.map(plan_total).unwrap_or(0.0),
            sel: chosen,
            sel_kind: chosen.and_then(|uid| kind_of(&plans, uid)),
            active,
            chips: plans.iter().map(|p| (p.uid, p.name.clone())).collect(),
            rows,
        }
    });

    let toolbar = dynamic(move || {
        let data = snap.get();
        let sel_uid = data.sel;
        let sel_kind = data.sel_kind;
        let has_plan = data.active.is_some();
        let label = match sel_kind {
            Some(Kind::Plan) => "删除计划",
            Some(Kind::Category) => "删除类别",
            Some(Kind::Item) => "删除条目",
            None => "删除所选",
        };
        let export_label = if export_busy.get() { "导出中…" } else { "导出数据" };
        let total = fmt2(data.total);
        view()
            .flex_row()
            .items_center()
            .flex_wrap()
            .gap_2()
            .child(tool_button("新增计划", Tone::Primary, move || ctl.add_plan()))
            .child(tool_button("添加条目", Tone::Ghost, move || {
                ctl.add_item_to_selected();
            }))
            .child(
                when(sel_uid.is_some(), move || {
                    tool_button(
                        label,
                        Tone::Danger,
                        move || {
                            if let Some(uid) = sel_uid {
                                ctl.confirm_delete(uid);
                            }
                        },
                    )
                    .into_element()
                })
                .otherwise(move || view().into_element()),
            )
            .child(tool_button("保存数据", Tone::Primary, move || ctl.save()))
            .child(
                when(has_plan, move || {
                    tool_button(export_label, Tone::Primary, move || ctl.open_export()).into_element()
                })
                .otherwise(move || view().into_element()),
            )
            .child(view().flex_1().min_w(px(0.0)))
            .child(
                when(data.dirty, move || badge("有未保存改动").into_element())
                    .otherwise(move || view().into_element()),
            )
            .child(
                text(format!("当前计划合计 {total}"))
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground),
            )
    });

    let tabs = dynamic(move || {
        let data = snap.get();
        let active = data.active;
        if data.chips.len() < 2 {
            return view().into_element();
        }
        view()
            .flex_row()
            .items_center()
            .flex_wrap()
            .gap_2()
            .child(
                text("预算计划")
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground),
            )
            .child(data.chips.clone().into_iter().map(move |chip| {
                plan_tab(chip.0, chip.1, ctl, active == Some(chip.0)).into_element()
            }))
            .into_element()
    });

    let status_line = dynamic(move || match status.get() {
        None => view().into_element(),
        Some(message) => view()
            .flex_row()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(move || theme().radius)
            .bg(move || theme().muted.opacity(0.6))
            .child(
                text(message)
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(13.0))
                    .text_color(move || theme().foreground),
            )
            .child(
                button()
                    .px_2()
                    .py_1()
                    .rounded(move || theme().radius)
                    .on_press(move || status.set(None))
                    .child(text("关闭").text_size(px(12.5))),
            )
            .into_element(),
    });

    let body = view()
        .flex_1()
        .min_h(px(0.0))
        .overflow_hidden()
        .bg(move || theme().card)
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .child(tree_header())
        .child(
            scroll().flex_1().min_h(px(0.0)).child(
                view()
                    .flex_col()
                    .child(
                        when(move || snap.get().loading, move || {
                            hint_row("正在加载预算数据…").into_element()
                        })
                        .otherwise(move || view().into_element()),
                    )
                    .child(
                        when(
                            move || {
                                let data = snap.get();
                                !data.loading && data.rows.is_empty()
                            },
                            move || hint_row("暂无预算计划，点击「新增计划」创建").into_element(),
                        )
                        .otherwise(move || {
                            each(
                                move || snap.get().rows,
                                |row| row.uid,
                                move |item, _index| tree_row(item, ctl).into_element(),
                            )
                            .into_element()
                        }),
                    ),
            ),
        );

    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_col()
        .gap_3()
        .child(crate::ui::page_header(
            "预算编制",
            "三级预算树 · 单价×数量自动计金额 · 单事务保存",
        ))
        .child(toolbar)
        .child(tabs)
        .child(status_line)
        .child(body)
        .child(when(
            move || ctl.export_open.get(),
            move || export_dialog(ctl).into_element(),
        ))
}
