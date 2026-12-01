//! 小工具：间接经费二分法计算器 + 树形列表工具（页内 Tab 切换，两工具状态常驻）。
//!
//! 1. 间接经费计算器：六输入（总经费/设备费/外部协作费 + 三段费率%），
//!    调 core `indirect_cost::calculate_max_indirect_cost`（二分法，精度 0.01）。
//!    费率阶梯按金额段（≤500 万 / 500–1000 万 / >1000 万），不按年份。
//!    结果卡展示：最大间接经费、对应直接经费、计费基数、阶梯费率核算校验行。
//! 2. 树形列表工具：纯内存树（不落库）。按钮 = 创建项目/增加同级/增加子级/
//!    多个子级(批量弹窗)/删除该级/导入/导出，行为对齐旧页 TreeListView.tsx；
//!    节点名内联可编辑（input 受控 + each 键控行，打字不丢焦点）。
//!    导入 = pick_paths → core `tree_list::parse_tree_list_json`；
//!    导出 = pick_save_path → core `tree_list::export_tree_list`（按扩展名定格式）。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use nsh_base::{button, dialog, input, theme};
use nsh_core::element::IntoProp;
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;

use research_toolset_core::services::{indirect_cost, tree_list};
use research_toolset_core::services::tree_list::TreeListNode;

use crate::ui;

// ════════════════════════════════ 页内 Tab ════════════════════════════════

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Calc,
    Tree,
}

// ═══════════════════════════════ 间接经费计算器 ═══════════════════════════════

/// 计算结果（indirect 为核心函数返回值，其余为展示推导）。
#[derive(Clone, PartialEq, Default)]
struct CalcResult {
    indirect: f64,
    direct: f64,
    base: f64,
    tiered: f64,
}

#[derive(Clone)]
struct CalcState {
    total: Signal<String>,
    equip: Signal<String>,
    external: Signal<String>,
    rate1: Signal<String>,
    rate2: Signal<String>,
    rate3: Signal<String>,
    result: Signal<Option<CalcResult>>,
    error: Signal<Option<String>>,
}

/// 对齐旧页 num()：空串/非法/非有限值 → None。
fn parse_num(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// 阶梯费率核算（与 core 私有 calc_indirect 同式的展示复制；费率为小数）。
fn tier_indirect(base: f64, r1: f64, r2: f64, r3: f64) -> f64 {
    if base <= 500.0 {
        base * r1
    } else if base <= 1000.0 {
        500.0 * r1 + (base - 500.0) * r2
    } else {
        500.0 * r1 + 500.0 * r2 + (base - 1000.0) * r3
    }
}

fn calc(st: &CalcState) {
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
    let [total, equip, external, r1, r2, r3] = parts.map(|p| p.unwrap_or_default());
    // 费率按小数传 core（界面输入为百分数）
    let indirect = indirect_cost::calculate_max_indirect_cost(
        total, equip, external, r1 / 100.0, r2 / 100.0, r3 / 100.0,
    );
    let direct = total - indirect;
    let base = direct - equip - external;
    st.result.set(Some(CalcResult {
        indirect,
        direct,
        base,
        tiered: tier_indirect(base, r1 / 100.0, r2 / 100.0, r3 / 100.0),
    }));
}

/// 数字输入框：标签在上、input 在下，吃掉所在列宽。
fn num_field(
    label: &'static str,
    placeholder: &'static str,
    value: Signal<String>,
) -> impl IntoElement {
    view()
        .flex_1()
        .min_w(px(0.0))
        .gap_1()
        .child(
            text(label)
                .text_size(px(12.5))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            input()
                .value(move || value.get().clone())
                .on_change(move |t: &str| value.set(t.to_string()))
                .placeholder(placeholder)
                .keyboard_type(KeyboardType::NumbersAndPunctuation)
                .flex_1()
                .min_w(px(0.0))
                .px_2()
                .py(px(6.0))
                .rounded(move || theme().radius)
                .border(px(1.0))
                .border_color(move || theme().input)
                .text_color(move || theme().foreground)
                .bg(move || theme().background),
        )
}

/// 结果区一行：左标签右值。
fn result_row(label: &'static str, value: impl Fn() -> String + 'static) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(text(value).text_size(px(13.5)))
}

fn calculator_view(st: CalcState) -> AnyElement {
    let run = {
        let st = st.clone();
        move || calc(&st)
    };
    let view_st = st.clone();

    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_4()
        .child(
            ui::card()
                .p_4()
                .gap_3()
                .child(
                    text("输入参数")
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    view()
                        .flex_row()
                        .gap_3()
                        .child(num_field("总经费（万元）:", "如 600", st.total.clone()))
                        .child(num_field("设备费（万元）:", "如 100", st.equip.clone()))
                        .child(num_field(
                            "外部协作费（万元）:",
                            "如 20",
                            st.external.clone(),
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .gap_3()
                        .child(num_field("500万元以下比例（%）:", "20", st.rate1.clone()))
                        .child(num_field("500-1000万元比例（%）:", "15", st.rate2.clone()))
                        .child(num_field("1000万元以上比例（%）:", "13", st.rate3.clone())),
                )
                .child(
                    text("费率阶梯按金额分段（≤500 万 / 500–1000 万 / >1000 万），与项目年份无关；算法为二分法：求满足「直接经费 + 间接经费 ≤ 总经费」的最大间接经费（收敛精度 0.01 万元）。")
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(ui::primary_button("计算最大间接经费", run)),
        )
        .child(ui::card().p_4().gap_2().child(dynamic(move || {
            if let Some(msg) = view_st.error.get() {
                return view()
                    .gap_2()
                    .child(
                        text("错误")
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        text(msg)
                            .text_size(px(13.5))
                            .text_color(move || theme().destructive),
                    )
                    .into_element();
            }
            match view_st.result.get() {
                Some(r) => {
                    let (ind, dir, base, tier) = (r.indirect, r.direct, r.base, r.tiered);
                    view()
                        .gap_2()
                        .child(
                            text("计算结果")
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(result_row("最大可列间接经费", move || {
                            format!("{:.2} 万元", ind)
                        }))
                        .child(result_row("对应直接经费（总经费 − 间接经费）", move || {
                            format!("{:.2} 万元", dir)
                        }))
                        .child(result_row(
                            "间接经费计费基数（直接经费 − 设备费 − 外协费）",
                            move || format!("{:.2} 万元", base),
                        ))
                        .child(result_row("阶梯费率核算（校验）", move || {
                            format!("{:.2} 万元（与二分结果差 {:.2}）", tier, (tier - ind).abs())
                        }))
                        .into_element()
                }
                None => text("点击「计算最大间接经费」查看结果")
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground)
                    .into_element(),
            }
        })))
        .into_element()
}

// ═══════════════════════════════ 树形列表工具 ═══════════════════════════════

/// 树节点（对齐 core TreeListNode 的 name/children，另带稳定 id 作行键，
/// 使重命名/局部改动不引发整行重建丢焦点）。
#[derive(Clone, PartialEq, Debug)]
struct Node {
    id: u64,
    name: String,
    children: Vec<Node>,
}

/// 树工具控件集（信号打包，逐层传递）。
#[derive(Clone)]
struct TreeCtl {
    tree: Signal<Vec<Node>>,
    selected: Signal<Option<u64>>,
    collapsed: Signal<Vec<u64>>,
    counter: Arc<AtomicU64>,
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

/// 找节点所在兄弟数组及其下标（同级插入/根判定用）。
fn locate<'a>(nodes: &'a mut Vec<Node>, id: u64) -> Option<(usize, &'a mut Vec<Node>)> {
    if has_id(nodes, id) {
        let idx = nodes.iter().position(|n| n.id == id).unwrap();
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

fn create_root(ctl: &TreeCtl) {
    let node = blank_node(ctl, "请输入项目名称");
    ctl.tree.update(|roots| roots.push(node));
}

fn add_sibling(ctl: &TreeCtl) {
    let Some(id) = ctl.selected.get() else { return };
    if has_id(&ctl.tree.get(), id) {
        return; // 旧页：根节点不可加同级
    }
    let node = blank_node(ctl, "请输入此级名称");
    ctl.tree.update(|roots| {
        if let Some((idx, siblings)) = locate(roots, id) {
            siblings.insert(idx + 1, node);
        }
    });
}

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

fn delete_selected(ctl: &TreeCtl) {
    let Some(id) = ctl.selected.get() else { return };
    ctl.tree.update(|roots| {
        let root_level = roots.iter().any(|n| n.id == id);
        if root_level {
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
        .map(|n| Node {
            id: next_id(ctl),
            name: n.name,
            children: to_nodes(ctl, n.children),
        })
        .collect()
}

/// 本地树 → core 树（导出）。
fn to_core(nodes: Vec<Node>) -> Vec<TreeListNode> {
    nodes
        .into_iter()
        .map(|n| TreeListNode {
            name: n.name,
            children: to_core(n.children),
        })
        .collect()
}

fn import_tree(ctl: TreeCtl, error: Signal<Option<String>>) {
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
                let Some(path) = paths.first() else { return };
                match tree_list::parse_tree_list_json(path) {
                    Ok(list) => {
                        ctl.tree.set(to_nodes(&ctl, list));
                        ctl.selected.set(None);
                        ctl.collapsed.set(Vec::new());
                        error.set(None);
                    }
                    Err(e) => error.set(Some(format!("导入文件时发生错误：{e}"))),
                }
            }
            Ok(None) => {}
            Err(e) => error.set(Some(format!("导入文件时发生错误：{e}"))),
        }
    });
}

fn export_tree(ctl: &TreeCtl, error: Signal<Option<String>>) {
    let roots = to_core(ctl.tree.get());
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
                // 按扩展名判定格式，无扩展名/未知 → xlsx（对齐旧页）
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
                    Ok(()) => error.set(None),
                    Err(e) => error.set(Some(format!("导出失败：{e}"))),
                }
            }
            Ok(None) => {}
            Err(e) => error.set(Some(format!("导出失败：{e}"))),
        }
    });
}

/// 工具按钮（带禁用态；样式对齐 ui.rs 的主/次按钮）。
fn tool_button<M>(
    label: &'static str,
    primary: bool,
    disabled: impl IntoProp<bool, M>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .disabled(disabled)
        .px(px(12.0))
        .py(px(7.0))
        .rounded(move || theme().radius)
        .bg(move || {
            if primary { theme().primary } else { theme().secondary }
        })
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .active(|s| s.opacity(0.8))
        .on_press(on_press)
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || {
                    if primary { theme().primary_foreground } else { theme().secondary_foreground }
                }),
        )
}

/// 危险按钮（删除该级）。
fn danger_tool_button<M>(
    label: &'static str,
    disabled: impl IntoProp<bool, M>,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .disabled(disabled)
        .px(px(12.0))
        .py(px(7.0))
        .rounded(move || theme().radius)
        .bg(move || theme().destructive)
        .active(|s| s.opacity(0.85))
        .on_press(on_press)
        .child(text(label).text_size(px(13.0)).text_color(hsla(1.0, 1.0, 1.0, 1.0)))
}

/// 一行树节点 + 其子树（折叠时子树移出视图）。行键 = 节点稳定 id。
fn node_row(item: ReadSignal<Node>, depth: usize, ctl: TreeCtl) -> AnyElement {
    let TreeCtl { selected, collapsed, .. } = ctl.clone();
    let id = item.get().id;

    let ctl_press = ctl.clone();
    let disclosure = view()
        .w(px(20.0))
        .flex_shrink_0()
        .items_center()
        .cursor_pointer()
        .on_press(move || toggle_collapsed(&ctl_press, id))
        .child(
            text(move || {
                if item.get().children.is_empty() {
                    "　".to_string()
                } else if collapsed.get().contains(&id) {
                    "▸".to_string()
                } else {
                    "▾".to_string()
                }
            })
            .text_size(px(12.0))
            .text_color(move || theme().muted_foreground),
        );

    let ctl_rename = ctl.clone();
    let row = view()
        .flex_row()
        .items_center()
        .gap_1()
        .h(px(32.0))
        .pl(px(8.0 + depth as f32 * 26.0))
        .pr(px(8.0))
        .rounded(move || theme().radius)
        .bg(move || {
            if selected.get() == Some(id) { theme().accent } else { theme().card }
        })
        .hover(|s| s.bg(move || theme().accent.opacity(0.55)))
        .on_press(move || selected.set(Some(id)))
        .child(disclosure)
        .child(
            input()
                .value(move || item.get().name.clone())
                .on_change(move |t: &str| rename(&ctl_rename, id, t.to_string()))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(13.5))
                .text_color(move || theme().foreground),
        );

    let ctl_children = ctl.clone();
    view()
        .gap(px(2.0))
        .child(row)
        .child(when(
            move || !collapsed.get().contains(&id),
            move || {
                let ctl = ctl_children.clone();
                each(
                    move || item.get().children.clone(),
                    |n: &Node| n.id,
                    move |child: ReadSignal<Node>, _i| node_row(child, depth + 1, ctl.clone()),
                )
            },
        ))
        .into_element()
}

/// 树工具主体。
fn tree_view(
    ctl: TreeCtl,
    error: Signal<Option<String>>,
    multi_open: Signal<bool>,
    multi_text: Signal<String>,
) -> AnyElement {
    // 按钮禁用态（reactive 闭包，每个用独立克隆）
    let disabled_sibling = {
        let c = ctl.clone();
        move || match c.selected.get() {
            None => true,
            Some(id) => has_id(&c.tree.get(), id),
        }
    };
    let disabled_need_sel = {
        let c = ctl.clone();
        move || c.selected.get().is_none()
    };
    let disabled_need_sel2 = {
        let c = ctl.clone();
        move || c.selected.get().is_none()
    };
    let disabled_delete = {
        let c = ctl.clone();
        move || match c.selected.get() {
            None => true,
            Some(id) => {
                let roots = c.tree.get();
                has_id(&roots, id) && roots.len() <= 1
            }
        }
    };

    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        // 工具条
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_wrap()
                .child(tool_button("创建项目", true, false, {
                    let c = ctl.clone();
                    move || create_root(&c)
                }))
                .child(tool_button("增加同级", false, disabled_sibling, {
                    let c = ctl.clone();
                    move || add_sibling(&c)
                }))
                .child(tool_button("增加子级", false, disabled_need_sel, {
                    let c = ctl.clone();
                    move || add_child(&c)
                }))
                .child(tool_button("多个子级", false, disabled_need_sel2, {
                    let c = ctl.clone();
                    move || {
                        if c.selected.get().is_some() {
                            multi_text.set(String::new());
                            multi_open.set(true);
                        }
                    }
                }))
                .child(danger_tool_button("删除该级", disabled_delete, {
                    let c = ctl.clone();
                    move || delete_selected(&c)
                }))
                .child(view().flex_1())
                .child(tool_button("导入", false, false, {
                    let c = ctl.clone();
                    move || import_tree(c.clone(), error)
                }))
                .child(tool_button("导出", true, false, {
                    let c = ctl.clone();
                    move || export_tree(&c, error)
                })),
        )
        // 错误/提示（对齐旧页 placeholder-card 红字）
        .child(when(move || error.get().is_some(), move || {
            let msg = error.get().unwrap_or_default();
            view()
                .p_3()
                .rounded(move || theme().radius)
                .bg(move || theme().card)
                .border(px(1.0))
                .border_color(move || theme().border)
                .child(
                    text(msg)
                        .text_size(px(13.0))
                        .text_color(move || theme().destructive),
                )
        }))
        // 树
        .child(
            ui::card()
                .flex_1()
                .min_h(px(0.0))
                .overflow_hidden()
                .child(
                    text("名称")
                        .px_3()
                        .py_2()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground),
                )
                .child({
                    let d_ctl = ctl.clone();
                    scroll()
                        .flex_1()
                        .min_h(px(0.0))
                        .px_1()
                        .pb_2()
                        .child(dynamic(move || {
                            let t = d_ctl.clone();
                            if t.tree.get().is_empty() {
                                return view()
                                    .items_center()
                                    .py(px(32.0))
                                    .child(
                                        text("暂无项目，点击「创建项目」开始")
                                            .text_size(px(13.0))
                                            .text_color(move || theme().muted_foreground),
                                    )
                                    .into_element();
                            }
                            let items_ctl = t.clone();
                            let rows_ctl = t.clone();
                            each(
                                move || items_ctl.tree.get(),
                                |n: &Node| n.id,
                                move |item: ReadSignal<Node>, _i| {
                                    node_row(item, 0, rows_ctl.clone())
                                },
                            )
                        }))
                }),
        )
        // 多个子级（批量）弹窗（对齐旧页 MultiChildDialog）
        .child(when(multi_open, {
            let ctl = ctl.clone();
            move || {
                let ctl_ok = ctl.clone();
                dialog()
                    .animation(ModalAnimation::Fade)
                    .on_cancel(move || multi_open.set(false))
                    .flex_1()
                    .child(
                        view()
                            .absolute()
                            .inset_0()
                            .bg(rgba(0x00000066))
                            .on_press(move || multi_open.set(false)),
                    )
                    .child(
                        view()
                            .m(auto())
                            .w(px(430.0))
                            .gap_3()
                            .p_5()
                            .rounded(move || theme().radius)
                            .border(px(1.0))
                            .border_color(move || theme().border)
                            .bg(move || theme().card)
                            .child(
                                text("添加多个标题")
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(
                                text("每行一个标题，确定后作为子级批量添加：")
                                    .text_size(px(12.5))
                                    .text_color(move || theme().muted_foreground),
                            )
                            .child(
                                input()
                                    .value(move || multi_text.get().clone())
                                    .on_change(move |t: &str| multi_text.set(t.to_string()))
                                    .multiline(true)
                                    .placeholder("标题1\n标题2\n标题3")
                                    .h(px(180.0))
                                    .w_full()
                                    .p_2()
                                    .rounded(move || theme().radius)
                                    .border(px(1.0))
                                    .border_color(move || theme().input)
                                    .text_color(move || theme().foreground)
                                    .bg(move || theme().background),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .justify_end()
                                    .gap_2()
                                    .child(ui::ghost_button("取消", {
                                        let mo = multi_open;
                                        move || mo.set(false)
                                    }))
                                    .child(ui::primary_button("确定", move || {
                                        let titles: Vec<String> = multi_text
                                            .get()
                                            .split('\n')
                                            .map(|s| s.trim().to_string())
                                            .filter(|s| !s.is_empty())
                                            .collect();
                                        multi_open.set(false);
                                        if !titles.is_empty() {
                                            add_children(&ctl_ok, titles);
                                        }
                                    })),
                            ),
                    )
            }
        }))
        .into_element()
}

// ═══════════════════════════════════ 页面根 ═══════════════════════════════════

/// Tab 按钮（选中态 = primary 底）。
fn tab_button(label: &'static str, want: Tab, tab: Signal<Tab>) -> impl IntoElement {
    button()
        .px(px(14.0))
        .py(px(8.0))
        .rounded(move || theme().radius)
        .bg(move || {
            if tab.get() == want { theme().primary } else { theme().secondary }
        })
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .active(|s| s.opacity(0.8))
        .on_press(move || tab.set(want))
        .child(
            text(label)
                .text_size(px(13.5))
                .text_color(move || {
                    if tab.get() == want { theme().primary_foreground } else { theme().secondary_foreground }
                }),
        )
}

/// 小工具页根组件。
#[component]
pub fn Page() -> impl IntoElement {
    let tab = signal(Tab::Calc);

    // 计算器状态（默认费率对齐旧页 20 / 15 / 13）
    let calc_state = CalcState {
        total: signal(String::new()),
        equip: signal(String::new()),
        external: signal(String::new()),
        rate1: signal("20".to_string()),
        rate2: signal("15".to_string()),
        rate3: signal("13".to_string()),
        result: signal(None),
        error: signal(None),
    };

    // 树工具状态（常驻：切 Tab 不清空内存树）
    let tree_ctl = TreeCtl {
        tree: signal(Vec::new()),
        selected: signal(None),
        collapsed: signal(Vec::new()),
        counter: Arc::new(AtomicU64::new(0)),
    };
    let tree_error = signal(None::<String>);
    let multi_open = signal(false);
    let multi_text = signal(String::new());

    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(ui::page_header("小工具", "间接经费计算器与树形列表工具"))
                .child(view().flex_1())
                .child(tab_button("间接经费计算器", Tab::Calc, tab))
                .child(tab_button("树形列表工具", Tab::Tree, tab)),
        )
        .child(dynamic(move || {
            match tab.get() {
                Tab::Calc => calculator_view(calc_state.clone()),
                Tab::Tree => {
                    tree_view(tree_ctl.clone(), tree_error, multi_open, multi_text)
                }
            }
        }))
        .child(
            text("© Likang")
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
}
