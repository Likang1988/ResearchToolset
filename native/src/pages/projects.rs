//! 项目清单：列表（8 列 + 勾选列）、列头排序、右键复制/编辑、新增/编辑弹窗、
//! 级联删除、JSON 导入（财务编号重复可覆盖重试）/导出。
//!
//! 行为规格 = 旧 React 页 `src/pages/ProjectListPage.tsx`；数据直调
//! `research_toolset_core::services::project`（写操作后 `state::refresh()`）。

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use nsh_base::{alert_dialog, button, dialog, input, theme};
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;

use research_toolset_core::attachments;
use research_toolset_core::models::Project;
use research_toolset_core::services::project::{self, ProjectNew};

use crate::state::{self, AppCtx};
use crate::ui;

// ─────────────────────────────────────────────────────────────────────────────
// 列定义与排序键
// ─────────────────────────────────────────────────────────────────────────────

/// 表格列（顺序即显示顺序）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Col {
    Name,
    FinancialCode,
    ProjectCode,
    ProjectType,
    Leader,
    DateRange,
    TotalBudget,
    Director,
}

const COLS: [Col; 8] = [
    Col::Name,
    Col::FinancialCode,
    Col::ProjectCode,
    Col::ProjectType,
    Col::Leader,
    Col::DateRange,
    Col::TotalBudget,
    Col::Director,
];

impl Col {
    fn label(self) -> &'static str {
        match self {
            Col::Name => "项目名称",
            Col::FinancialCode => "财务编号",
            Col::ProjectCode => "项目编号",
            Col::ProjectType => "项目类别",
            Col::Leader => "负责人",
            Col::DateRange => "起止日期",
            Col::TotalBudget => "总经费(万元)",
            Col::Director => "总监",
        }
    }

    fn width(self) -> f32 {
        match self {
            Col::Name => 190.0,
            Col::FinancialCode => 110.0,
            Col::ProjectCode => 110.0,
            Col::ProjectType => 140.0,
            Col::Leader => 90.0,
            Col::DateRange => 190.0,
            Col::TotalBudget => 120.0,
            Col::Director => 90.0,
        }
    }

    /// 数字列右对齐，其余居中（对齐旧页 COLUMNS 的 align）。
    fn align(self) -> &'static str {
        match self {
            Col::TotalBudget => "right",
            _ => "center",
        }
    }
}

/// 列头排序状态（简单实现：本地按当前排序键 sort）。
#[derive(Clone, Copy, PartialEq)]
struct Sort {
    col: Col,
    asc: bool,
}

// ─────────────────────────────────────────────────────────────────────────────
// 行视图模型（Project 去掉 Option/None 差异，便于 each 的 PartialEq 约束）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq, Default)]
struct Row {
    id: i64,
    name: String,
    financial_code: String,
    project_code: String,
    project_type: String,
    leader: String,
    start_date: String,
    end_date: String,
    total_budget: Option<f64>,
    director: String,
}

const DASH: &str = "—";

impl Row {
    fn of(p: &Project) -> Row {
        Row {
            id: p.id,
            name: p.name.clone(),
            financial_code: p.financial_code.clone().unwrap_or_default(),
            project_code: p.project_code.clone().unwrap_or_default(),
            project_type: p.project_type.clone().unwrap_or_default(),
            leader: p.leader.clone().unwrap_or_default(),
            start_date: p.start_date.clone().unwrap_or_default(),
            end_date: p.end_date.clone().unwrap_or_default(),
            total_budget: p.total_budget,
            director: p.director.clone().unwrap_or_default(),
        }
    }

    /// 单元格显示文本（空值 → “—”，金额两位小数，起止日期合成一列）。
    fn text(&self, col: Col) -> String {
        match col {
            Col::Name => or_dash(&self.name),
            Col::FinancialCode => or_dash(&self.financial_code),
            Col::ProjectCode => or_dash(&self.project_code),
            Col::ProjectType => or_dash(&self.project_type),
            Col::Leader => or_dash(&self.leader),
            Col::DateRange => match (self.start_date.is_empty(), self.end_date.is_empty()) {
                (true, true) => DASH.to_string(),
                (true, false) => format!("~ {}", self.end_date),
                (false, true) => format!("{} ~", self.start_date),
                (false, false) => format!("{} ~ {}", self.start_date, self.end_date),
            },
            Col::TotalBudget => match self.total_budget {
                Some(v) => format!("{v:.2}"),
                None => DASH.to_string(),
            },
            Col::Director => or_dash(&self.director),
        }
    }

    /// 排序用的原始文本（金额列单独按数值比）。
    fn key(&self, col: Col) -> String {
        match col {
            Col::Name => self.name.clone(),
            Col::FinancialCode => self.financial_code.clone(),
            Col::ProjectCode => self.project_code.clone(),
            Col::ProjectType => self.project_type.clone(),
            Col::Leader => self.leader.clone(),
            Col::DateRange => self.start_date.clone(),
            Col::TotalBudget => String::new(),
            Col::Director => self.director.clone(),
        }
    }

    /// 右键「复制整行」的整行文本：8 列制表符分隔，可直接粘进表格软件。
    fn line_text(&self) -> String {
        COLS.iter()
            .map(|c| {
                let t = self.text(*c);
                if t == DASH { String::new() } else { t }
            })
            .collect::<Vec<_>>()
            .join("\t")
    }
}

fn or_dash(s: &str) -> String {
    if s.is_empty() { DASH.to_string() } else { s.to_string() }
}

fn sort_rows(mut rows: Vec<Row>, sort: Sort) -> Vec<Row> {
    rows.sort_by(|a, b| {
        let ord = if sort.col == Col::TotalBudget {
            match (a.total_budget, b.total_budget) {
                (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            }
        } else {
            a.key(sort.col).cmp(&b.key(sort.col))
        };
        if sort.asc { ord } else { ord.reverse() }
    });
    rows
}

// ─────────────────────────────────────────────────────────────────────────────
// 表单字段信号（弹窗受控值）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
struct FormSignals {
    name: Signal<String>,
    financial_code: Signal<String>,
    project_code: Signal<String>,
    project_type: Signal<String>,
    start_date: Signal<String>,
    end_date: Signal<String>,
    total_budget: Signal<String>,
    director: Signal<String>,
}

impl FormSignals {
    /// 在组件内创建（挂在组件 owner 上）。
    fn new() -> Self {
        FormSignals {
            name: signal(String::new()),
            financial_code: signal(String::new()),
            project_code: signal(String::new()),
            project_type: signal(String::new()),
            start_date: signal(String::new()),
            end_date: signal(String::new()),
            total_budget: signal(String::new()),
            director: signal(String::new()),
        }
    }

    fn set_all(&self, row: Option<&Row>) {
        let empty = Row::default();
        let row = row.unwrap_or(&empty);
        self.name.set(row.name.clone());
        self.financial_code.set(row.financial_code.clone());
        self.project_code.set(row.project_code.clone());
        self.project_type.set(row.project_type.clone());
        self.start_date.set(row.start_date.clone());
        self.end_date.set(row.end_date.clone());
        self.total_budget.set(
            row.total_budget
                .map(|v| format!("{v}"))
                .unwrap_or_default(),
        );
        self.director.set(row.director.clone());
    }

    fn text(&self, field: Signal<String>) -> String {
        field.get_untracked().trim().to_string()
    }

    fn optional(&self, field: Signal<String>) -> Option<String> {
        let v = self.text(field);
        if v.is_empty() { None } else { Some(v) }
    }

    /// 组装 core 的写入结构：空串一律写 NULL，金额非法按 NULL（对齐旧页）。
    fn data(&self) -> ProjectNew {
        ProjectNew {
            name: self.text(self.name),
            financial_code: self.optional(self.financial_code),
            project_code: self.optional(self.project_code),
            project_type: self.optional(self.project_type),
            start_date: self.optional(self.start_date),
            end_date: self.optional(self.end_date),
            total_budget: self.text(self.total_budget).parse::<f64>().ok(),
            director: self.optional(self.director),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 共享的控制器 / 环境（handler 里不依赖 use_context，直接持有 AppCtx）
// ─────────────────────────────────────────────────────────────────────────────

/// 列表数据（一次查询 + 本地排序）。
#[derive(Clone, PartialEq)]
struct TableData {
    rows: Vec<Row>,
    total: usize,
    error: Option<String>,
}

/// 右键菜单状态：目标行 id + 浮层坐标（root view 坐标）。
#[derive(Clone, Copy, PartialEq)]
struct MenuState {
    id: i64,
    x: f32,
    y: f32,
}

#[derive(Clone)]
struct Ctl {
    ctx: AppCtx,
    /// 操作提示（成功/校验提示，与错误横幅分开）。
    note: Signal<Option<SharedString>>,
    /// 导入/导出进行中。
    busy: Signal<bool>,
}

impl Ctl {
    /// 写库成功：版本号 +1，全体 computed 失效重查（等价 state::refresh()）。
    fn refresh(&self) {
        self.ctx.version.update(|v| *v += 1);
    }

    fn fail(&self, msg: impl Into<String>) {
        self.ctx.error.set(Some(msg.into().into()));
    }

    fn note(&self, msg: impl Into<String>) {
        self.note.set(Some(msg.into().into()));
    }

    fn busy(&self, busy: bool) {
        self.busy.set(busy);
    }
}

#[derive(Clone)]
struct Env {
    checked: Signal<Vec<i64>>,
    sort: Signal<Sort>,
    menu: Signal<Option<MenuState>>,
    editing: Signal<Option<i64>>,
    form_open: Signal<bool>,
    form_error: Signal<Option<String>>,
    form: FormSignals,
    table: Memo<TableData>,
    ctl: Ctl,
}

impl Env {
    /// 勾选且在当前列表中出现的项目 id（按表格顺序）。
    fn selected_ids(&self) -> Vec<i64> {
        let checked = self.checked.get_untracked();
        let data = self.table.get_untracked();
        data.rows
            .iter()
            .filter(|r| checked.contains(&r.id))
            .map(|r| r.id)
            .collect()
    }

    fn row_of(&self, id: i64) -> Option<Row> {
        self.table
            .get_untracked()
            .rows
            .into_iter()
            .find(|r| r.id == id)
    }

    fn set_checked(&self, ids: Vec<i64>) {
        self.checked.set(ids);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 页面
// ─────────────────────────────────────────────────────────────────────────────

#[component]
pub fn Page() -> impl IntoElement {
    let checked = signal(Vec::<i64>::new());
    let sort = signal(Sort {
        col: Col::Name,
        asc: true,
    });
    let menu = signal(None::<MenuState>);
    let editing = signal(None::<i64>);
    let form_open = signal(false);
    let form_error = signal(None::<String>);
    let form = FormSignals::new();
    let ctl = Ctl {
        ctx: state::ctx(),
        note: signal(None::<SharedString>),
        busy: signal(false),
    };

    // computed 加载 list_projects：订阅数据版本，写库后自动重查。
    let table = computed(move || {
        state::touch();
        let loaded = state::db().with(|c| {
            project::list_projects(c)
                .map(|list| list.iter().map(Row::of).collect::<Vec<Row>>())
                .map_err(|e| e.to_string())
        });
        match loaded {
            Ok(rows) => {
                let total = rows.len();
                let rows = sort_rows(rows, sort.get());
                TableData {
                    rows,
                    total,
                    error: None,
                }
            }
            Err(e) => TableData {
                rows: Vec::new(),
                total: 0,
                error: Some(e),
            },
        }
    });

    let env = Env {
        checked,
        sort,
        menu,
        editing,
        form_open,
        form_error,
        form,
        table,
        ctl,
    };

    let add_env = env.clone();
    let import_env = env.clone();
    let export_env = env.clone();
    let refresh_ctl = env.ctl.clone();
    let all_env = env.clone();
    let form_env = env.clone();
    let menu_env = env.clone();
    let menu_state = menu;

    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        // ── 顶部工具栏 ──
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(summary(all_env.clone()))
                .child(view().flex_1())
                .child(
                    ui::primary_button("新增项目", move || {
                        open_form(&add_env, None);
                    }),
                )
                .child(tool_button(
                    &env,
                    "导入 JSON",
                    Tone::Secondary,
                    Box::new(move |e| start_import(e)),
                    move || import_env.ctl.busy.get(),
                ))
                .child(tool_button(
                    &env,
                    "导出选中 JSON",
                    Tone::Secondary,
                    Box::new(move |e| start_export(e)),
                    move || export_env.ctl.busy.get(),
                ))
                .child(tool_button(
                    &env,
                    "删除选中",
                    Tone::Danger,
                    Box::new(move |e| ask_delete(e)),
                    move || false,
                ))
                .child(tool_button(
                    &env,
                    "刷新",
                    Tone::Secondary,
                    Box::new(move |_| refresh_ctl.refresh()),
                    move || false,
                )),
        )
        .child(operation_line(env.ctl.clone()))
        // ── 表格 ──
        .child(
            ui::card()
                .flex_1()
                .min_h(px(0.0))
                .overflow_hidden()
                .child(header_row(all_env.clone()))
                .child(
                    scroll()
                        .flex_1()
                        .min_h(px(0.0))
                        .child(table_body(all_env.clone())),
                ),
        )
        // ── 新增/编辑弹窗 ──
        .child(when(form_open, move || form_dialog(form_env.clone())))
        // ── 行右键菜单 ──
        .child(when(move || menu_state.get().is_some(), move || {
            match menu_state.get_untracked() {
                Some(state) => row_menu(menu_env.clone(), state),
                None => view().into_element(),
            }
        }))
}

/// 工具栏左侧计数（响应式）。
fn summary(env: Env) -> impl IntoElement {
    dynamic(move || {
        let data = env.table.get();
        let sel = env.checked.get().len();
        text(format!("共 {} 个项目，已勾选 {} 项", data.total, sel))
            .text_size(px(13.0))
            .text_color(move || theme().muted_foreground)
            .into_element()
    })
}

/// 操作提示行（导入中/成功提示/删除提示）。
fn operation_line(ctl: Ctl) -> impl IntoElement {
    dynamic(move || match (ctl.busy.get(), ctl.note.get()) {
        (true, _) => text("处理中…")
            .text_size(px(12.5))
            .text_color(move || theme().muted_foreground)
            .into_element(),
        (false, Some(msg)) => text(msg)
            .text_size(px(12.5))
            .text_color(move || theme().muted_foreground)
            .into_element(),
        (false, None) => view().into_element(),
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// 表头 / 表体
// ─────────────────────────────────────────────────────────────────────────────

fn header_row(env: Env) -> impl IntoElement {
    let all_env = env.clone();
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px(px(12.0))
        .py(px(8.0))
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .child(select_all_box(all_env))
        .child(COLS.map(|col| header_cell(env.clone(), col)))
}

fn header_cell(env: Env, col: Col) -> impl IntoElement {
    let align = col.align();
    let sort_state = env.sort;
    button()
        .w(px(col.width()))
        .flex_shrink(0.0)
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .justify_start()
        .hover(|s| s.bg(move || theme().accent))
        .on_press(move || {
            sort_state.update(|s| {
                if s.col == col {
                    s.asc = !s.asc;
                } else {
                    s.col = col;
                    s.asc = true;
                }
            });
        })
        .child(
            text(col.label())
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().muted_foreground)
                .when_align(align),
        )
        .child(dynamic(move || match sort_state.get() {
            s if s.col == col => text(if s.asc { "▲" } else { "▼" })
                .text_size(px(10.0))
                .text_color(move || theme().primary)
                .into_element(),
            _ => view().w(px(0.0)).into_element(),
        }))
}

/// 表体：加载中/错误/空态/列表。
fn table_body(env: Env) -> impl IntoElement {
    dynamic(move || {
        let data = env.table.get();
        if let Some(error) = data.error {
            return view()
                .p_5()
                .child(
                    text(format!("加载项目失败：{error}"))
                        .text_size(px(13.5))
                        .text_color(move || theme().destructive),
                )
                .into_element();
        }
        if data.rows.is_empty() {
            return if data.total == 0 {
                ui::empty_state("暂无项目数据。点击「新增项目」创建第一个项目。").into_element()
            } else {
                ui::empty_state("无匹配项目").into_element()
            };
        }
        each(
            {
                let list_env = env.clone();
                move || list_env.table.get().rows
            },
            |row| row.id,
            {
                let row_env = env.clone();
                move |item, _index| body_row(item, row_env.clone())
            },
        )
    })
}

fn body_row(item: ReadSignal<Row>, env: Env) -> impl IntoElement {
    let row_env = env.clone();
    let box_env = env.clone();
    let checked = env.checked;
    let menu = env.menu;
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px(px(12.0))
        .py(px(8.0))
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .bg(move || {
            if checked.get().contains(&item.get().id) {
                theme().accent
            } else {
                theme().card
            }
        })
        .hover(|s| s.bg(move || theme().accent))
        // 整行左键 = 勾选/取消勾选（对齐旧页「点行选中」）
        .on_press(move || toggle_row(&row_env, item.get_untracked().id))
        .on_context_menu(move |e: &ContextMenuEvent| {
            menu.set(Some(MenuState {
                id: item.get_untracked().id,
                x: e.page_position.x.0,
                y: e.page_position.y.0,
            }));
        })
        .child(checkbox_cell(item, box_env))
        .child(COLS.map(move |col| {
            text(move || item.get().text(col))
                .text_size(px(13.5))
                .text_color(move || theme().foreground)
                .w(px(col.width()))
                .flex_shrink(0.0)
                .min_w(px(0.0))
                .truncate()
                .align_of(col.align())
                .into_element()
        }))
}

/// 勾选框（自绘：勾选态填 primary 底 + 勾号）。
fn checkbox_cell(item: ReadSignal<Row>, env: Env) -> impl IntoElement {
    let press_env = env.clone();
    let mark_env = env.clone();
    view()
        .w(px(28.0))
        .flex_shrink(0.0)
        .flex_row()
        .items_center()
        .justify_center()
        .on_press(move || toggle_row(&press_env, item.get_untracked().id))
        .child(dynamic(move || {
            let on = mark_env.checked.get().contains(&item.get().id);
            view()
                .size(px(16.0))
                .flex_shrink(0.0)
                .rounded(px(3.0))
                .border(px(1.0))
                .border_color(move || {
                    if on {
                        theme().primary
                    } else {
                        theme().input
                    }
                })
                .bg(move || if on { theme().primary } else { theme().card })
                .flex_row()
                .items_center()
                .justify_center()
                .child(when(on, move || {
                    text("✓")
                        .text_size(px(11.0))
                        .text_color(move || theme().primary_foreground)
                }))
        }))
}

/// 全选框（三态：未选/半选（横杠）/全选（勾号 + primary 底））。
fn select_all_box(env: Env) -> impl IntoElement {
    let press_env = env.clone();
    let mark_env = env.clone();
    view()
        .w(px(28.0))
        .flex_shrink(0.0)
        .flex_row()
        .items_center()
        .justify_center()
        .on_press(move || toggle_all(&press_env))
        .child(dynamic(move || {
            let data = mark_env.table.get();
            let checked = mark_env.checked.get();
            let selected = data
                .rows
                .iter()
                .filter(|r| checked.contains(&r.id))
                .count();
            let all = !data.rows.is_empty() && selected == data.rows.len();
            view()
                .size(px(16.0))
                .flex_shrink(0.0)
                .rounded(px(3.0))
                .border(px(1.0))
                .border_color(move || {
                    if selected > 0 {
                        theme().primary
                    } else {
                        theme().input
                    }
                })
                .bg(move || if all { theme().primary } else { theme().card })
                .flex_row()
                .items_center()
                .justify_center()
                .child(
                    text(if all {
                        "✓"
                    } else if selected > 0 {
                        "–"
                    } else {
                        ""
                    })
                    .text_size(px(11.0))
                    .text_color(move || theme().primary_foreground),
                )
        }))
}

// ─────────────────────────────────────────────────────────────────────────────
// 行右键菜单（浮层）
// ─────────────────────────────────────────────────────────────────────────────

fn row_menu(env: Env, state: MenuState) -> AnyElement {
    let copy_env = env.clone();
    let edit_env = env.clone();
    let backdrop_env = env.clone();
    overlay()
        .absolute()
        .inset(px(0.0))
        // 透明背板：点击任意处关闭菜单
        .child(
            view()
                .absolute()
                .inset(px(0.0))
                .bg(rgba(0x0000_0001))
                .on_press(move || backdrop_env.menu.set(None)),
        )
        .child(
            view()
                .absolute()
                .left(px(state.x.max(0.0)))
                .top(px(state.y.max(0.0)))
                .w(px(160.0))
                .p(px(4.0))
                .gap_1()
                .rounded(move || theme().radius)
                .border(px(1.0))
                .border_color(move || theme().border)
                .bg(move || theme().popover)
                .text_color(move || theme().popover_foreground)
                .shadow_lg()
                .child(menu_button("复制整行", move || {
                    let id = state.id;
                    match copy_env.row_of(id) {
                        Some(row) => {
                            let _ = set_clipboard(row.line_text());
                            copy_env.ctl.note("已复制整行内容到剪贴板");
                        }
                        None => copy_env.ctl.fail("该项目已不在列表中，请刷新后重试"),
                    }
                    copy_env.menu.set(None);
                }))
                .child(menu_button("编辑项目", move || {
                    edit_env.menu.set(None);
                    open_form(&edit_env, Some(state.id));
                })),
        )
        .into_element()
}

fn menu_button(label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    button()
        .w_full()
        .px(px(8.0))
        .py(px(6.0))
        .rounded(move || theme().radius)
        .text_left()
        .hover(|s| s.bg(move || theme().accent))
        .active(|s| s.opacity(0.85))
        .on_press(move || on_press())
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().popover_foreground),
        )
}

// ─────────────────────────────────────────────────────────────────────────────
// 新增 / 编辑弹窗
// ─────────────────────────────────────────────────────────────────────────────

fn form_dialog(env: Env) -> AnyElement {
    let title_env = env.clone();
    let close_env = env.clone();
    let save_env = env.clone();
    let cancel_env = env.clone();
    let error = env.form_error;
    let form = env.form;

    dialog()
        .animation(ModalAnimation::Fade)
        .close_on_escape(true)
        .close_on_backdrop_press(true)
        .on_cancel(move || env.form_open.set(false))
        .flex_1()
        .items_center()
        .justify_center()
        .child(
            view()
                .absolute()
                .inset(px(0.0))
                .bg(rgba(0x0000_0066))
                .on_press(move || close_env.form_open.set(false)),
        )
        .child(
            view()
                .w(px(640.0))
                .max_h(px(600.0))
                .p(px(20.0))
                .gap_3()
                .rounded(move || theme().radius)
                .border(px(1.0))
                .border_color(move || theme().border)
                .bg(move || theme().popover)
                .text_color(move || theme().popover_foreground)
                .shadow_lg()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            dynamic(move || {
                                text(if title_env.editing.get().is_some() {
                                    "编辑项目"
                                } else {
                                    "新增项目"
                                })
                                .text_size(px(18.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .into_element()
                            }),
                        )
                        .child(
                            button()
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(move || theme().radius)
                                .hover(|s| s.bg(move || theme().accent))
                                .on_press(move || env.form_open.set(false))
                                .child(
                                    text("✕")
                                        .text_size(px(14.0))
                                        .text_color(move || theme().muted_foreground),
                                ),
                        ),
                )
                .child(
                    scroll()
                        .flex_1()
                        .min_h(px(0.0))
                        .child(
                            view()
                                .gap_3()
                                .child(form_line(vec![(
                                    "项目名称 *",
                                    form.name,
                                    "必填，如：××基金面上项目",
                                )]))
                                .child(form_line(vec![
                                    ("财务编号", form.financial_code, "唯一，导入导出按它匹配"),
                                    ("项目编号", form.project_code, ""),
                                ]))
                                .child(form_line(vec![
                                    ("项目类别", form.project_type, "自由输入"),
                                    ("总经费(万元)", form.total_budget, "数字"),
                                ]))
                                .child(form_line(vec![
                                    ("开始日期", form.start_date, "YYYY-MM-DD"),
                                    ("结束日期", form.end_date, "YYYY-MM-DD"),
                                ]))
                                .child(form_line(vec![(
                                    "总监",
                                    form.director,
                                    "director 字段（旧页标为「负责人」）",
                                )])),
                        ),
                )
                .child(dynamic(move || match error.get() {
                    Some(msg) => text(msg)
                        .text_size(px(13.0))
                        .text_color(move || theme().destructive)
                        .into_element(),
                    None => view().into_element(),
                }))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .child(ui::ghost_button("取消", move || {
                            cancel_env.form_open.set(false);
                        }))
                        .child(ui::primary_button("保存", move || save_form(&save_env))),
                ),
        )
        .into_element()
}

/// 一行若干字段（每个均分宽度；label 为文本，hint 为空态占位提示）。
fn form_line(fields: Vec<(&'static str, Signal<String>, &'static str)>) -> impl IntoElement {
    view().flex_row().gap_3().child(fields.into_iter().map(|(label, value, hint)| {
        view()
            .flex_1()
            .min_w(px(0.0))
            .gap_1()
            .child(
                text(label)
                    .text_size(px(13.0))
                    .text_color(move || theme().muted_foreground),
            )
            .child(
                input()
                    .value(value)
                    .placeholder(hint)
                    .on_change(move |text: &str| value.set(text.to_string()))
                    .w_full()
                    .h(px(34.0))
                    .px(px(10.0))
                    .text_size(px(14.0))
                    .text_color(move || theme().foreground)
                    .bg(move || theme().card)
                    .rounded(move || theme().radius)
                    .border(px(1.0))
                    .border_color(move || theme().input),
            )
            .into_element()
    }))
}

// ─────────────────────────────────────────────────────────────────────────────
// 动作
// ─────────────────────────────────────────────────────────────────────────────

fn toggle_row(env: &Env, id: i64) {
    let mut ids = env.checked.get_untracked();
    match ids.iter().position(|x| *x == id) {
        Some(at) => {
            ids.remove(at);
        }
        None => ids.push(id),
    }
    env.set_checked(ids);
}

fn toggle_all(env: &Env) {
    let data = env.table.get_untracked();
    let checked = env.checked.get_untracked();
    let selected = data
        .rows
        .iter()
        .filter(|r| checked.contains(&r.id))
        .count();
    if data.rows.is_empty() || selected == data.rows.len() {
        env.set_checked(Vec::new());
    } else {
        env.set_checked(data.rows.iter().map(|r| r.id).collect());
    }
}

fn open_form(env: &Env, id: Option<i64>) {
    match id {
        None => {
            env.form.set_all(None);
            env.form_error.set(None);
            env.editing.set(None);
            env.form_open.set(true);
        }
        Some(id) => match env.row_of(id) {
            Some(row) => {
                env.form.set_all(Some(&row));
                env.form_error.set(None);
                env.editing.set(Some(id));
                env.form_open.set(true);
            }
            None => env.ctl.fail("该项目已不在列表中，请刷新后重试"),
        },
    }
}

/// 保存：校验必填名称 → add_project / update_project（core 内置操作日志）→ 刷新。
fn save_form(env: &Env) {
    if env.form.name.get_untracked().trim().is_empty() {
        env.form_error.set(Some("项目名称不能为空".to_string()));
        return;
    }
    let data = env.form.data();
    let editing = env.editing.get_untracked();
    let result = state::db().with(|c| match editing {
        None => project::add_project(c, data)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        Some(id) => project::update_project(c, id, data).map_err(|e| e.to_string()),
    });
    match result {
        Ok(()) => {
            env.form_open.set(false);
            env.ctl.refresh();
            env.ctl
                .note(if editing.is_some() { "项目已更新" } else { "项目已创建" });
        }
        Err(e) => env.ctl.fail(format!("保存项目失败：{e}")),
    }
}

/// 删除选中：alert_dialog 确认（注明级联范围）→ delete_project → 清附件。
fn ask_delete(env: Env) {
    let ids = env.selected_ids();
    if ids.is_empty() {
        env.ctl.note("请先勾选要删除的项目");
        return;
    }
    let answer = alert_dialog()
        .title("确认删除")
        .description(format!(
            "确定要删除勾选的 {} 个项目吗？\n此操作不可恢复，将级联删除各项目的预算、支出、甘特任务、文档、成果等所有关联数据，并清理其附件目录。",
            ids.len()
        ))
        .cancel("cancel", "取消")
        .destructive("delete", "确认删除")
        .show();
    spawn(async move {
        if answer
            .await
            .is_ok_and(|r| r.action.as_deref() == Some("delete"))
        {
            delete_many(&env, ids);
        }
    });
}

fn delete_many(env: &Env, ids: Vec<i64>) {
    let mut deleted = 0usize;
    let mut failed: Vec<String> = Vec::new();
    for id in ids.iter() {
        let result = state::db()
            .with(|c| project::delete_project(c, *id).map_err(|e| e.to_string()));
        // 附件清理在事务提交后执行，失败不回滚数据库（对齐 Tauri 壳）
        let _ = attachments::clean_project_attachments(state::db().root_dir(), *id);
        match result {
            Ok(()) => deleted += 1,
            Err(e) => failed.push(format!("#{id}：{e}")),
        }
    }
    let rest = env.checked.get_untracked();
    env.set_checked(
        rest.into_iter()
            .filter(|id| !ids.contains(id))
            .collect(),
    );
    env.ctl.refresh();
    if failed.is_empty() {
        env.ctl.note(format!("已删除 {deleted} 个项目及其关联数据"));
    } else {
        env.ctl.fail(format!("删除项目失败：{}", failed.join("；")));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// JSON 导入 / 导出
// ─────────────────────────────────────────────────────────────────────────────

/// 导入：选 .json → overwrite=false；错误串含 DUPLICATE_FINANCIAL_CODE 时
/// 弹覆盖确认，再 overwrite=true 重试（对齐 React 行为）。
fn start_import(env: Env) {
    let ctl = env.ctl.clone();
    let answer = pick_paths(
        OpenDialog::files()
            .filter(FileFilter::new("JSON", ["json"]))
            .title("导入项目数据"),
    );
    spawn(async move {
        match answer.await {
            Err(e) => ctl.fail(format!("选择导入文件失败：{e}")),
            Ok(None) => {}
            Ok(Some(paths)) => {
                if let Some(path) = paths.into_iter().next() {
                    ctl.busy(true);
                    import_one(&ctl, &path).await;
                    ctl.busy(false);
                }
            }
        }
    });
}

async fn import_one(ctl: &Ctl, path: &Path) {
    match run_import(path, false) {
        Ok(()) => finish_import(ctl, path, Ok(())),
        Err(e) if e.contains("DUPLICATE_FINANCIAL_CODE") => {
            let answer = alert_dialog()
                .title("项目已存在")
                .description(
                    "检测到相同财务编号的项目已存在，是否覆盖？\n注意：覆盖将删除原有的所有预算和支出数据！",
                )
                .close_on_escape(true)
                .close_on_backdrop_press(true)
                .cancel("cancel", "取消")
                .destructive("overwrite", "覆盖")
                .show();
            if answer
                .await
                .is_ok_and(|r| r.action.as_deref() == Some("overwrite"))
            {
                finish_import(ctl, path, run_import(path, true));
            }
        }
        Err(e) => ctl.fail(format!("导入项目数据失败：{e}")),
    }
}

fn run_import(path: &Path, overwrite: bool) -> Result<(), String> {
    let text = path.to_string_lossy().to_string();
    state::db().with(|c| {
        project::import_project_data(c, &text, overwrite)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
}

fn finish_import(ctl: &Ctl, path: &Path, result: Result<(), String>) {
    match result {
        Ok(()) => {
            ctl.refresh();
            ctl.note(format!(
                "项目数据导入成功：{}",
                path.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string())
            ));
        }
        Err(e) => ctl.fail(format!("导入项目数据失败：{e}")),
    }
}

/// 导出选中：pick_save_path 取目标文件 → 把 `export_project_data` 返回的 JSON
/// 文本写进去（core 返回的是 JSON 字符串，不是路径）。多选时在所选目录旁逐个落盘。
fn start_export(env: Env) {
    let ids = env.selected_ids();
    if ids.is_empty() {
        env.ctl.note("请先勾选要导出的项目");
        return;
    }
    let named: Vec<(i64, String)> = ids
        .iter()
        .filter_map(|id| env.row_of(*id).map(|r| (*id, r.name)))
        .collect();
    let ctl = env.ctl.clone();
    let default_name = format!("项目数据_{}.json", stamp());
    let answer = pick_save_path(
        SaveDialog::new()
            .file_name(default_name.clone())
            .filter(FileFilter::new("JSON", ["json"]))
            .title("导出项目数据"),
    );
    spawn(async move {
        ctl.busy(true);
        match answer.await {
            Err(e) => ctl.fail(format!("导出项目数据失败：{e}")),
            Ok(None) => {}
            Ok(Some(path)) => {
                let targets = export_targets(&path, &named);
                let mut done = 0usize;
                let mut failed: Vec<String> = Vec::new();
                for (id, target) in targets {
                    let json = state::db()
                        .with(|c| project::export_project_data(c, id).map_err(|e| e.to_string()));
                    match json {
                        Err(e) => failed.push(format!("#{id}：{e}")),
                        Ok(text) => match std::fs::write(&target, text) {
                            Ok(()) => done += 1,
                            Err(e) => {
                                failed.push(format!("{}：{e}", target.display()));
                            }
                        },
                    }
                }
                if done > 0 {
                    ctl.note(format!("项目数据已导出（{done} 个）"));
                }
                if !failed.is_empty() {
                    ctl.fail(format!("导出项目数据失败：{}", failed.join("；")));
                }
            }
        }
        ctl.busy(false);
    });
}

/// 单个项目写到用户选中的文件；多选时取选中文件的目录，首个保留所选文件名，
/// 其余按名称另存（`{主干名}_{名称}_{id}.json`），避免互相覆盖。
fn export_targets(picked: &Path, named: &[(i64, String)]) -> Vec<(i64, PathBuf)> {
    if named.len() <= 1 {
        return named.iter().map(|(id, _)| (*id, picked.to_path_buf())).collect();
    }
    let dir = picked.parent().map(PathBuf::from).unwrap_or_default();
    let stem = picked
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "项目数据".to_string());
    named
        .iter()
        .enumerate()
        .map(|(i, (id, name))| {
            let file = if i == 0 {
                picked
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| format!("{stem}.json"))
            } else {
                let safe = attachments::sanitize_filename(name);
                if safe.is_empty() {
                    format!("{stem}_{id}.json")
                } else {
                    format!("{stem}_{safe}_{id}.json")
                }
            };
            (*id, dir.join(file))
        })
        .collect()
}

fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d_%H%M%S").to_string()
}

// ─────────────────────────────────────────────────────────────────────────────
// 按钮与样式小工具（本页自用）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
enum Tone {
    Secondary,
    Danger,
}

fn tool_button(
    env: &Env,
    label: &'static str,
    tone: Tone,
    action: Box<dyn Fn(Env) + 'static>,
    busy: impl Fn() -> bool + 'static,
) -> impl IntoElement {
    let env = env.clone();
    button()
        .px(px(12.0))
        .py(px(7.0))
        .rounded(move || theme().radius)
        .flex_row()
        .items_center()
        .bg(move || match tone {
            Tone::Secondary => theme().secondary,
            Tone::Danger => theme().destructive,
        })
        .border(px(1.0))
        .border_color(move || theme().border)
        .disabled(move || busy())
        .active(|s| s.opacity(0.85))
        .on_press(move || action(env.clone()))
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || match tone {
                    Tone::Secondary => theme().secondary_foreground,
                    Tone::Danger => AdaptiveColor::from(hsla(1.0, 1.0, 1.0, 1.0)),
                }),
        )
}

/// 文本对齐（列头/单元格共用）。
trait AlignExt: Sized {
    fn align_of(self, align: &str) -> Self;
    fn when_align(self, align: &str) -> Self;
}

impl AlignExt for Text {
    fn align_of(self, align: &str) -> Self {
        match align {
            "right" => self.text_right(),
            "center" => self.text_center(),
            _ => self.text_left(),
        }
    }

    fn when_align(self, align: &str) -> Self {
        self.align_of(align)
    }
}
