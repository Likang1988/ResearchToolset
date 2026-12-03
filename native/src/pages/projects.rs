//! 项目清单页（旧 React ProjectListPage.tsx 逐条复刻）。
//!
//! 工具栏（共 N 个项目 | 新增/编辑/删除）→ 筛选行（关键词/类别/开始日期范围/重置 + 右对齐
//! 导入/导出）→ 表格（40px 单选 radio + 财务编号/项目名称/项目编号/项目类别/开始/结束/
//! 总经费(万元)右对齐/负责人；空值「—」；行点击选中高亮；单元格右键=复制该单元格）。
//! 弹窗复刻：表单（两列 8 字段+校验）、覆盖导入确认、删除级联确认；alert 用原生提示框。
//! 日期默认=数据 min/max（只回填一次），空库兜底 2020-01-01~今天。

use std::path::PathBuf;
use std::rc::Rc;

use chrono::Local;
use nsh_base::{alert_dialog, button, dialog, input, select, theme, SelectItem, SelectValue};
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;

use research_toolset_core::attachments;
use research_toolset_core::services::project::{self, ProjectNew};

use crate::state;

// ───────────────────────────── 视图模型 ─────────────────────────────

#[derive(Clone, PartialEq)]
struct RowVm {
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

impl RowVm {
    /// 单元格文本（旧 renderCell：空值「—」；col=6 金额另走 budget_text）。
    fn cell(&self, col: usize) -> String {
        let s = match col {
            0 => &self.financial_code,
            1 => &self.name,
            2 => &self.project_code,
            3 => &self.project_type,
            4 => &self.start_date,
            5 => &self.end_date,
            _ => &self.director,
        };
        if s.is_empty() {
            "—".into()
        } else {
            s.clone()
        }
    }
    fn budget_text(&self) -> String {
        match self.total_budget {
            Some(v) => format!("{v:.2}"),
            None => "—".into(),
        }
    }
}

const COLS: [(&str, bool); 8] = [
    ("财务编号", false),
    ("项目名称", false),
    ("项目编号", false),
    ("项目类别", false),
    ("开始日期", false),
    ("结束日期", false),
    ("总经费(万元)", true),
    ("负责人", false),
];

// ───────────────────────────── 工具函数 ─────────────────────────────

fn today_str() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..].iter().all(u8::is_ascii_digit)
}

fn opt(s: String) -> Option<String> {
    let t = s.trim().to_string();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

/// 日期默认范围（旧 dateRange memo：min=最早开始，max=max(最晚结束, 最晚开始)；空兜底）。
fn data_bounds(list: &[RowVm]) -> (String, String) {
    let mut min = String::new();
    let mut max = String::new();
    for p in list {
        if !p.start_date.is_empty() {
            if min.is_empty() || p.start_date < min {
                min = p.start_date.clone();
            }
            if max.is_empty() || p.start_date > max {
                max = p.start_date.clone();
            }
        }
        if !p.end_date.is_empty() && (max.is_empty() || p.end_date > max) {
            max = p.end_date.clone();
        }
    }
    if min.is_empty() && max.is_empty() {
        ("2020-01-01".into(), today_str())
    } else {
        (min, max)
    }
}

// ───────────────────────────── 页面控制柄 ─────────────────────────────

#[derive(Clone, Copy)]
struct Ctl {
    keyword: Signal<String>,
    filter_type: Signal<String>,
    start: Signal<String>,
    end: Signal<String>,
    selected: Signal<i64>, // 0 = 未选（旧单选 radio 语义）
    menu: Signal<Option<(f32, f32, String)>>, // 右键菜单（x, y, 单元格文本）
    overwrite: Signal<Option<String>>,        // 待覆盖确认的文件路径
    del_target: Signal<Option<RowVm>>,        // 删除确认目标
    importing: Signal<bool>,
    deleting: Signal<bool>,
    // 表单
    form_open: Signal<bool>,
    form_edit_id: Signal<i64>, // 0 = 新增
    form_err: Signal<String>,
    form_saving: Signal<bool>,
    f_name: Signal<String>,
    f_code: Signal<String>,
    f_pcode: Signal<String>,
    f_type: Signal<String>,
    f_start: Signal<String>,
    f_end: Signal<String>,
    f_budget: Signal<String>,
    f_director: Signal<String>,
}

type Rows = Memo<Vec<RowVm>>;

impl Ctl {
    /// 原生提示框（对齐旧 alert()）。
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

    fn open_form(self, row: Option<RowVm>) {
        let r = row.unwrap_or_else(|| RowVm {
            id: 0,
            name: String::new(),
            financial_code: String::new(),
            project_code: String::new(),
            project_type: String::new(),
            leader: String::new(),
            start_date: String::new(),
            end_date: String::new(),
            total_budget: None,
            director: String::new(),
        });
        self.form_edit_id.set(r.id);
        self.f_name.set(r.name);
        self.f_code.set(r.financial_code);
        self.f_pcode.set(r.project_code);
        self.f_type.set(r.project_type);
        self.f_start.set(r.start_date);
        self.f_end.set(r.end_date);
        self.f_budget.set(match r.total_budget {
            Some(v) => format!("{v}"),
            None => String::new(),
        });
        self.f_director.set(r.director);
        self.form_err.set(String::new());
        self.form_saving.set(false);
        self.form_open.set(true);
    }

    fn close_form(self) {
        self.form_open.set(false);
    }

    fn save_form(self) {
        if self.f_name.get().trim().is_empty() {
            self.form_err.set("项目名称不能为空".into());
            return;
        }
        let budget_text = self.f_budget.get();
        let budget = if budget_text.trim().is_empty() {
            None
        } else {
            match budget_text.trim().parse::<f64>() {
                Ok(v) if v.is_finite() => Some(v),
                _ => {
                    self.form_err.set("总经费必须是数字".into());
                    return;
                }
            }
        };
        let (fs, fe) = (self.f_start.get(), self.f_end.get());
        if (!fs.is_empty() && !valid_date(&fs)) || (!fe.is_empty() && !valid_date(&fe)) {
            self.form_err.set("日期格式应为 YYYY-MM-DD".into());
            return;
        }
        let data = ProjectNew {
            name: self.f_name.get().trim().to_string(),
            financial_code: opt(self.f_code.get()),
            project_code: opt(self.f_pcode.get()),
            project_type: opt(self.f_type.get()),
            start_date: opt(fs),
            end_date: opt(fe),
            total_budget: budget,
            director: opt(self.f_director.get()),
        };
        self.form_saving.set(true);
        let edit = self.form_edit_id.get();
        let result = state::db().with(move |c| {
            if edit > 0 {
                project::update_project(c, edit, data).map(|_| ())
            } else {
                project::add_project(c, data).map(|_| ())
            }
            .map_err(|e| e.to_string())
        });
        self.form_saving.set(false);
        match result {
            Ok(()) => {
                self.form_open.set(false);
                state::refresh(); // 等价 emitProjectUpdated
            }
            Err(e) => self.form_err.set(e),
        }
    }

    /// 删除按钮（单选项目 → 确认弹窗；无选中给 alert 文案）。
    fn ask_delete(self, projects: Rows) {
        let sel = self.selected.get();
        if sel == 0 {
            self.info("请先选择一个项目");
            return;
        }
        if let Some(r) = projects.get().into_iter().find(|r| r.id == sel) {
            self.del_target.set(Some(r));
        }
    }

    fn confirm_delete(self) {
        let Some(t) = self.del_target.get() else { return };
        self.deleting.set(true);
        let result = state::db().with(move |c| {
            project::delete_project(c, t.id).map_err(|e| e.to_string())
        });
        self.deleting.set(false);
        match result {
            Ok(()) => {
                // 对齐 src-tauri：提交后清附件，失败不回滚
                let _ = attachments::clean_project_attachments(state::db().root_dir(), t.id);
                self.del_target.set(None);
                self.selected.set(0);
                state::refresh();
            }
            Err(e) => {
                self.del_target.set(None);
                self.info(format!("删除失败：{e}"));
            }
        }
    }

    fn run_import(self, path: PathBuf, overwrite: bool) {
        self.importing.set(true);
        let p = path.display().to_string();
        let result = state::db().with(move |c| {
            project::import_project_data(c, &p, overwrite)
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        self.importing.set(false);
        match result {
            Ok(()) => {
                state::refresh();
                self.info("项目数据导入成功！");
            }
            Err(e) => {
                if !overwrite && e.contains("DUPLICATE_FINANCIAL_CODE") {
                    self.overwrite.set(Some(path.display().to_string()));
                } else {
                    self.info(format!("导入项目数据失败：{e}"));
                }
            }
        }
    }

    fn start_import(self) {
        let answer = pick_paths(
            OpenDialog::files()
                .title("导入项目数据")
                .filter(FileFilter::new("JSON", ["json"]))
                .button_label("导入"),
        );
        spawn(async move {
            if let Ok(Some(mut paths)) = answer.await {
                if let Some(path) = paths.pop() {
                    self.run_import(path, false);
                }
            }
        });
    }

    fn confirm_overwrite(self) {
        let Some(p) = self.overwrite.get() else { return };
        self.overwrite.set(None);
        self.run_import(PathBuf::from(p), true);
    }

    fn start_export(self) {
        let sel = self.selected.get();
        if sel == 0 {
            self.info("请先选择要导出的项目");
            return;
        }
        let name = format!("项目数据_{}.json", Local::now().format("%Y%m%d_%H%M%S"));
        let answer = pick_save_path(
            SaveDialog::new()
                .title("导出项目数据")
                .file_name(name)
                .filter(FileFilter::new("JSON", ["json"])),
        );
        spawn(async move {
            let Ok(Some(path)) = answer.await else { return };
            let display = path.display().to_string();
            let result = state::db().with(move |c| {
                let json = project::export_project_data(c, sel).map_err(|e| e.to_string())?;
                std::fs::write(&path, json).map_err(|e| format!("写入导出文件失败：{e}"))
            });
            match result {
                Ok(()) => self.info(format!("项目数据已导出到：\n{display}")),
                Err(e) => self.info(format!("导出项目数据失败：{e}")),
            }
        });
    }

    fn reset_filters(self, projects: Rows) {
        self.keyword.set(String::new());
        self.filter_type.set("全部类别".into());
        let (min, max) = data_bounds(&projects.get());
        self.start.set(min);
        self.end.set(max);
    }
}

// ───────────────────────────── 小积木 ─────────────────────────────

fn label_text(s: &'static str) -> Text {
    text(s)
        .text_size(px(13.0))
        .text_color(move || theme().muted_foreground)
}

fn filter_input(sig: Signal<String>, placeholder: &'static str, width: f32) -> impl IntoElement {
    input()
        .value(sig)
        .placeholder(placeholder)
        .on_change(move |v: &str| sig.set(v.to_string()))
        .w(px(width))
        .flex_shrink(0.0)
        .h(px(28.0))
        .px_2()
        .rounded(px(crate::ui::FIELD_RADIUS))
        .border(px(1.0))
        .border_color(move || theme().input)
        .focus(|s| s.border_color(crate::ui::accent()))
        .bg(crate::ui::field_bg())
        .text_color(move || theme().foreground)
        .text_size(px(crate::ui::FS_FIELD))
}

/// 工具栏按钮（转调全站唯一皮 `crate::ui::btn_str`，基准＝学术活动页；
/// `kind` 仍收旧调用写的 `"primary"` / `"danger"` 字符串）。
fn tbtn(
    label: &'static str,
    kind: &'static str,
    disabled: impl Fn() -> bool + 'static,
    on: impl Fn() + 'static,
) -> AnyElement {
    let k = match kind {
        "primary" => crate::ui::Kind::Primary,
        "danger" => crate::ui::Kind::Danger,
        _ => crate::ui::Kind::Normal,
    };
    crate::ui::btn_str(label, k, disabled, on)
}

/// 单选圆点（reactive checked）。
fn radio(ctl: Ctl, id: i64) -> impl IntoElement {
    view()
        .size(px(16.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(999.0))
        .border(px(1.0))
        .border_color(move || {
            if ctl.selected.get() == id {
                crate::ui::accent()
            } else {
                theme().input
            }
        })
        .child(dynamic(move || {
            if ctl.selected.get() == id {
                Some(
                    view()
                        .size(px(8.0))
                        .rounded(px(999.0))
                        .bg(move || crate::ui::accent())
                        .into_element(),
                )
            } else {
                None
            }
        }))
}

// ───────────────────────────── 页面 ─────────────────────────────

#[component]
pub fn Page() -> impl IntoElement {
    let ctl = Ctl {
        keyword: signal(String::new()),
        filter_type: signal("全部类别".to_string()),
        start: signal(String::new()),
        end: signal(String::new()),
        selected: signal(0_i64),
        menu: signal(None),
        overwrite: signal(None),
        del_target: signal(None::<RowVm>),
        importing: signal(false),
        deleting: signal(false),
        form_open: signal(false),
        form_edit_id: signal(0_i64),
        form_err: signal(String::new()),
        form_saving: signal(false),
        f_name: signal(String::new()),
        f_code: signal(String::new()),
        f_pcode: signal(String::new()),
        f_type: signal(String::new()),
        f_start: signal(String::new()),
        f_end: signal(String::new()),
        f_budget: signal(String::new()),
        f_director: signal(String::new()),
    };

    // 全量项目（旧 fetchProjects；touch 订阅写库版本，id 升序不排序）
    let projects: Rows = computed(move || {
        state::touch();
        state::db()
            .with(|c| {
                project::list_projects(c)
                    .map(|v| {
                        v.into_iter()
                            .map(|p| RowVm {
                                id: p.id,
                                name: p.name,
                                financial_code: p.financial_code.unwrap_or_default(),
                                project_code: p.project_code.unwrap_or_default(),
                                project_type: p.project_type.unwrap_or_default(),
                                leader: p.leader.unwrap_or_default(),
                                start_date: p.start_date.unwrap_or_default(),
                                end_date: p.end_date.unwrap_or_default(),
                                total_budget: p.total_budget,
                                director: p.director.unwrap_or_default(),
                            })
                            .collect()
                    })
                    .map_err(|e| e.to_string())
            })
            .unwrap_or_default()
    });

    // 日期默认范围：只回填一次（boundsInitRef 语义）
    let inited = std::cell::Cell::new(false);
    effect(move || {
        if inited.get() {
            return;
        }
        let list = projects.get();
        if list.is_empty() {
            inited.set(true);
            ctl.start.set("2020-01-01".into());
            ctl.end.set(today_str());
            return;
        }
        let (min, max) = data_bounds(&list);
        if !list.iter().all(|p| p.start_date.is_empty() && p.end_date.is_empty()) {
            inited.set(true);
            ctl.start.set(min);
            ctl.end.set(max);
        }
    });

    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_3()
        .child(toolbar(ctl, projects))
        .child(filter_bar(ctl, projects))
        .child(dynamic(move || {
            if projects.get().is_empty() {
                placeholder_card("暂无项目数据。点击\"新增项目\"创建第一个项目。")
            } else {
                table_card(ctl, filtered(ctl, projects))
            }
        }))
        .child(overlays(ctl, projects))
}

/// 筛选结果（对齐 apply_filters：类别相等 + 关键词 hay 含 + 开始日期闭区间）。
fn filtered(ctl: Ctl, projects: Rows) -> Vec<RowVm> {
    let kw = ctl.keyword.get().trim().to_lowercase();
    let ft = ctl.filter_type.get();
    let sd = ctl.start.get();
    let ed = ctl.end.get();
    projects
        .get()
        .into_iter()
        .filter(|p| {
            if ft != "全部类别" && p.project_type != ft {
                return false;
            }
            if !kw.is_empty() {
                let hay = [
                    p.name.as_str(),
                    p.financial_code.as_str(),
                    p.project_code.as_str(),
                    p.project_type.as_str(),
                    p.leader.as_str(),
                    p.director.as_str(),
                ]
                .join(" ")
                .to_lowercase();
                if !hay.contains(&kw) {
                    return false;
                }
            }
            if !p.start_date.is_empty() {
                if !sd.is_empty() && p.start_date < sd {
                    return false;
                }
                if !ed.is_empty() && p.start_date > ed {
                    return false;
                }
            }
            true
        })
        .collect()
}

fn toolbar(ctl: Ctl, projects: Rows) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .flex_shrink(0.0)
        .child(
            text(move || format!("共 {} 个项目", projects.get().len()))
                .text_size(px(14.0))
                .text_color(move || theme().foreground),
        )
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(tbtn("新增项目", "primary", || false, {
                    let ctl = ctl;
                    move || ctl.open_form(None)
                }))
                .child(tbtn(
                    "编辑项目",
                    "default",
                    move || ctl.selected.get() == 0,
                    {
                        let ctl = ctl;
                        let projects = projects;
                        move || {
                            if let Some(r) = projects.get().into_iter().find(|r| r.id == ctl.selected.get()) {
                                ctl.open_form(Some(r));
                            }
                        }
                    },
                ))
                .child(tbtn(
                    "删除项目",
                    "danger",
                    move || ctl.selected.get() == 0,
                    {
                        let ctl = ctl;
                        let projects = projects;
                        move || ctl.ask_delete(projects)
                    },
                )),
        )
}

fn filter_bar(ctl: Ctl, projects: Rows) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .flex_shrink(0.0)
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().background)
        .child(label_text("关键词:"))
        .child(filter_input(ctl.keyword, "按名称/财务编号/项目编号/负责人······", 200.0))
        .child(label_text("类别:"))
        .child(type_select(ctl, projects))
        .child(label_text("开始日期:"))
        .child(crate::ui::date_input(ctl.start, "YYYY-MM-DD", 112.0))
        .child(label_text("至"))
        .child(crate::ui::date_input(ctl.end, "YYYY-MM-DD", 112.0))
        .child(tbtn("重置筛选", "default", || false, {
            let ctl = ctl;
            let projects = projects;
            move || ctl.reset_filters(projects)
        }))
        .child(view().flex_1())
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(tbtn("导入", "default", move || ctl.importing.get(), {
                    let ctl = ctl;
                    move || ctl.start_import()
                }))
                .child(tbtn("导出", "default", move || ctl.selected.get() == 0, {
                    let ctl = ctl;
                    move || ctl.start_export()
                })),
        )
}

/// 类别下拉：全部类别 + 数据去重（自由文本，无固定常量）。
fn type_select(ctl: Ctl, projects: Rows) -> impl IntoElement {
    let sel = ctl.filter_type;
    select().popup_class(crate::ui::POPUP_CLASS)
        .render_item(|i: &nsh_base::SelectEntry| crate::ui::sel_item(i))
        .offset(px(4.0))
        .items(move || {
            let mut items = vec![SelectItem::new("全部类别", "全部类别")];
            let mut seen: Vec<String> = Vec::new();
            for p in projects.get() {
                if !p.project_type.is_empty() && !seen.iter().any(|t| *t == p.project_type) {
                    seen.push(p.project_type.clone());
                }
            }
            items.extend(seen.into_iter().map(|t| SelectItem::new(t.clone(), t)));
            items
        })
        .value(move || SelectValue::Controlled(Some(SharedString::from(sel.get()))))
        .on_change(move |v: &Option<SharedString>| {
            if let Some(v) = v {
                sel.set(v.to_string());
            }
        })
        .w(px(150.0))
        .h(px(28.0))
        .trigger(
            view()
                .w(px(150.0))
                .h(px(28.0))
                .flex_row()
                .items_center()
                .justify_between()
                .px_2()
                .gap_2()
                .rounded(px(crate::ui::FIELD_RADIUS))
                .border(px(1.0))
                .border_color(move || theme().input)
                .focus(|s| s.border_color(crate::ui::accent()))
                .cursor_pointer()
                .bg(crate::ui::field_bg())
                .child(
                    text(move || sel.get())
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
        .item_class(crate::ui::ITEM_CLASS)
}

fn placeholder_card(msg: &'static str) -> AnyElement {
    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_row()
        .items_center()
        .justify_center()
        .py(px(40.0))
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .child(
            text(msg)
                .text_size(px(13.5))
                .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

/// 列宽：0=固定（日期/金额），>0=弹性权重。
fn col_flex(col: usize) -> (f32, bool) {
    match col {
        0 => (1.2, false),
        1 => (3.0, false),
        2 => (2.0, false),
        3 => (2.0, false),
        4 | 5 => (0.0, false),
        6 => (0.0, true),
        _ => (1.2, false),
    }
}

fn head_cell(label: &'static str, right: bool) -> AnyElement {
    let (w, _) = if right {
        (0.0, true)
    } else {
        (1.0, false)
    };
    let _ = w;
    view()
        .flex_row()
        .items_center()
        .when(right, |v| v.justify_end())
        .when(!right, |v| v.justify_center())
        .child(
            text(label)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

fn table_card(ctl: Ctl, rows: Vec<RowVm>) -> AnyElement {
    let head = view()
        .flex_row()
        .items_center()
        .h(px(32.0))
        .flex_shrink(0.0)
        .bg(move || theme().muted)
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .child(view().w(px(40.0)))
        .child(COLS.iter().enumerate().map(|(i, (label, right))| {
            let (w, _) = col_flex(i);
            let cell = if w > 0.0 {
                view().flex_grow(w).flex_shrink(1.0).basis(px(0.0)).min_w(px(88.0))
            } else {
                view().w(px(if *right { 116.0 } else { 108.0 })).flex_shrink(0.0)
            };
            cell.child(head_cell(label, *right)).into_element()
        }));

    let body = if rows.is_empty() {
        view()
            .w_full()
            .flex_row()
            .items_center()
            .justify_center()
            .py(px(24.0))
            .child(
                text("无匹配项目")
                    .text_size(px(13.5))
                    .text_color(move || theme().muted_foreground),
            )
            .into_element()
    } else {
        each(move || rows.clone(), |r| r.id, move |row, _i| row_node(ctl, row)).into_element()
    };

    view()
        .flex_1()
        .min_h(px(0.0))
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .overflow_hidden()
        .child(head)
        .child(scroll().flex_1().min_h(px(0.0)).child(body))
        .into_element()
}

fn row_node(ctl: Ctl, row: ReadSignal<RowVm>) -> AnyElement {
    let id = row.get_untracked().id;
    view()
        .flex_row()
        .items_center()
        .min_h(px(32.0))
        .py_1()
        .w_full()
        .border_b(px(1.0))
        .border_color(move || theme().border.opacity(0.45))
        .hover(|s| s.bg(move || crate::ui::hover_bg()))
        .style_when(move || ctl.selected.get() == id, |s| {
            s.bg(move || crate::ui::row_selected())
        })
        .active(|s| s.opacity(crate::ui::PRESS_OPACITY))
        .on_press(move || ctl.selected.set(id))
        .child(
            view()
                .w(px(40.0))
                .flex_row()
                .items_center()
                .justify_center()
                .child(radio(ctl, id)),
        )
        .child(COLS.iter().enumerate().map(|(i, (_, right))| {
            let (w, _) = col_flex(i);
            let cell = if w > 0.0 {
                view().flex_grow(w).flex_shrink(1.0).basis(px(0.0)).min_w(px(88.0))
            } else {
                view().w(px(if *right { 116.0 } else { 108.0 })).flex_shrink(0.0)
            };
            let rr = row;
            cell.child(
                text(move || {
                    let r = rr.get();
                    if i == 6 {
                        r.budget_text()
                    } else {
                        r.cell(i)
                    }
                })
                .text_size(px(13.0))
                .text_color(move || theme().foreground)
                .text_right()
                .tabular_nums()
                .when(!*right, |t| t.text_center()),
            )
            .justify_center()
            .when(*right, |v| v.justify_end())
            .on_context_menu(move |e: &ContextMenuEvent| {
                let r = row.get_untracked();
                let text_ = if i == 6 {
                    r.budget_text()
                } else {
                    r.cell(i)
                };
                ctl.menu.set(Some((e.page_position.x.0, e.page_position.y.0, text_)));
            })
            .into_element()
        }))
        .into_element()
}

/// 浮层：右键复制菜单 + 覆盖确认 + 删除确认 + 表单弹窗（when 控制显隐）。
fn overlays(ctl: Ctl, projects: Rows) -> AnyElement {
    dynamic(move || {
        let mut parts: Vec<AnyElement> = Vec::new();

        if let Some((x, y, text_)) = ctl.menu.get() {
            parts.push(
                overlay()
                    .child(
                        view()
                            .absolute()
                            .inset(px(0.0))
                            .bg(rgba(0x00000001))
                            .on_press({
                                let ctl = ctl;
                                move || ctl.menu.set(None)
                            }),
                    )
                    .child(
                        view()
                            .absolute()
                            .left(px(x))
                            .top(px(y))
                            .min_w(px(120.0))
                            .p_1()
                            .rounded(move || theme().radius)
                            .border(px(1.0))
                            .border_color(move || theme().border)
                            .bg(move || theme().popover)
                            .child(
                                button()
                                    .w_full()
                                    .px_3()
                                    .py_2()
                                    .rounded(px(crate::ui::FIELD_RADIUS))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(move || crate::ui::hover_bg()))
                                    .active(|s| s.opacity(crate::ui::PRESS_OPACITY))
                                    .on_press({
                                        let ctl = ctl;
                                        let clip = text_.clone();
                                        move || {
                                            let _ = set_clipboard(clip.clone());
                                            ctl.menu.set(None);
                                        }
                                    })
                                    .child(
                                        text("复制")
                                            .text_size(px(13.0))
                                            .text_color(move || theme().popover_foreground),
                                    ),
                            ),
                    )
                    .into_element(),
            );
        }

        if ctl.overwrite.get().is_some() {
            parts.push(
                confirm_dialog(
                    "项目已存在",
                    "检测到相同财务编号的项目已存在，是否覆盖？",
                    "注意：覆盖将删除原有的所有预算和支出数据！",
                    "覆盖",
                    Rc::new(move || ctl.importing.get()),
                    Rc::new(move || ctl.confirm_overwrite()),
                    Rc::new(move || ctl.overwrite.set(None)),
                )
                .into_element(),
            );
        }

        if ctl.del_target.get().is_some() {
            parts.push(
                confirm_dialog(
                    "确认删除",
                    &delete_body(ctl),
                    "此操作不可恢复，将级联删除该项目的预算、支出、甘特任务、文档、成果等所有关联数据，并清理其附件目录。",
                    "确认删除",
                    Rc::new(move || ctl.deleting.get()),
                    Rc::new(move || ctl.confirm_delete()),
                    Rc::new(move || ctl.del_target.set(None)),
                )
                .into_element(),
            );
        }

        if ctl.form_open.get() {
            parts.push(form_dialog(ctl).into_element());
        }

        let _ = projects;
        parts
    })
}

fn delete_body(ctl: Ctl) -> String {
    match ctl.del_target.get() {
        Some(t) => {
            let name = if t.name.is_empty() { "（未命名）" } else { t.name.as_str() };
            let code = if t.financial_code.is_empty() {
                String::new()
            } else {
                format!("（财务编号 {}）", t.financial_code)
            };
            format!("确定要删除项目 {name}{code} 吗？")
        }
        None => String::new(),
    }
}

/// 通用确认弹窗（复刻 .dialog-container：500 宽，头/体/足，×，危险主按钮）。
fn confirm_dialog(
    title: &'static str,
    body: &str,
    hint: &'static str,
    ok_label: &'static str,
    busy: Rc<dyn Fn() -> bool>,
    on_ok: Rc<dyn Fn()>,
    on_cancel: Rc<dyn Fn()>,
) -> AnyElement {
    let body = SharedString::from(body.to_string());
    let busy_x = busy.clone();
    let busy_cancel = busy.clone();
    let busy_ok = busy.clone();
    let busy_label = busy;
    dialog()
        .on_cancel({
            let f = on_cancel.clone();
            move || f()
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
                    let f = on_cancel.clone();
                    move || f()
                }),
        )
        .child(
            view()
                .w(px(500.0))
                .rounded(move || theme().radius)
                .border(px(1.0))
                .border_color(move || theme().border)
                .bg(move || theme().background)
                .shadow_lg()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px_4()
                        .py_3()
                        .border_b(px(1.0))
                        .border_color(move || theme().border)
                        .child(
                            text(title)
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            button()
                                .size(px(26.0))
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .rounded(px(crate::ui::FIELD_RADIUS))
                                .cursor_pointer()
                                .hover(|s| s.bg(move || crate::ui::hover_bg()))
                                .disabled({ let __d = busy_x.clone(); move || __d() })
                                .opacity({ let __f = busy_x.clone(); move || if __f() { crate::ui::DISABLED_OPACITY } else { 1.0_f32 } })
                                .on_press({
                                    let f = on_cancel.clone();
                                    move || f()
                                })
                                .child(
                                    text("×")
                                        .text_size(px(17.0))
                                        .text_color(move || theme().muted_foreground),
                                ),
                        ),
                )
                .child(
                    view()
                        .px_4()
                        .py_3()
                        .gap_2()
                        .child(
                            text(body)
                                .text_size(px(14.0))
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(hint)
                                .text_size(px(12.5))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .px_4()
                        .py_3()
                        .border_t(px(1.0))
                        .border_color(move || theme().border)
                        .child(
                            button()
                                .h(px(30.0))
                                .px_3()
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .rounded(px(crate::ui::FIELD_RADIUS))
                                .border(px(1.0))
                                .border_color(move || theme().border)
                                .bg(move || theme().background)
                                .cursor_pointer()
                                .hover(|s| s.bg(move || crate::ui::hover_bg()))
                                .disabled({ let __d = busy_cancel.clone(); move || __d() })
                                .opacity({ let __f = busy_cancel.clone(); move || if __f() { crate::ui::DISABLED_OPACITY } else { 1.0_f32 } })
                                .on_press({
                                    let f = on_cancel.clone();
                                    move || f()
                                })
                                .child(text("取消").text_size(px(13.0))),
                        )
                        .child(
                            button()
                                .h(px(30.0))
                                .px_4()
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .rounded(px(crate::ui::FIELD_RADIUS))
                                .bg(move || theme().destructive)
                                .cursor_pointer()
                                .hover(|s| s.bg(move || theme().destructive.opacity(0.88)))
                                .disabled({ let __d = busy_ok.clone(); move || __d() })
                                .opacity({ let __f = busy_ok.clone(); move || if __f() { crate::ui::DISABLED_OPACITY } else { 1.0_f32 } })
                                .on_press({
                                    let f = on_ok.clone();
                                    move || f()
                                })
                                .child(
                                    text(move || {
                                        if busy_label() {
                                            format!("{ok_label}中…")
                                        } else {
                                            ok_label.to_string()
                                        }
                                    })
                                    .text_size(px(13.0))
                                    .text_color(AdaptiveColor::rgb(0xFFFFFF, 0xFFFFFF)),
                                ),
                        ),
                ),
        )
        .into_element()
}

/// 新增/编辑表单（复刻 ProjectFormDialog：两列 8 字段、错误条、页脚取消/保存）。
fn form_dialog(ctl: Ctl) -> AnyElement {
    let editing = ctl.form_edit_id.get_untracked() > 0;
    dialog()
        .on_cancel({
            move || ctl.close_form()
        })
        .flex_1()
        .items_center()
        .justify_center()
        .child(
            view()
                .absolute()
                .inset(px(0.0))
                .bg(rgba(0x00000066))
                .on_press(move || ctl.close_form()),
        )
        .child(
            view()
                .w(px(600.0))
                .max_w(px(900.0))
                .rounded(move || theme().radius)
                .border(px(1.0))
                .border_color(move || theme().border)
                .bg(move || theme().background)
                .shadow_lg()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px_4()
                        .py_3()
                        .border_b(px(1.0))
                        .border_color(move || theme().border)
                        .child(
                            text(if editing { "编辑项目" } else { "新增项目" })
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            button()
                                .size(px(26.0))
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .rounded(px(crate::ui::FIELD_RADIUS))
                                .cursor_pointer()
                                .hover(|s| s.bg(move || crate::ui::hover_bg()))
                                .disabled(move || ctl.form_saving.get())
                                .opacity(move || if ctl.form_saving.get() { crate::ui::DISABLED_OPACITY } else { 1.0_f32 })
                                .on_press(move || ctl.close_form())
                                .child(
                                    text("×")
                                        .text_size(px(17.0))
                                        .text_color(move || theme().muted_foreground),
                                ),
                        ),
                )
                .child(
                    view()
                        .px_4()
                        .py_3()
                        .gap_3()
                        .child(dynamic(move || {
                            if ctl.form_err.get().is_empty() {
                                None
                            } else {
                                Some(
                                    view()
                                        .px_3()
                                        .py_2()
                                        .rounded(px(crate::ui::FIELD_RADIUS))
                                        .bg(move || theme().destructive.opacity(0.1))
                                        .child(
                                            text(move || ctl.form_err.get())
                                                .text_size(px(13.0))
                                                .text_color(move || theme().destructive),
                                        )
                                        .into_element(),
                                )
                            }
                        }))
                        .child(
                            view()
                                .flex_row()
                                .gap_3()
                                .child(form_field("项目名称 *", ctl.f_name, ""))
                                .child(form_field("财务编号", ctl.f_code, "")),
                        )
                        .child(
                            view()
                                .flex_row()
                                .gap_3()
                                .child(form_field("项目编号", ctl.f_pcode, ""))
                                .child(form_field("项目类别", ctl.f_type, "")),
                        )
                        .child(
                            view()
                                .flex_row()
                                .gap_3()
                                .child(form_date("开始日期", ctl.f_start))
                                .child(form_date("结束日期", ctl.f_end)),
                        )
                        .child(
                            view()
                                .flex_row()
                                .gap_3()
                                .child(form_field("总经费 (万元)", ctl.f_budget, ""))
                                .child(form_field("负责人", ctl.f_director, "")),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .px_4()
                        .py_3()
                        .border_t(px(1.0))
                        .border_color(move || theme().border)
                        .child(
                            button()
                                .h(px(30.0))
                                .px_3()
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .rounded(px(crate::ui::FIELD_RADIUS))
                                .border(px(1.0))
                                .border_color(move || theme().border)
                                .bg(move || theme().background)
                                .cursor_pointer()
                                .hover(|s| s.bg(move || crate::ui::hover_bg()))
                                .disabled(move || ctl.form_saving.get())
                                .opacity(move || if ctl.form_saving.get() { crate::ui::DISABLED_OPACITY } else { 1.0_f32 })
                                .on_press(move || ctl.close_form())
                                .child(text("取消").text_size(px(13.0))),
                        )
                        .child(
                            button()
                                .h(px(30.0))
                                .px_4()
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .rounded(px(crate::ui::FIELD_RADIUS))
                                .bg(move || crate::ui::accent())
                                .cursor_pointer()
                                .hover(|s| s.bg(move || crate::ui::accent().opacity(0.88)))
                                .disabled(move || ctl.form_saving.get())
                                .opacity(move || if ctl.form_saving.get() { crate::ui::DISABLED_OPACITY } else { 1.0_f32 })
                                .on_press(move || ctl.save_form())
                                .child(
                                    text(move || {
                                        if ctl.form_saving.get() {
                                            "保存中…"
                                        } else {
                                            "保存"
                                        }
                                    })
                                    .text_size(px(13.0))
                                    .text_color(move || crate::ui::accent_foreground()),
                                ),
                        ),
                ),
        )
        .into_element()
}

fn form_field(label: &'static str, sig: Signal<String>, placeholder: &'static str) -> AnyElement {
    view()
        .flex_1()
        .min_w(px(0.0))
        .gap_1()
        .child(label_text(label))
        .child(
            input()
                .value(sig)
                .placeholder(placeholder)
                .on_change(move |v: &str| sig.set(v.to_string()))
                .w_full()
                .h(px(30.0))
                .px_2()
                .rounded(px(crate::ui::FIELD_RADIUS))
                .border(px(1.0))
                .border_color(move || theme().input)
                .focus(|s| s.border_color(crate::ui::accent()))
                .bg(crate::ui::field_bg())
                .text_color(move || theme().foreground)
                .text_size(px(crate::ui::FS_FIELD)),
        )
        .into_element()
}

/// 表单日期行（旧 `input type="date"` → 日历弹层，见 `ui::date_field`）。
fn form_date(label: &'static str, sig: Signal<String>) -> AnyElement {
    view()
        .flex_1()
        .min_w(px(0.0))
        .gap_1()
        .child(label_text(label))
        .child(crate::ui::date_field(
            move || sig.get(),
            move |v| sig.set(v),
            "YYYY-MM-DD",
            30.0,
            -1.0,
            || {},
        ))
        .into_element()
}
