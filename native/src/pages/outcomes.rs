//! 项目成果页：按旧 React 版（`main:src/pages/ProjectOutcomePage.tsx` +
//! `main:src/components/OutcomeFormDialog.tsx` + `main:src/styles/fluent.css`）逐条复刻，
//! 清单见 `D:\Coding\Rust\ResearchToolset\.dsh-tmp\outcomes-checklist.md`。
//!
//! 骨架（自上而下，严格照旧页渲染条件）：
//! 1. **工具条** `.expense-toolbar`：`项目成果 -`（12px）+ 项目下拉（首项「全部成果」，
//!    项文「财务编号 名称」，minWidth 240）+ `成果管理`（.page-title：16px/600，
//!    margin-right:auto）+ 右组三键：添加成果(primary) / 编辑成果(选中恰好一行才启用)
//!    / 删除成果(danger，有勾选才启用)。
//! 2. **错误占位卡**：`操作失败：{error}`（#c62828，旧 `.placeholder-card > .hint`）。
//! 3. **筛选条** `.expense-filter`：关键词 / 类型 / 状态 / 发表·授权日期范围 / 重置筛选
//!    + 右贴（旧 `.filter-actions{margin-left:auto}`）`导出信息`、`导出附件`。
//! 4. 加载中 → placeholder 卡「正在加载成果数据…」；否则 10 列表格（`.table-frame`）。
//! 5. **弹窗**：批量删除确认（400）/ 附件删除确认（400）/ 成果表单（560，无附件字段）。
//!
//! 表格皮：旧页是 `<table>`，这里用 **CSS grid 行 + px 轨道**复刻（表头与数据行共用同一
//! template 字符串；弹性列 = `on_layout` 实测宽按 min-width 权重现算，不用 1fr/minmax）。
//! `select().popup_class(crate::ui::POPUP_CLASS)` 一律自绘触发器；定高按钮 `.flex_row().items_center().justify_center()`；
//! tooltip 一律 `nsh_base::crate::ui::tip(text(..))`。
//!
//! 与旧页的已知差异：见清单第 9 节。

use std::path::{Path, PathBuf};

use chrono::Local;
use nsh_base::{alert_dialog, button, dialog, input, select, theme, SelectItem, SelectValue};
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use research_toolset_core::attachments::{AttachmentContext, AttachmentKind};
use research_toolset_core::excel;
use research_toolset_core::models::ProjectOutcome;
use research_toolset_core::services::outcome::{
    self, OutcomeInput, OUTCOME_STATUSES, OUTCOME_TYPES,
};
use research_toolset_core::services::project;
use research_toolset_core::DbError;
use rusqlite::Connection;

use crate::state;

// ─────────────────────────────────────────────────────────────────────────────
// 常量（逐字抄旧页 / core）
// ─────────────────────────────────────────────────────────────────────────────

/// 空数据时日期筛选兜底起点（旧 src/dateDefaults.ts EMPTY_RANGE_START）。
const EMPTY_RANGE_START: &str = "2020-01-01";

/// 类型筛选「全部」哨兵（旧 filterType 默认值）。
const ALL_TYPE: &str = "全部类型";

/// 状态筛选「全部」哨兵（旧 filterStatus 默认值）。
const ALL_STATUS: &str = "全部状态";

/// 项目下拉首项（旧 `<option value="">全部成果</option>`）。
const ALL_OUTCOMES: &str = "全部成果";

/// 缺失附件时只读动作的前置提示（旧 alert 逐字，含换行）。
const MISSING_HINT: &str = "该成果附件文件已被删除（可能为程序外操作）。\n可通过「替换」重新上传附件，或「删除」清理此附件记录。";

/// 批量删除确认正文模板（旧 `<p>` 逐字，条数内插）。
const DELETE_BODY: &str = "确定要删除选中的 {n} 条成果记录吗？相关附件也将被删除（如果存在）。此操作不可恢复。";

// 列宽：抄旧 `<th style={{width|minWidth}}>`。
const C_CHECK: f32 = 40.0;
const C_TYPE: f32 = 70.0;
const C_STATUS: f32 = 100.0;
const C_SUBMIT: f32 = 110.0;
const C_PUBLISH: f32 = 110.0;
const C_ATTACH: f32 = 90.0;
/// 四个弹性列（成果名称 / 作者·完成人 / 期刊·授权单位 / 描述）的自然最小宽。
const FLEX_MINS: [f32; 4] = [180.0, 140.0, 130.0, 140.0];
/// 固定轨道之和。
const FIXED_W: f32 = C_CHECK + C_TYPE + C_STATUS + C_SUBMIT + C_PUBLISH + C_ATTACH;
/// 弹性列最小宽之和。
const FLEX_SUM: f32 = 590.0;
/// 表格自然最小总宽（窗口更窄时右侧裁剪，见差异 9.1）。
const NATURAL_W: f32 = FIXED_W + FLEX_SUM;

/// grid 列模板：定宽照抄旧 `<th width>`，剩余宽度按各弹性列 min-width 权重分配。
/// **表头行与每个数据行共用本串**（逐列对齐）；只写 px 轨道，不用 `1fr`/`minmax()`。
fn cols_tpl(width: f32) -> String {
    let avail = if width < NATURAL_W {
        FLEX_SUM
    } else {
        width - FIXED_W
    };
    let extra = (avail - FLEX_SUM).max(0.0);
    let col = |i: usize| FLEX_MINS[i] + extra * (FLEX_MINS[i] / FLEX_SUM);
    format!(
        "{C_CHECK}px {:.1}px {C_TYPE}px {C_STATUS}px {:.1}px {C_SUBMIT}px {C_PUBLISH}px {:.1}px {:.1}px {C_ATTACH}px",
        col(0),
        col(1),
        col(2),
        col(3)
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// 小工具（日期 / 文案 / 文件）
// ─────────────────────────────────────────────────────────────────────────────

fn today_str() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

/// 导出文件名时间戳（旧 `YYYYMMDD_HHMMSS`）。
fn export_ts() -> String {
    Local::now().format("%Y%m%d_%H%M%S").to_string()
}

/// `x.trim() || null`。
fn trim_opt(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// 日期字段旧语义：`submitDate || null`。
fn date_opt(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

fn file_name_of(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn xlsx_filter() -> FileFilter {
    FileFilter::new("Excel", ["xlsx"])
}

fn all_files_filter() -> FileFilter {
    FileFilter::new("所有文件", ["*"])
}

/// 旧 `copy_attachment_file`：先建父目录，失败文案逐字照抄。
fn copy_file(source: &Path, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("创建目标目录失败（{}）: {e}", parent.display()))?;
    }
    std::fs::copy(source, dest)
        .map(|_| ())
        .map_err(|e| format!("复制文件失败（{} → {}）: {e}", source.display(), dest.display()))
}

/// 重名让位 `base_N.ext`（旧页靠 copy 抛错重试；Windows 的 fs::copy 会覆盖，
/// 故先判存在——结果与旧页一致，见差异 9.7）。
fn unique_dest(dir: &Path, filename: &str) -> PathBuf {
    let first = dir.join(filename);
    if !first.exists() {
        return first;
    }
    let (base, ext) = match filename.rfind('.').filter(|i| *i > 0) {
        Some(i) => (&filename[..i], &filename[i..]),
        None => (filename, ""),
    };
    let mut counter = 1_u32;
    loop {
        let cand = dir.join(format!("{base}_{counter}{ext}"));
        if !cand.exists() || counter > 999 {
            return cand;
        }
        counter += 1;
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 视图模型（core 模型无 PartialEq → 页面侧全标量 Row VM）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq)]
struct ProjectVm {
    id: i64,
    name: String,
    /// 财务编号（None = 未设置；导出文件名 `?? "全部"` / `?? "项目"` 兜底语义）
    code: Option<String>,
}

impl ProjectVm {
    /// 下拉项文：`财务编号 + 空格 + 名称`（无编号只名称）。
    fn option_label(&self) -> String {
        match self.code.as_deref() {
            Some(code) => format!("{code} {}", self.name),
            None => self.name.clone(),
        }
    }
}

/// 成果行（`missing` = DB 有路径但磁盘文件已被程序外删除）。
#[derive(Clone, PartialEq)]
struct OutcomeVm {
    id: i64,
    project_id: i64,
    name: String,
    r#type: String,
    status: String,
    authors: String,
    submit_date: String,
    publish_date: String,
    journal: String,
    description: String,
    attachment: Option<String>,
    missing: bool,
}

impl OutcomeVm {
    fn from_model(o: &ProjectOutcome, missing: bool) -> Self {
        OutcomeVm {
            id: o.id,
            project_id: o.project_id,
            name: o.name.clone(),
            r#type: o.r#type.clone(),
            status: o.status.clone().unwrap_or_default(),
            authors: o.authors.clone().unwrap_or_default(),
            submit_date: o.submit_date.clone().unwrap_or_default(),
            publish_date: o.publish_date.clone().unwrap_or_default(),
            journal: o.journal.clone().unwrap_or_default(),
            description: o.description.clone().unwrap_or_default(),
            attachment: o.attachment_path.clone(),
            missing,
        }
    }
}

/// 成果表单（旧 OutcomeFormDialog；附件不进表单）。
#[derive(Clone, PartialEq)]
struct Form {
    /// 0 = 新增
    edit_id: i64,
    name: String,
    r#type: String,
    status: String,
    authors: String,
    submit_date: String,
    publish_date: String,
    journal: String,
    description: String,
    loading: bool,
    busy: bool,
    error: String,
}

impl Form {
    /// 新增：类型/状态取首项，两个日期默认今天（旧 useState 初值）。
    fn add() -> Self {
        Form {
            edit_id: 0,
            name: String::new(),
            r#type: OUTCOME_TYPES[0].to_string(),
            status: OUTCOME_STATUSES[0].to_string(),
            authors: String::new(),
            submit_date: today_str(),
            publish_date: today_str(),
            journal: String::new(),
            description: String::new(),
            loading: false,
            busy: false,
            error: String::new(),
        }
    }

    /// 编辑回填：`status ?? 草稿`、日期 `?? 今天`（旧 get_outcome 分支）。
    fn edit_from(o: &ProjectOutcome) -> Self {
        Form {
            edit_id: o.id,
            name: o.name.clone(),
            r#type: o.r#type.clone(),
            status: o
                .status
                .clone()
                .unwrap_or_else(|| OUTCOME_STATUSES[0].to_string()),
            authors: o.authors.clone().unwrap_or_default(),
            submit_date: o.submit_date.clone().unwrap_or_else(today_str),
            publish_date: o.publish_date.clone().unwrap_or_else(today_str),
            journal: o.journal.clone().unwrap_or_default(),
            description: o.description.clone().unwrap_or_default(),
            loading: false,
            busy: false,
            error: String::new(),
        }
    }
}

/// 弹窗状态（旧 dialogOpen / confirmingDelete / confirmAttDelete 三态合一）。
#[derive(Clone, PartialEq)]
enum Dlg {
    /// 新增 / 编辑成果
    Form(Box<Form>),
    /// 批量删除确认（带条数）
    DeleteSel(usize),
    /// 附件删除确认
    DeleteAtt(Box<OutcomeVm>),
}

// ─────────────────────────────────────────────────────────────────────────────
// core 直连（无 IPC）；错误前缀抄 tauri 命令原文
// ─────────────────────────────────────────────────────────────────────────────

fn read_db<T>(what: &str, f: impl FnOnce(&Connection) -> Result<T, DbError>) -> Result<T, String> {
    state::db()
        .with(|c| f(c).map_err(|e| e.to_string()))
        .map_err(|e| format!("{what}: {e}"))
}

/// 写成功后 `state::refresh()`（全体 computed 失效重查）。
fn write_db<T>(what: &str, f: impl FnOnce(&Connection) -> Result<T, DbError>) -> Result<T, String> {
    let out = read_db(what, f);
    if out.is_ok() {
        state::refresh();
    }
    out
}

/// 旧 `refresh()`：按项目/全部拉成果 + `check_attachments` 校验（校验失败不阻断列表）。
fn load_rows(project_id: Option<i64>) -> Result<Vec<OutcomeVm>, String> {
    let list = read_db("查询项目成果失败", |c| match project_id {
        Some(pid) => outcome::list_outcomes_by_project(c, pid),
        None => outcome::list_all_outcomes(c),
    })?;
    let paths: Vec<String> = list.iter().filter_map(|o| o.attachment_path.clone()).collect();
    let mut flags = if paths.is_empty() {
        Vec::new().into_iter()
    } else {
        research_toolset_core::attachments::check_attachments_exist(&paths)
            .into_iter()
            .map(|ok| !ok)
            .collect::<Vec<_>>()
            .into_iter()
    };
    Ok(list
        .iter()
        .map(|o| {
            let miss = o.attachment_path.is_some() && flags.next().unwrap_or(false);
            OutcomeVm::from_model(o, miss)
        })
        .collect())
}

fn load_projects() -> Result<Vec<ProjectVm>, String> {
    read_db("加载项目列表失败", |c| project::list_projects(c)).map(|v| {
        v.into_iter()
            .map(|p| ProjectVm {
                id: p.id,
                name: p.name,
                code: p.financial_code.filter(|s| !s.is_empty()),
            })
            .collect()
    })
}

/// 旧 `dateRange` useMemo：发表/授权日期的 min/max。
fn date_bounds(rows: &[OutcomeVm]) -> (String, String) {
    let mut min = String::new();
    let mut max = String::new();
    for o in rows {
        if o.publish_date.is_empty() {
            continue;
        }
        if min.is_empty() || o.publish_date < min {
            min = o.publish_date.clone();
        }
        if max.is_empty() || o.publish_date > max {
            max = o.publish_date.clone();
        }
    }
    (min, max)
}

/// 旧 `filteredOutcomes` 的单条判定：类型/状态相等 + 关键词 contains
/// （name/authors/journal/description）+ 有发表/授权日期才参与闭区间过滤。
fn outcome_matches(o: &OutcomeVm, kw: &str, ft: &str, fs: &str, start: &str, end: &str) -> bool {
    if ft != ALL_TYPE && o.r#type != ft {
        return false;
    }
    if fs != ALL_STATUS && o.status != fs {
        return false;
    }
    if !kw.is_empty() {
        let hay = format!("{} {} {} {}", o.name, o.authors, o.journal, o.description).to_lowercase();
        if !hay.contains(kw) {
            return false;
        }
    }
    if !o.publish_date.is_empty() {
        let pd = o.publish_date.as_str();
        if !start.is_empty() && pd < start {
            return false;
        }
        if !end.is_empty() && pd > end {
            return false;
        }
    }
    true
}

// ─────────────────────────────────────────────────────────────────────────────
// 皮层积木（样式集中在本段；定高按钮一律 flex_row+items_center+justify_center）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// 描边按钮（旧 `button` 默认皮）
    Normal,
    /// 旧 `.primary-btn`
    Primary,
    /// 旧 `.danger-btn`
    Danger,
}

/// 工具条 / 筛选条 / 弹窗底按钮。
fn btn<L, D, F>(label: L, kind: Kind, disabled: D, on: F) -> AnyElement
where
    L: Fn() -> SharedString + 'static,
    D: Fn() -> bool + 'static,
    F: Fn() + 'static,
{
    button()
        .h(px(30.0))
        .px_3()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(move || theme().radius)
        .disabled(move || disabled())
        .cursor_pointer()
        .bg(move || match kind {
            Kind::Primary => theme().primary,
            Kind::Danger => theme().destructive,
            Kind::Normal => theme().background,
        })
        .text_color(move || match kind {
            Kind::Primary => theme().primary_foreground,
            Kind::Danger => AdaptiveColor::rgb(0xFFFFFF, 0xFFFFFF),
            Kind::Normal => theme().foreground,
        })
        .border(px(1.0))
        .border_color(move || match kind {
            Kind::Normal => theme().border,
            _ => theme().border.opacity(0.0),
        })
        .hover(|s| {
            s.bg(move || match kind {
                Kind::Primary => theme().primary.opacity(0.88),
                Kind::Danger => theme().destructive.opacity(0.88),
                Kind::Normal => theme().accent,
            })
        })
        .active(|s| s.opacity(0.85))
        .on_press(move || on())
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || match kind {
                    Kind::Primary => theme().primary_foreground,
                    Kind::Danger => AdaptiveColor::rgb(0xFFFFFF, 0xFFFFFF),
                    Kind::Normal => theme().foreground,
                }),
        )
        .into_element()
}

/// 固定文案按钮。
fn btn_str(
    label: &'static str,
    kind: Kind,
    disabled: impl Fn() -> bool + 'static,
    on: impl Fn() + 'static,
) -> AnyElement {
    btn(move || SharedString::from(label), kind, disabled, on)
}

/// 受控文本框（`multiline` = 旧 textarea；size = 字号）。
fn field(
    get: impl Fn() -> String + Clone + 'static,
    set: impl Fn(String) + 'static,
    placeholder: &'static str,
    height: f32,
    size: f32,
    multiline: bool,
    readonly: impl Fn() -> bool + Clone + 'static,
) -> AnyElement {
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
        .text_size(px(size))
        .px_2()
        .py(px(5.0))
        .h(px(height))
        .w_full()
        .min_w(px(0.0))
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .text_color(move || {
            if readonly() {
                theme().muted_foreground
            } else {
                theme().foreground
            }
        })
        .bg(move || theme().input);
    if multiline {
        el = el.multiline(true);
    }
    el.into_element()
}

/// 上标签下控件（旧 `.form-group`：列排 gap 4，label 12px --text-secondary）。
fn f_row(
    label: impl IntoReactive<SharedString> + Clone + 'static,
    field: impl IntoElement,
) -> View {
    view()
        .gap(px(4.0))
        .child(
            text(label)
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(field)
}

/// 旧 `.expense-filter label`（13px / --text-secondary）。
fn sub_label(text_value: &'static str) -> AnyElement {
    text(text_value)
        .text_size(px(13.0))
        .flex_shrink_0()
        .text_color(move || theme().muted_foreground)
        .into_element()
}

/// 旧 `.expense-filter > span`（「至」；继承正文 13px --text）。
fn plain_label(text_value: &'static str) -> AnyElement {
    text(text_value)
        .text_size(px(13.0))
        .flex_shrink_0()
        .text_color(move || theme().foreground)
        .into_element()
}

/// 旧 `.voucher-menu-divider`（1px，margin 4px 6px）。
fn divider() -> AnyElement {
    view()
        .h(px(1.0))
        .flex_shrink_0()
        .mx(px(6.0))
        .my(px(4.0))
        .bg(move || theme().border)
        .into_element()
}

/// 旧 `.form-error`（#c62828 / #ffebee / #ef9a9a）。
fn form_error(text_value: impl Fn() -> String + 'static) -> AnyElement {
    dynamic(move || {
        let msg = text_value();
        if msg.is_empty() {
            None
        } else {
            Some(
                view()
                    .px_3()
                    .py(px(8.0))
                    .rounded(px(4.0))
                    .border(px(1.0))
                    .border_color(AdaptiveColor::rgb(0xEF9A9A, 0xEF9A9A))
                    .bg(AdaptiveColor::rgb(0xFFEBEE, 0xFFEBEE))
                    .child(
                        text(msg)
                            .text_size(px(12.0))
                            .text_color(AdaptiveColor::rgb(0xC62828, 0xC62828)),
                    )
                    .into_element(),
            )
        }
    })
    .into_element()
}

/// select 自绘触发器（NSH select 默认触发器不显示当前值）；`width=None` → flex_1。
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
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().background);
    let v = match width {
        Some(w) => v.w(px(w)).flex_shrink_0(),
        None => v.flex_1().min_w(px(0.0)),
    };
    v.child(
        text(label)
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
}

/// 自绘勾选框（旧 `<input type=checkbox>`）。
fn check_box(
    checked: impl Fn() -> bool + Clone + 'static,
    on_toggle: impl Fn() + 'static,
) -> AnyElement {
    button()
        .w(px(18.0))
        .h(px(18.0))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .cursor_pointer()
        .bg({
            let checked = checked.clone();
            move || {
                if checked() {
                    theme().primary
                } else {
                    theme().background
                }
            }
        })
        .on_press(move || on_toggle())
        .child({
            let checked = checked;
            text(move || if checked() { "✓" } else { "" })
                .text_size(px(12.0))
                .text_color(move || theme().primary_foreground)
        })
        .into_element()
}

// ─────────────────── 表格皮（旧 `.table-frame` + `.data-table`） ───────────────────

/// grid 行（旧 `<tr>`；`tpl` = 表头/数据行共用的列模板串）。
fn grid_row(cells: Vec<AnyElement>, tpl: &str, height: f32) -> View {
    view()
        .grid()
        .grid_template_columns(SharedString::from(tpl.to_string()))
        .items_center()
        .gap_0()
        .w_full()
        .h(px(height))
        .flex_shrink_0()
        .child(cells)
}

/// grid 表头行（旧 thead tr：--header-bg + 1px 下边线）。
fn grid_head(cells: Vec<AnyElement>, tpl: &str) -> View {
    grid_row(cells, tpl, 32.0)
        .bg(move || theme().muted)
        .border_b(px(1.0))
        .border_color(move || theme().border)
}

/// grid 表头格（旧 th：12px / --text-secondary / 居中 / 列间 1px 右分隔线；
/// `last` = 旧 `th:last-child { border-right: none }`）。
fn g_head(label: impl IntoReactive<SharedString> + 'static, last: bool) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .justify_center()
        .px_2()
        .min_w(px(0.0))
        .overflow_hidden()
        .border_r(px(1.0))
        .border_color(move || theme().border)
        .when(last, |v| v.border_r(px(0.0)))
        .child(
            text(label)
                .truncate()
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

/// 表头/数据行里的勾选框格（居中，带列分隔线）。
fn g_head_box(inner: AnyElement, last: bool) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .justify_center()
        .min_w(px(0.0))
        .border_r(px(1.0))
        .border_color(move || theme().border)
        .when(last, |v| v.border_r(px(0.0)))
        .child(inner)
        .into_element()
}

/// grid 数据格（旧 td：12px、padding 4/8、默认左对齐、溢出省略）。
fn g_cell(value: impl IntoReactive<SharedString> + 'static) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .px_2()
        .min_w(px(0.0))
        .overflow_hidden()
        .child(
            text(value)
                .truncate()
                .text_size(px(12.0))
                .text_color(move || theme().foreground),
        )
        .into_element()
}

/// grid 容器格（放勾选框 / 附件按钮等非文本内容；`center` = 旧 `.voucher-cell` 居中，
/// `relative` = 旧 `.voucher-cell{position:relative}` 给弹出菜单当定位父）。
fn g_box(content: AnyElement, center: bool, relative: bool) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .min_w(px(0.0))
        .when(center, |v| v.justify_center())
        .when(relative, |v| v.relative())
        .child(content)
        .into_element()
}

/// 旧 `.table-frame`：flex:1 / min-height:0 / 1px 边框 / 圆角 / 内部滚动。
fn table_frame(head: AnyElement, body: AnyElement) -> View {
    view()
        .flex_1()
        .min_h(px(0.0))
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .overflow_hidden()
        .child(head)
        .child(body)
}

/// 旧 `.placeholder-card`（red = 旧 `.hint` 上的内联 #c62828）。
fn placeholder_card(msg: impl Into<SharedString>, red: bool) -> AnyElement {
    let msg = msg.into();
    view()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .rounded(move || theme().radius)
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

// ─────────────────────── 弹窗外壳（旧 `.dialog-overlay/.dialog-container`） ───────────────────────

/// 旧 `.dialog-container`：头（16px/600 + ×）/ 体（padding 20，可滚）/ 足（右贴按钮组）。
///
/// ⚠️ 体用 `.flex_auto()`（`flex:1 1 auto`）而非 `.flex_1()`（`flex:1 1 0`）——卡片只有
/// `max_h` 没有确定高度，basis=0 会让体算成 0 高、表单被夹掉。详见 `fund.rs::modal` 注释。
fn modal(
    title: impl IntoReactive<SharedString> + Clone + 'static,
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
                        .pl(px(20.0))
                        .pr(px(20.0))
                        .py(px(16.0))
                        .flex_shrink_0()
                        .border_b(px(1.0))
                        .border_color(move || theme().border)
                        .child(
                            text(title)
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(close_button(on_close)),
                )
                .child(
                    scroll()
                        .flex_auto()
                        .min_h(px(0.0))
                        .p(px(20.0))
                        .child(view().gap(px(12.0)).child(body)),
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

fn close_button(on_close: impl Fn() + 'static) -> AnyElement {
    view()
        .w(px(24.0))
        .h(px(24.0))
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

// ═════════════════════════════════════════════════════════════════════════════
// 状态层（Ctl）—— 页内信号、core 直连装载、写库与联动动作
// ═════════════════════════════════════════════════════════════════════════════

/// 页面全部状态。Signal / Memo 皆 Copy，回调一律 `Fn` 捕获（不攒 Rc<dyn Fn>）。
#[derive(Clone, Copy)]
struct Ctl {
    /// 项目下拉：None = 全部成果。
    project: Signal<Option<i64>>,
    projects: Signal<Vec<ProjectVm>>,
    rows: Signal<Vec<OutcomeVm>>,
    loading: Signal<bool>,
    /// 旧 `setError` → `操作失败：{error}` 红条。
    error: Signal<String>,
    picked: Signal<Vec<i64>>,
    f_kw: Signal<String>,
    f_type: Signal<String>,
    f_status: Signal<String>,
    f_start: Signal<String>,
    f_end: Signal<String>,
    /// 旧 `boundsInitRef`：日期范围一次性回填。
    bounds_init: Signal<bool>,
    /// 行内附件菜单展开行（-1 = 无）。
    menu_for: Signal<i64>,
    dlg: Signal<Option<Dlg>>,
    /// `on_layout` 实测的表格宽（px 轨道现算）。
    table_w: Signal<f32>,
    tpl: Memo<SharedString>,
    cur_project: Memo<Option<ProjectVm>>,
    filtered: Memo<Vec<OutcomeVm>>,
}

/// 表单忙态现值（旧 `anyLoading` = isSubmitting || isLoadingDetail）。
fn busy_now(ctl: Ctl) -> bool {
    matches!(ctl.dlg.get(), Some(Dlg::Form(f)) if f.busy || f.loading)
}

/// 表单忙态闭包（提交中 / 回填中 → 取消与保存按钮禁用）。
fn form_busy(ctl: Ctl) -> impl Fn() -> bool + Clone + 'static {
    move || busy_now(ctl)
}

impl Ctl {
    /// 旧 `alert(...)` → NSH 原生提示窗（标题「提示」，与同壳另两页一致）。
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

    fn pid(self) -> Option<i64> {
        self.project.get_untracked()
    }

    fn project_by_id(self, id: i64) -> Option<ProjectVm> {
        self.projects
            .get_untracked()
            .into_iter()
            .find(|p| p.id == id)
    }

    /// 旧下拉 onChange：切项目 + 清空勾选。
    fn select_project(self, id: Option<i64>) {
        self.project.set(id);
        self.picked.set(Vec::new());
        self.menu_for.set(-1);
    }

    /// 旧 `refresh()`：拉成果 + 附件核验 + 日期范围一次性回填；失败进红条。
    fn reload(self) {
        self.loading.set(true);
        match load_rows(self.pid()) {
            Ok(rows) => {
                self.rows.set(rows);
                self.error.set(String::new());
                self.init_date_bounds();
            }
            Err(e) => {
                // 旧 refresh() 的 catch：只 setError，allOutcomes 保留上一次结果
                self.error.set(e);
            }
        }
        self.loading.set(false);
    }

    fn reload_projects(self) {
        match load_projects() {
            Ok(list) => self.projects.set(list),
            Err(e) => self.error.set(e),
        }
    }

    /// 旧 `boundsInitRef` 效应：首次拿到数据一次性回填（min/max 或 2020-01-01 ～ 今天）；
    /// 用户手动清空后不再回填。
    fn init_date_bounds(self) {
        if self.bounds_init.get_untracked() {
            return;
        }
        let (min, max) = date_bounds(&self.rows.get_untracked());
        self.bounds_init.set(true);
        if min.is_empty() && max.is_empty() {
            self.f_start.set(EMPTY_RANGE_START.to_string());
            self.f_end.set(today_str());
        } else {
            self.f_start.set(min);
            self.f_end.set(max);
        }
    }

    /// 旧 `resetFilters`：清空关键词/类型/状态 + 日期回默认范围。
    fn reset_filters(self) {
        self.f_kw.set(String::new());
        self.f_type.set(ALL_TYPE.to_string());
        self.f_status.set(ALL_STATUS.to_string());
        let (min, max) = date_bounds(&self.rows.get_untracked());
        self.f_start
            .set(if min.is_empty() { EMPTY_RANGE_START.to_string() } else { min });
        self.f_end.set(if max.is_empty() { today_str() } else { max });
    }

    // ── 勾选 ──

    fn toggle_select(self, id: i64) {
        self.picked.update(|v| match v.iter().position(|x| *x == id) {
            Some(i) => {
                v.remove(i);
            }
            None => v.push(id),
        });
    }

    /// 旧 `toggleSelectAll`：已全选 → 清空，否则全选当前筛选结果。
    fn toggle_select_all(self) {
        let rows = self.filtered.get_untracked();
        let picked = self.picked.get_untracked();
        if picked.len() == rows.len() {
            self.picked.set(Vec::new());
        } else {
            self.picked.set(rows.iter().map(|r| r.id).collect());
        }
    }

    // ── 工具栏三键（alert 文案逐字） ──

    fn open_add(self) {
        if self.pid().is_none() {
            self.info("请先选择一个项目，再添加成果");
            return;
        }
        self.dlg.set(Some(Dlg::Form(Box::new(Form::add()))));
    }

    fn open_edit(self) {
        if self.pid().is_none() {
            self.info("请先选择一个项目，再编辑成果");
            return;
        }
        let picked = self.picked.get_untracked();
        if picked.len() != 1 {
            self.info("请选中一行成果进行编辑");
            return;
        }
        let id = picked[0];
        let detail = read_db("查询成果失败", |c| outcome::get_outcome_by_id(c, id))
            .ok()
            .flatten();
        let form = match detail {
            // 旧：get_outcome 返回 null → 错误条显示在表单内
            Some(o) => Form::edit_from(&o),
            None => Form {
                edit_id: id,
                error: "未找到该成果记录，可能已被删除。".to_string(),
                ..Form::add()
            },
        };
        self.dlg.set(Some(Dlg::Form(Box::new(form))));
    }

    fn ask_delete(self) {
        if self.pid().is_none() {
            self.info("请先选择一个项目，再删除成果");
            return;
        }
        let n = self.picked.get_untracked().len();
        if n == 0 {
            self.info("请先勾选要删除的成果行");
            return;
        }
        self.dlg.set(Some(Dlg::DeleteSel(n)));
    }

    /// 旧 `confirmDelete`：core 事务删库（回填 actionlog，返回附件路径）→ 清盘（失败不致命）
    /// → 清勾选 + refresh；失败 → `setError`（红条）。
    fn confirm_delete(self) {
        let ids = self.picked.get_untracked();
        if ids.is_empty() {
            self.dlg.set(None);
            return;
        }
        match read_db("删除成果失败", |c| outcome::delete_outcomes(c, &ids)) {
            Ok(paths) => {
                for p in paths.iter().flatten() {
                    let _ = research_toolset_core::attachments::delete_attachment(Path::new(p));
                }
                self.picked.set(Vec::new());
                self.dlg.set(None);
                state::refresh();
            }
            Err(e) => {
                self.error.set(e);
                self.dlg.set(None);
            }
        }
    }

    // ── 表单 ──

    fn form(self) -> Option<Form> {
        match self.dlg.get_untracked() {
            Some(Dlg::Form(f)) => Some(*f),
            _ => None,
        }
    }

    fn update_form(self, f: impl FnOnce(&mut Form)) {
        self.dlg.update(|d| {
            if let Some(Dlg::Form(x)) = d.as_mut() {
                f(x);
            }
        });
    }

    /// 表单字段现值（渲染期调用：`get()` = 订阅，字段值才随输入回显）。
    fn form_str(self, get: impl FnOnce(&Form) -> String) -> String {
        match self.dlg.get() {
            Some(Dlg::Form(f)) => get(&f),
            _ => String::new(),
        }
    }

    /// 旧对话框 `handleSubmit` + 页面层 `handleSubmitOutcome`：
    /// 校验仅名称必填；未选项目 → 错误条；分发 add / update（update 不改附件路径）。
    fn submit_form(self) {
        let Some(form) = self.form() else {
            return;
        };
        self.update_form(|f| {
            f.error = String::new();
            f.busy = true;
        });
        if form.name.trim().is_empty() {
            self.update_form(|f| {
                f.error = "成果名称不能为空".to_string();
                f.busy = false;
            });
            return;
        }
        let Some(project_id) = self.pid() else {
            self.update_form(|f| {
                f.error = "请先选择一个项目".to_string();
                f.busy = false;
            });
            return;
        };
        let input = OutcomeInput {
            project_id,
            name: form.name.trim().to_string(),
            r#type: form.r#type.clone(),
            status: trim_opt(&form.status),
            authors: trim_opt(&form.authors),
            submit_date: date_opt(&form.submit_date),
            publish_date: date_opt(&form.publish_date),
            journal: trim_opt(&form.journal),
            description: trim_opt(&form.description),
            // 新增一律 null；编辑不动附件（core update 亦不覆盖该列）
            attachment_path: None,
        };
        let out = if form.edit_id > 0 {
            read_db("更新成果失败", |c| {
                outcome::update_outcome(c, form.edit_id, input)
            })
        } else {
            read_db("新增成果失败", |c| outcome::add_outcome(c, input)).map(|_| ())
        };
        match out {
            Ok(()) => {
                self.dlg.set(None);
                self.picked.set(Vec::new());
                state::refresh();
            }
            Err(e) => self.update_form(|f| {
                f.error = e;
                f.busy = false;
            }),
        }
    }

    // ── 导出 ──

    /// 旧 `selectedProject?.financial_code ?? "全部"` / `?? "项目"`。
    fn code_or(self, fallback: &str) -> String {
        self.cur_project
            .get_untracked()
            .and_then(|p| p.code)
            .unwrap_or_else(|| fallback.to_string())
    }

    /// 旧 `handleExportExcel`：默认名 `成果信息_{code}_{ts}.xlsx`；
    /// 导出范围 = 当前项目全部成果 / 全部模式导出全部（不受筛选影响）。
    fn export_excel(self) {
        let id = self.pid();
        let code = self.code_or("全部");
        let name = format!("成果信息_{code}_{}.xlsx", export_ts());
        spawn(async move {
            let answer = pick_save_path(
                SaveDialog::new()
                    .title("导出成果信息")
                    .file_name(name)
                    .filter(xlsx_filter()),
            )
            .await;
            let Ok(Some(path)) = answer else { return };
            let rows = match read_db("查询成果失败", |c| match id {
                Some(pid) => outcome::list_outcomes_by_project(c, pid),
                None => outcome::list_all_outcomes(c),
            }) {
                Ok(rows) => rows,
                Err(e) => {
                    self.info(format!("导出失败：{e}"));
                    return;
                }
            };
            match excel::export_outcomes_to_xlsx(&path, &rows) {
                Ok(()) => self.info(format!("导出成功：{}", path.display())),
                Err(e) => self.info(format!("导出失败：导出 Excel 失败: {e}")),
            }
        });
    }

    /// 旧 `handleExportAttachments`：拷贝到 `{dir}/成果附件_{financial_code}`，
    /// 缺失文件跳过并计数，重名让位。
    fn export_attachments(self) {
        if self.pid().is_none() {
            self.info("请先选择一个项目（「全部成果」模式不支持导出附件）");
            return;
        }
        let rows: Vec<OutcomeVm> = self
            .filtered
            .get_untracked()
            .into_iter()
            .filter(|o| o.attachment.is_some())
            .collect();
        if rows.is_empty() {
            self.info("当前筛选结果中没有带附件的成果");
            return;
        }
        let code = self.code_or("项目");
        spawn(async move {
            let answer = pick_paths(OpenDialog::folders().title("选择附件保存位置")).await;
            let Ok(Some(dirs)) = answer else { return };
            let Some(dir) = dirs.first() else { return };
            let project_dir = dir.join(format!("成果附件_{code}"));
            let mut count = 0_usize;
            let mut skipped = 0_usize;
            let mut failure: Option<String> = None;
            for o in &rows {
                let Some(p) = o.attachment.as_deref() else {
                    continue;
                };
                if o.missing {
                    // 源文件已被程序外删除：跳过不中断
                    skipped += 1;
                    continue;
                }
                let filename = file_name_of(p);
                let dest = unique_dest(&project_dir, &filename);
                if let Err(err) = copy_file(Path::new(p), &dest) {
                    failure = Some(err);
                    break;
                }
                count += 1;
            }
            match failure {
                Some(err) => self.info(format!("导出附件失败：{err}")),
                None => {
                    let mut msg = format!("导出完成，共 {count} 个成果附件");
                    if skipped > 0 {
                        msg.push_str(&format!("\n（{skipped} 个附件文件缺失，已跳过）"));
                    }
                    if count > 0 {
                        msg.push_str(&format!("\n保存位置：{}", project_dir.display()));
                    }
                    self.info(msg);
                }
            }
        });
    }

    // ── 行内附件（旧 `handleAttachmentAction` 逐动作） ──

    fn attachment_action(self, o: OutcomeVm, action: &'static str) {
        self.menu_for.set(-1);
        let path = o.attachment.clone();
        // 只读动作前置检查：文件已被程序外删除 → 明确提示（view/download/open_path）
        if matches!(action, "view" | "download" | "open_path") && path.is_some() && o.missing {
            self.info(MISSING_HINT);
            return;
        }
        match action {
            "view" => {
                let Some(p) = path else {
                    self.info("附件不存在");
                    return;
                };
                spawn(async move {
                    if let Err(err) = open_path(&p).await {
                        self.info(format!("无法打开附件：{err}"));
                    }
                });
            }
            "open_path" => {
                let Some(p) = path else {
                    self.info("附件不存在");
                    return;
                };
                spawn(async move {
                    if reveal_path(&p).await.is_err() {
                        // 旧兜底：打开所在目录
                        let dir = Path::new(&p)
                            .parent()
                            .map(Path::to_path_buf)
                            .unwrap_or_else(|| PathBuf::from(&p));
                        if let Err(err) = open_path(dir).await {
                            self.info(format!("无法打开附件路径：{err}"));
                        }
                    }
                });
            }
            "download" => {
                let Some(p) = path else {
                    self.info("附件不存在");
                    return;
                };
                let name = file_name_of(&p);
                spawn(async move {
                    let answer = pick_save_path(
                        SaveDialog::new()
                            .title("另存附件")
                            .file_name(name)
                            .filter(all_files_filter()),
                    )
                    .await;
                    let Ok(Some(dest)) = answer else { return };
                    match copy_file(Path::new(&p), &dest) {
                        Ok(()) => self.info(format!("附件已保存到：\n{}", dest.display())),
                        Err(err) => self.info(format!("保存附件失败：{err}")),
                    }
                });
            }
            "upload" | "replace" => {
                spawn(async move {
                    let answer = pick_paths(OpenDialog::files().title("选择成果文件")).await;
                    let Ok(Some(files)) = answer else { return };
                    let Some(source) = files.first() else { return };
                    // 旧：owner = projects.find(p.id === outcome.project_id) ?? selectedProject
                    let owner = self
                        .project_by_id(o.project_id)
                        .or_else(|| self.cur_project.get_untracked());
                    let context = AttachmentContext {
                        financial_code: owner.and_then(|p| p.code),
                        category: Some(o.r#type.clone()),
                        amount: None,
                        date: None,
                        base_folder: Some("outcomes".into()),
                    };
                    let old = o.attachment.as_deref().map(Path::new);
                    match research_toolset_core::attachments::save_attachment(
                        state::db().root_dir(),
                        AttachmentKind::Default,
                        source,
                        &context,
                        old,
                    ) {
                        Ok(new_path) => {
                            let text = new_path.display().to_string();
                            if write_db("更新附件路径失败", |c| {
                                outcome::update_outcome_attachment_path(c, o.id, Some(text))
                            })
                            .is_ok()
                            {
                                self.reload();
                            }
                        }
                        Err(err) => self.info(format!("更新成果附件失败：{err}")),
                    }
                });
            }
            _ => {
                // delete：无路径 → 「没有可删除的附件」；否则开「确认删除附件」自绘框
                if path.is_none() {
                    self.info("没有可删除的附件");
                    return;
                }
                self.dlg.set(Some(Dlg::DeleteAtt(Box::new(o))));
            }
        }
    }

    /// 旧 `executeAttachmentDelete`：删文件 → 路径置空 → refresh。
    fn confirm_attachment_delete(self) {
        let Some(o) = (match self.dlg.get_untracked() {
            Some(Dlg::DeleteAtt(o)) => Some(*o),
            _ => None,
        }) else {
            return;
        };
        self.dlg.set(None);
        let Some(p) = o.attachment.clone() else {
            return;
        };
        spawn(async move {
            if let Err(err) = research_toolset_core::attachments::delete_attachment(Path::new(&p))
            {
                self.info(format!("删除附件失败：{err}"));
                return;
            }
            if write_db("更新附件路径失败", |c| {
                outcome::update_outcome_attachment_path(c, o.id, None)
            })
            .is_ok()
            {
                self.reload();
            }
        });
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// 视图
// ═════════════════════════════════════════════════════════════════════════════

/// 旧 `.expense-toolbar`。
fn toolbar(ctl: Ctl) -> AnyElement {
    let items = move || {
        let mut list = vec![SelectItem::new("", ALL_OUTCOMES)];
        list.extend(
            ctl.projects
                .get()
                .iter()
                .map(|p| SelectItem::new(p.id.to_string(), p.option_label())),
        );
        list
    };
    let label = move || match ctl.cur_project.get() {
        Some(p) => p.option_label(),
        None => ALL_OUTCOMES.to_string(),
    };
    view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap_2()
        .flex_shrink_0()
        .child(
            text("项目成果 -")
                .text_size(px(12.0))
                .flex_shrink_0()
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
                .placeholder(ALL_OUTCOMES)
                .min_w(px(240.0))
                .h(px(28.0))
                .trigger(sel_trigger(label, Some(240.0), 28.0))
                .on_change(move |v: &Option<SharedString>| {
                    ctl.select_project(v.as_deref().and_then(|s| s.parse().ok()));
                }),
        )
        // 旧 `.page-title`：16px/600；`.expense-toolbar .page-title{margin-right:auto}`
        .child(
            text("成果管理")
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .flex_shrink_0(),
        )
        .child(view().flex_1().min_w(px(0.0)))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_shrink_0()
                .child(btn_str("添加成果", Kind::Primary, || false, move || {
                    ctl.open_add()
                }))
                .child(btn_str(
                    "编辑成果",
                    Kind::Normal,
                    {
                        let picked = ctl.picked;
                        let project = ctl.project;
                        move || picked.get().len() != 1 || project.get().is_none()
                    },
                    move || ctl.open_edit(),
                ))
                .child(btn_str(
                    "删除成果",
                    Kind::Danger,
                    {
                        let picked = ctl.picked;
                        let project = ctl.project;
                        move || picked.get().is_empty() || project.get().is_none()
                    },
                    move || ctl.ask_delete(),
                )),
        )
        .into_element()
}

/// 旧 `.expense-filter`（13px / gap 6 / padding 8 12 / bg --bg / 1px border）。
fn filter_bar(ctl: Ctl) -> AnyElement {
    let type_items = move || {
        let mut v = vec![SelectItem::new(ALL_TYPE, ALL_TYPE)];
        v.extend(OUTCOME_TYPES.iter().map(|t| SelectItem::new(*t, *t)));
        v
    };
    let status_items = move || {
        let mut v = vec![SelectItem::new(ALL_STATUS, ALL_STATUS)];
        v.extend(OUTCOME_STATUSES.iter().map(|s| SelectItem::new(*s, *s)));
        v
    };
    view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(6.0))
        .px_3()
        .py(px(8.0))
        .flex_shrink_0()
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().muted.opacity(0.35))
        .child(sub_label("关键词:"))
        .child(
            view()
                .w(px(150.0))
                .flex_shrink_0()
                .child(field(
                    move || ctl.f_kw.get(),
                    move |v| ctl.f_kw.set(v),
                    "按名称/作者/期刊······",
                    28.0,
                    13.0,
                    false,
                    || false,
                )),
        )
        .child(sub_label("类型:"))
        .child(
            select().popup_class(crate::ui::POPUP_CLASS)
                .item_class(crate::ui::ITEM_CLASS)
                .render_item(|i: &nsh_base::SelectEntry| crate::ui::sel_item(i))
                .offset(px(4.0))
                .items(type_items)
                .value(move || {
                    SelectValue::Controlled(Some(SharedString::from(ctl.f_type.get())))
                })
                .trigger(sel_trigger(move || ctl.f_type.get(), Some(110.0), 28.0))
                .w(px(110.0))
                .h(px(28.0))
                .on_change(move |v: &Option<SharedString>| {
                    if let Some(v) = v {
                        ctl.f_type.set(v.to_string());
                    }
                }),
        )
        .child(sub_label("状态:"))
        .child(
            select().popup_class(crate::ui::POPUP_CLASS)
                .item_class(crate::ui::ITEM_CLASS)
                .render_item(|i: &nsh_base::SelectEntry| crate::ui::sel_item(i))
                .offset(px(4.0))
                .items(status_items)
                .value(move || {
                    SelectValue::Controlled(Some(SharedString::from(ctl.f_status.get())))
                })
                .trigger(sel_trigger(move || ctl.f_status.get(), Some(120.0), 28.0))
                .w(px(120.0))
                .h(px(28.0))
                .on_change(move |v: &Option<SharedString>| {
                    if let Some(v) = v {
                        ctl.f_status.set(v.to_string());
                    }
                }),
        )
        .child(sub_label("发表/授权日期:"))
        .child(
            view()
                .w(px(120.0))
                .flex_shrink_0()
                .child(crate::ui::date_field(
                    move || ctl.f_start.get(),
                    move |v| ctl.f_start.set(v),
                    "YYYY-MM-DD",
                    28.0,
                    -1.0,
                    || {},
                )),
        )
        .child(plain_label("至"))
        .child(
            view()
                .w(px(120.0))
                .flex_shrink_0()
                .child(crate::ui::date_field(
                    move || ctl.f_end.get(),
                    move |v| ctl.f_end.set(v),
                    "YYYY-MM-DD",
                    28.0,
                    -1.0,
                    || {},
                )),
        )
        .child(btn_str("重置筛选", Kind::Normal, || false, move || {
            ctl.reset_filters()
        }))
        // 旧 `.filter-actions{margin-left:auto}` → 弹性垫开
        .child(view().flex_1().min_w(px(0.0)))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_shrink_0()
                .child(btn_str("导出信息", Kind::Normal, || false, move || {
                    ctl.export_excel()
                }))
                .child(btn_str("导出附件", Kind::Normal, || false, move || {
                    ctl.export_attachments()
                })),
        )
        .into_element()
}

/// 旧 thead tr（成果表无排序交互）。
fn table_head(ctl: Ctl) -> AnyElement {
    let tpl = ctl.tpl.get();
    let head = vec![
        g_head_box(
            check_box(
                {
                    let filtered = ctl.filtered;
                    let picked = ctl.picked;
                    move || {
                        let rows = filtered.get();
                        !rows.is_empty() && picked.get().len() == rows.len()
                    }
                },
                move || ctl.toggle_select_all(),
            ),
            false,
        ),
        g_head("成果名称", false),
        g_head("类型", false),
        g_head("状态", false),
        g_head("作者/完成人", false),
        g_head("投稿/申请日期", false),
        g_head("发表/授权日期", false),
        g_head("期刊/授权单位", false),
        g_head("描述", false),
        g_head("成果附件", true),
    ];
    grid_head(head, tpl.as_str()).into_element()
}

/// 一支成果行（grid 行；附件列带行内按钮 + 弹出菜单；旧 `tr:last-child td` 去下边线）。
fn outcome_row(ctl: Ctl, o: OutcomeVm, last: bool) -> AnyElement {
    let id = o.id;
    let tpl = ctl.tpl.get();
    let has = o.attachment.is_some();
    let missing = o.missing;
    let for_menu = o.clone();
    grid_row(
        vec![
            g_box(
                check_box(
                    {
                        let picked = ctl.picked;
                        move || picked.get().iter().any(|x| *x == id)
                    },
                    move || ctl.toggle_select(id),
                ),
                false,
                false,
            ),
            g_cell(o.name.clone()),
            g_cell(o.r#type.clone()),
            g_cell(o.status.clone()),
            g_cell(o.authors.clone()),
            g_cell(o.submit_date.clone()),
            g_cell(o.publish_date.clone()),
            g_cell(o.journal.clone()),
            g_cell(o.description.clone()),
            attach_cell(ctl, id, has, missing, for_menu),
        ],
        tpl.as_str(),
        32.0,
    )
    .when(!last, |v| {
        v.border_b(px(1.0)).border_color(move || theme().border.opacity(0.4))
    })
    .hover(|s| s.bg(move || theme().muted.opacity(0.35)))
    .into_element()
}

/// 附件格（旧 `.voucher-cell`：relative + 居中 + 按钮 + 弹出菜单）。
fn attach_cell(ctl: Ctl, id: i64, has: bool, missing: bool, for_menu: OutcomeVm) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .justify_center()
        .relative()
        .min_w(px(0.0))
        .child(attach_btn(ctl, id, has, missing))
        .child(when(
            move || ctl.menu_for.get() == id,
            move || attach_menu(ctl, for_menu.clone()),
        ))
        .into_element()
}

/// 旧 `.voucher-btn`（28×28；有附件=📎 蓝、缺失红、无附件=＋）。
fn attach_btn(ctl: Ctl, id: i64, has: bool, missing: bool) -> AnyElement {
    let title = if has {
        if missing {
            "附件文件缺失（点击查看处理）"
        } else {
            "管理附件"
        }
    } else {
        "添加附件"
    };
    let glyph = if has { "📎" } else { "＋" };
    view()
        .w(px(28.0))
        .h(px(28.0))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .border(px(1.0))
        .border_color(move || {
            if missing {
                AdaptiveColor::rgb(0xE0A3A3, 0xE0A3A3)
            } else if has {
                theme().primary.opacity(0.4)
            } else {
                theme().border
            }
        })
        .bg(move || theme().background)
        .tooltip(crate::ui::tip(text(title)))
        .cursor_pointer()
        .hover(|s| s.bg(move || theme().muted.opacity(0.5)))
        .on_press(move || {
            let open = ctl.menu_for.get_untracked() == id;
            ctl.menu_for.set(if open { -1 } else { id });
        })
        .child(
            text(glyph)
                .text_size(px(14.0))
                .text_color(move || {
                    if missing {
                        theme().destructive
                    } else if has {
                        theme().primary
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
        .into_element()
}

/// 旧 `.voucher-menu`：有附件 = 查看 / 路径 / 下载 / 替换 / ─ / 删除；无附件 = 上传附件。
fn attach_menu(ctl: Ctl, o: OutcomeVm) -> AnyElement {
    let has = o.attachment.is_some();
    view()
        .absolute()
        .top(px(30.0))
        .left(px(0.0))
        .min_w(px(110.0))
        .p_1()
        .z_index(100)
        .rounded(move || theme().radius)
        .bg(move || theme().popover)
        .text_color(move || theme().popover_foreground)
        .border(px(1.0))
        .border_color(move || theme().border)
        .child(if has {
            vec![
                attach_item(ctl, "查看", o.clone(), "view"),
                attach_item(ctl, "路径", o.clone(), "open_path"),
                attach_item(ctl, "下载", o.clone(), "download"),
                attach_item(ctl, "替换", o.clone(), "replace"),
                divider(),
                attach_item(ctl, "删除", o.clone(), "delete"),
            ]
        } else {
            vec![attach_item(ctl, "上传附件", o.clone(), "upload")]
        })
        .into_element()
}

fn attach_item(ctl: Ctl, label: &'static str, o: OutcomeVm, action: &'static str) -> AnyElement {
    let danger = action == "delete";
    view()
        .w_full()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(4.0))
        .cursor_pointer()
        .hover(|s| s.bg(move || theme().accent))
        .on_press(move || ctl.attachment_action(o.clone(), action))
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || {
                    if danger {
                        theme().destructive
                    } else {
                        theme().foreground
                    }
                }),
        )
        .into_element()
}

/// 表体（旧 tbody：0 行 → 「暂无成果记录」colSpan 居中占位）。
fn table_body(ctl: Ctl) -> Vec<AnyElement> {
    let rows = ctl.filtered.get();
    if rows.is_empty() {
        return vec![view()
            .w_full()
            .items_center()
            .justify_center()
            .py(px(24.0))
            .child(
                text("暂无成果记录")
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground),
            )
            .into_element()];
    }
    let n = rows.len();
    rows.into_iter()
        .enumerate()
        .map(|(i, o)| outcome_row(ctl, o, i + 1 == n))
        .collect()
}

/// 成果表单弹窗（旧 `OutcomeFormDialog`，560 宽；无附件字段、无文件选择器）。
fn form_dialog(ctl: Ctl) -> AnyElement {
    let Some(form) = ctl.form() else {
        return view().into_element();
    };
    let title = if form.edit_id > 0 {
        "编辑成果信息"
    } else {
        "新增成果信息"
    };
    let body = view()
        .gap(px(12.0))
        .child(form_error(move || ctl.form_str(|f| f.error.clone())))
        .child(f_row(
            "成果名称 *",
            field(
                move || ctl.form_str(|f| f.name.clone()),
                move |v| ctl.update_form(|f| f.name = v),
                "请输入成果名称，必填",
                30.0,
                12.0,
                false,
                move || false,
            ),
        ))
        .child(f_row(
            "成果类型",
            {
                let items = move || {
                    OUTCOME_TYPES
                        .iter()
                        .map(|t| SelectItem::new(*t, *t))
                        .collect::<Vec<_>>()
                };
                select().popup_class(crate::ui::POPUP_CLASS)
                    .item_class(crate::ui::ITEM_CLASS)
                    .render_item(|i: &nsh_base::SelectEntry| crate::ui::sel_item(i))
                    .offset(px(4.0))
                    .items(items)
                    .value(move || {
                        SelectValue::Controlled(Some(SharedString::from(
                            ctl.form_str(|f| f.r#type.clone()),
                        )))
                    })
                    .trigger(sel_trigger(
                        move || ctl.form_str(|f| f.r#type.clone()),
                        None,
                        30.0,
                    ))
                    .h(px(30.0))
                    .on_change(move |v: &Option<SharedString>| {
                        if let Some(v) = v {
                            let owned = v.to_string();
                            ctl.update_form(|f| f.r#type = owned);
                        }
                    })
            },
        ))
        .child(f_row(
            "成果状态",
            {
                let items = move || {
                    OUTCOME_STATUSES
                        .iter()
                        .map(|s| SelectItem::new(*s, *s))
                        .collect::<Vec<_>>()
                };
                select().popup_class(crate::ui::POPUP_CLASS)
                    .item_class(crate::ui::ITEM_CLASS)
                    .render_item(|i: &nsh_base::SelectEntry| crate::ui::sel_item(i))
                    .offset(px(4.0))
                    .items(items)
                    .value(move || {
                        SelectValue::Controlled(Some(SharedString::from(
                            ctl.form_str(|f| f.status.clone()),
                        )))
                    })
                    .trigger(sel_trigger(
                        move || ctl.form_str(|f| f.status.clone()),
                        None,
                        30.0,
                    ))
                    .h(px(30.0))
                    .on_change(move |v: &Option<SharedString>| {
                        if let Some(v) = v {
                            let owned = v.to_string();
                            ctl.update_form(|f| f.status = owned);
                        }
                    })
            },
        ))
        .child(f_row(
            "作者/完成人",
            field(
                move || ctl.form_str(|f| f.authors.clone()),
                move |v| ctl.update_form(|f| f.authors = v),
                "请输入作者或完成人",
                66.0,
                12.0,
                true,
                move || false,
            ),
        ))
        .child(f_row(
            "投稿/申请日期",
            crate::ui::date_field(
                move || ctl.form_str(|f| f.submit_date.clone()),
                move |v| ctl.update_form(|f| f.submit_date = v),
                "YYYY-MM-DD",
                30.0,
                -1.0,
                || {},
            ),
        ))
        .child(f_row(
            "发表/授权日期",
            crate::ui::date_field(
                move || ctl.form_str(|f| f.publish_date.clone()),
                move |v| ctl.update_form(|f| f.publish_date = v),
                "YYYY-MM-DD",
                30.0,
                -1.0,
                || {},
            ),
        ))
        .child(f_row(
            "期刊/授权单位",
            field(
                move || ctl.form_str(|f| f.journal.clone()),
                move |v| ctl.update_form(|f| f.journal = v),
                "请输入期刊或授权单位",
                30.0,
                12.0,
                false,
                move || false,
            ),
        ))
        .child(f_row(
            "成果描述",
            field(
                move || ctl.form_str(|f| f.description.clone()),
                move |v| ctl.update_form(|f| f.description = v),
                "请输入成果描述",
                88.0,
                12.0,
                true,
                move || false,
            ),
        ));
    modal(
        title,
        560.0,
        move || ctl.dlg.set(None),
        body,
        vec![
            btn_str("取消", Kind::Normal, form_busy(ctl), {
                let ctl = ctl;
                move || ctl.dlg.set(None)
            })
            .into_element(),
            btn(
                move || {
                    SharedString::from(if busy_now(ctl) { "保存中..." } else { "保存" })
                },
                Kind::Primary,
                form_busy(ctl),
                move || ctl.submit_form(),
            )
            .into_element(),
        ],
    )
}

/// 旧「确认删除」自绘框（400 宽；正文带条数；按钮 取消 / 确认删除(primary)）。
fn delete_dialog(ctl: Ctl) -> AnyElement {
    modal(
        "确认删除",
        400.0,
        move || ctl.dlg.set(None),
        view().child(
            text(move || {
                let n = match ctl.dlg.get() {
                    Some(Dlg::DeleteSel(n)) => n,
                    _ => 0,
                };
                DELETE_BODY.replace("{n}", &n.to_string())
            })
            .text_size(px(12.0))
            .text_color(move || theme().foreground),
        ),
        vec![
            btn_str("取消", Kind::Normal, || false, {
                let ctl = ctl;
                move || ctl.dlg.set(None)
            })
            .into_element(),
            btn_str("确认删除", Kind::Primary, || false, move || {
                ctl.confirm_delete()
            })
            .into_element(),
        ],
    )
}

/// 旧「确认删除附件」自绘框（400 宽）。
fn attachment_delete_dialog(ctl: Ctl) -> AnyElement {
    modal(
        "确认删除附件",
        400.0,
        move || ctl.dlg.set(None),
        view().child(
            text("确定要删除该成果的附件文件吗？此操作不可恢复。")
                .text_size(px(12.0))
                .text_color(move || theme().foreground),
        ),
        vec![
            btn_str("取消", Kind::Normal, || false, {
                let ctl = ctl;
                move || ctl.dlg.set(None)
            })
            .into_element(),
            btn_str("确认删除", Kind::Primary, || false, move || {
                ctl.confirm_attachment_delete()
            })
            .into_element(),
        ],
    )
}

/// 弹窗层（三个自绘框互斥；旧页同帧最多一个）。
/// 条件用 tracked `dlg`，子树构建用 `get_untracked`——避免每次输入都重建子树抢走输入焦点。
fn dialog_layer(ctl: Ctl) -> Vec<AnyElement> {
    vec![
        when(move || ctl.dlg.get().is_some(), move || {
            match ctl.dlg.get_untracked() {
                Some(Dlg::Form(_)) => form_dialog(ctl),
                Some(Dlg::DeleteSel(_)) => delete_dialog(ctl),
                Some(Dlg::DeleteAtt(_)) => attachment_delete_dialog(ctl),
                None => view().into_element(),
            }
        })
        .into_element(),
    ]
}

#[component]
pub fn Page() -> impl IntoElement {
    let project = signal(Option::<i64>::None);
    let projects = signal(Vec::<ProjectVm>::new());
    let rows = signal(Vec::<OutcomeVm>::new());
    let loading = signal(true);
    let error = signal(String::new());
    let picked = signal(Vec::<i64>::new());
    let f_kw = signal(String::new());
    let f_type = signal(ALL_TYPE.to_string());
    let f_status = signal(ALL_STATUS.to_string());
    let f_start = signal(String::new());
    let f_end = signal(String::new());
    let bounds_init = signal(false);
    let menu_for = signal(-1_i64);
    let dlg = signal(None::<Dlg>);
    let table_w = signal(0_f32);

    // 派生：px 轨道模板（on_layout 实测宽现算）/ 当前项目 / 内存筛选结果
    let tpl = computed(move || SharedString::from(cols_tpl(table_w.get())));
    let cur_project = computed(move || match project.get() {
        Some(id) => projects.get().into_iter().find(|p| p.id == id),
        None => None,
    });
    let filtered = computed(move || {
        let kw = f_kw.get().trim().to_lowercase();
        let ft = f_type.get();
        let fs = f_status.get();
        let start = f_start.get();
        let end = f_end.get();
        rows.get()
            .into_iter()
            .filter(|o| outcome_matches(o, &kw, &ft, &fs, &start, &end))
            .collect()
    });

    let ctl = Ctl {
        project,
        projects,
        rows,
        loading,
        error,
        picked,
        f_kw,
        f_type,
        f_status,
        f_start,
        f_end,
        bounds_init,
        menu_for,
        dlg,
        table_w,
        tpl,
        cur_project,
        filtered,
    };

    // 旧 useEffect[]（项目列表）与 useEffect[projectChoice]（成果 + 附件核验），
    // 外加任何写库后的 refresh()。
    effect(move || {
        let _ = state::touch();
        ctl.reload_projects();
    });
    let project_for_effect = project;
    effect(move || {
        let _ = state::touch();
        let _ = project_for_effect.get();
        ctl.reload();
    });

    view()
        .flex_1()
        .min_h(px(0.0))
        .overflow_hidden()
        .gap(px(12.0))
        .child(toolbar(ctl))
        // 旧 `{error && <div className="placeholder-card">操作失败：…</div>}`
        .child(dynamic(move || match ctl.error.get() {
            e if e.is_empty() => vec![],
            e => vec![placeholder_card(format!("操作失败：{e}"), true)],
        }))
        .child(filter_bar(ctl))
        // 旧 `{loading ? <placeholder> : <table-frame>}`
        .child(dynamic(move || {
            if ctl.loading.get() {
                return vec![placeholder_card("正在加载成果数据…", false)];
            }
            vec![table_frame(table_head(ctl), table_body_dyn(ctl))
                .on_layout(move |b: &Bounds<Points>| {
                    // 扣掉 .table-frame 左右各 1px 边框 → 行容器可用宽
                    let w = (b.size.width.0 - 2.0).round();
                    if ctl.table_w.get_untracked() != w {
                        ctl.table_w.set(w);
                    }
                })
                .into_element()]
        }))
        .child(dialog_layer(ctl))
        .into_element()
}

/// 表体滚动区（旧 .table-frame 内 overflow:auto；每行 grid + 同一 template）。
fn table_body_dyn(ctl: Ctl) -> AnyElement {
    scroll()
        .flex_1()
        .min_h(px(0.0))
        .child(dynamic(move || table_body(ctl)))
        .into_element()
}
