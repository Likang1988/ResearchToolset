//! 设置页（旧 React `src/pages/SettingsPage.tsx` 逐条复刻）。
//!
//! 六张可展开卡片：外观主题（浅色/深色/跟随系统 单选）/ 数据库（当前路径 + 切换 +
//! 恢复默认）/ 系统维护（重建支出统计，确认弹窗）/ 软件简介 / 使用帮助 / 操作日志
//! （类型·动作·关键词·时间筛选 + 200 条/页「加载更多」+ 原/新数据字段级 diff +
//! 清理旧日志弹窗（保留天数可编辑，默认 180））。
//!
//! 命令语义对齐旧 Tauri 壳（db_path / open_database / reset_database /
//! rebuild_expense_stats / query_action_logs / action_log_facets /
//! prune_action_logs）；数据直调 `research_toolset_core` + `crate::state::db()`，
//! 写库后 `state::refresh()` 让全站重拉（旧页 `window.location.reload()` 的等价物）。
//!
//! 主题偏好按壳约定落 `state::db().default_path().parent()/nsh_theme.txt`
//! （light/dark；跟随系统 = 删文件），与 `lib.rs::apply_saved_theme` 对齐。
//!
//! NSH 0.7.2 约定：状态一律 `Signal`，只在组件体内创建，绝不在 `dynamic` 闭包内；
//! 日志表 grid + px 轨道（宽用 `on_layout` 实测，表头/数据行共用同一模板串）；
//! `select().popup_class(crate::ui::POPUP_CLASS)` 自绘 `.trigger(...)`；日期条件用文本框 + `YYYY-MM-DD` 占位符。

use std::path::PathBuf;
use std::rc::Rc;

use nsh_base::{button, dialog, input, radio, radio_group, select, theme, SelectItem, SelectValue};
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;
use nsh_core::LineHeight;
use serde_json::Value as Json;

use research_toolset_core::logging::{self, LogQuery};
use research_toolset_core::models::Actionlog;
use research_toolset_core::services::expense;

use crate::state;

// ─────────────────────────────────────────────────────────────────────────────
// 常量（照旧页）
// ─────────────────────────────────────────────────────────────────────────────

/// 旧 `LOG_PAGE = 200`：「加载更多」每次再取 200 条。
const LOG_PAGE: i64 = 200;
/// 旧 `keepDays` 初值。
const KEEP_DAYS_DEFAULT: i64 = 180;
/// 筛选下拉首项（= 不过滤，旧 `<option value="">`）。
const ALL_TYPE: &str = "全部类型";
const ALL_ACTION: &str = "全部动作";

/// 日志表定宽列（px）：时间（nowrap）/ 类型 / 动作。
const T_TIME: f32 = 150.0;
const T_TYPE: f32 = 76.0;
const T_ACTION: f32 = 76.0;
/// 弹性列最小宽：描述 / 相关信息 / 原数据 / 新数据（旧 `.help-log-cell-diff{min-width:120}`）。
const FLEX_MIN: [f32; 4] = [160.0, 120.0, 120.0, 120.0];
/// 弹性列分配权重。
const FLEX_W: [f32; 4] = [1.0, 0.75, 1.25, 1.25];
const FLEX_W_SUM: f32 = 4.25;
/// 旧 `.help-log-cell-diff { max-width: 260px }`。
const DIFF_MAX: f32 = 260.0;
/// 表格自然最小总宽（窗口更窄时按此保底，右侧裁剪）。
const NATURAL_W: f32 =
    T_TIME + T_TYPE + T_ACTION + FLEX_MIN[0] + FLEX_MIN[1] + FLEX_MIN[2] + FLEX_MIN[3];

// ─────────────────────────────────────────────────────────────────────────────
// 展示用日志行（old/new 在建行时算成字段级 diff 文本）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq, Default)]
struct LogRow {
    id: i64,
    time: SharedString,
    type_: SharedString,
    action: SharedString,
    desc: SharedString,
    related: SharedString,
    /// 原数据列（字段级 diff 文本，每行 `字段: 值`）
    old: SharedString,
    /// 新数据列（同上）
    new: SharedString,
}

impl LogRow {
    fn of(l: &Actionlog) -> Self {
        LogRow {
            id: l.id,
            time: l.timestamp.clone().unwrap_or_default().into(),
            type_: l.r#type.clone().into(),
            action: l.action.clone().into(),
            desc: l.description.clone().into(),
            related: l.related_info.clone().unwrap_or_default().into(),
            old: diff_text(true, l.old_data.as_deref(), l.new_data.as_deref()).into(),
            new: diff_text(false, l.old_data.as_deref(), l.new_data.as_deref()).into(),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// JSON 字段级 diff（旧 findDiff / fmtValue / FIELD_LABELS / diffText）
// ─────────────────────────────────────────────────────────────────────────────

/// JSON 快照里的英文字段名 → 中文显示名（查不到回退原名）。
fn field_label(key: &str) -> Option<&'static str> {
    Some(match key {
        "name" => "名称",
        "financial_code" => "财务编号",
        "project_code" => "项目编号",
        "project_type" => "类型",
        "start_date" => "开始日期",
        "end_date" => "结束日期",
        "total_budget" => "总经费",
        "director" => "负责人",
        "year" => "年度",
        "amount" => "金额",
        "category" => "经费类别",
        "content" => "事由",
        "date" => "日期",
        "supplier" => "供应商",
        "specification" => "规格型号",
        "unit" => "单位",
        "quantity" => "数量",
        "unit_price" => "单价",
        "remarks" => "备注",
        "voucher_path" => "凭证文件",
        "contract_no" => "合同编号",
        "invoice_no" => "发票号",
        "code" => "编码",
        "status" => "状态",
        "progress" => "进度",
        "duration" => "工期",
        "responsible" => "负责人",
        "level" => "层级",
        "id" => "ID",
        _ => return None,
    })
}

/// 旧 `fmtValue`：null/undefined → 空串；字符串原样；数字/布尔转文本；对象紧凑 JSON。
fn fmt_value(v: &Json) -> String {
    match v {
        Json::Null => String::new(),
        Json::String(s) => s.clone(),
        Json::Bool(b) => b.to_string(),
        Json::Number(n) => {
            // JS `String(2)` == "2"：serde 把整值浮点打成 "2.0"，抹掉尾巴的 .0
            let s = n.to_string();
            match s.strip_suffix(".0") {
                Some(head) if !head.contains('.') && !head.contains('e') => head.to_string(),
                _ => s,
            }
        }
        other => other.to_string(),
    }
}

/// 旧 `try { JSON.parse(x) } catch { x }`，空/缺失 → null；非 JSON 文本按原串处理。
fn parse_side(s: Option<&str>) -> Option<Json> {
    let raw = s?;
    if raw.is_empty() {
        return None;
    }
    Some(serde_json::from_str::<Json>(raw).unwrap_or_else(|_| Json::String(raw.to_string())))
}

fn is_obj(v: &Json) -> bool {
    matches!(v, Json::Object(_))
}

/// 旧 `ov !== nv`：标量按值比；对象/数组是引用，恒不等。
fn differs(a: Option<&Json>, b: Option<&Json>) -> bool {
    match (a, b) {
        (None, None) => false,
        (Some(x), Some(y)) => is_obj(x) || is_obj(y) || x != y,
        _ => true,
    }
}

/// 旧 `findDiff` + `diffText`：单侧为 null → 整侧全量；两侧都是对象 → 逐键比较；
/// 其余不同 → 整值一行。该侧为 null/空的字段不显示（避免 null 噪音）。
fn diff_text(old_side: bool, old_data: Option<&str>, new_data: Option<&str>) -> String {
    let old_obj = parse_side(old_data);
    let new_obj = parse_side(new_data);
    let mut lines: Vec<String> = Vec::new();
    let mut push = |key: &str, val: Option<&Json>| {
        let text = fmt_value(val.unwrap_or(&Json::Null));
        if text.is_empty() {
            return;
        }
        if key.is_empty() {
            lines.push(text);
        } else {
            lines.push(format!("{}: {text}", field_label(key).unwrap_or(key)));
        }
    };

    match (&old_obj, &new_obj) {
        (None, None) => {}
        // 一侧为 null：有值的那一侧全量展示
        (Some(o), None) | (None, Some(o)) => {
            let shown_side_is_old = old_obj.is_some();
            if shown_side_is_old == old_side {
                match o {
                    Json::Object(map) => {
                        for (k, v) in map {
                            push(k, Some(v));
                        }
                    }
                    other => push("", Some(other)),
                }
            }
        }
        // 两侧都是对象：键集并集逐键比
        (Some(o), Some(n)) if is_obj(o) && is_obj(n) => {
            let mo = o.as_object().expect("object");
            let mn = n.as_object().expect("object");
            for (k, ov) in mo {
                let nv = mn.get(k);
                if differs(Some(ov), nv) {
                    push(k, if old_side { Some(ov) } else { nv });
                }
            }
            for (k, nv) in mn {
                if !mo.contains_key(k) {
                    push(k, if old_side { None } else { Some(nv) });
                }
            }
        }
        (Some(o), Some(n)) => {
            if differs(Some(o), Some(n)) {
                push("", if old_side { Some(o) } else { Some(n) });
            }
        }
    }
    lines.join("\n")
}

/// grid 列模板：只写 px 轨道（`1fr`/`minmax()` 会按 track MAX 撑开）。
/// 表头行与每个数据行共用同一串，逐列对齐。
fn cols_tpl(width: f32) -> String {
    let fixed = T_TIME + T_TYPE + T_ACTION;
    let flex_min_sum: f32 = FLEX_MIN.iter().sum();
    let avail = (width - fixed).max(flex_min_sum);
    let extra = (avail - flex_min_sum).max(0.0);
    let mut w = FLEX_MIN;
    for i in 0..4 {
        w[i] += extra * FLEX_W[i] / FLEX_W_SUM;
    }
    // diff 列不超旧 max-width 260，多出的宽度回补给描述/相关信息
    let mut back = 0.0;
    for i in 2..4 {
        if w[i] > DIFF_MAX {
            back += w[i] - DIFF_MAX;
            w[i] = DIFF_MAX;
        }
    }
    if back > 0.0 {
        let sum = FLEX_W[0] + FLEX_W[1];
        w[0] += back * FLEX_W[0] / sum;
        w[1] += back * FLEX_W[1] / sum;
    }
    format!(
        "{T_TIME}px {T_TYPE}px {T_ACTION}px {:.1}px {:.1}px {:.1}px {:.1}px",
        w[0], w[1], w[2], w[3]
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// 主题持久化（lib.rs::apply_saved_theme 约定：nsh_theme.txt = light/dark，
// 跟随系统 = 删文件）
// ─────────────────────────────────────────────────────────────────────────────

fn theme_file() -> PathBuf {
    state::db()
        .default_path()
        .parent()
        .map(|d| d.join("nsh_theme.txt"))
        .unwrap_or_else(|| PathBuf::from("nsh_theme.txt"))
}

fn load_theme() -> Appearance {
    match std::fs::read_to_string(theme_file())
        .ok()
        .as_deref()
        .map(str::trim)
    {
        Some("light") => Appearance::Light,
        Some("dark") => Appearance::Dark,
        _ => Appearance::System,
    }
}

fn save_theme(mode: Appearance) {
    let file = theme_file();
    let name = match mode {
        Appearance::System => {
            let _ = std::fs::remove_file(&file);
            return;
        }
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&file, name);
}

// ─────────────────────────────────────────────────────────────────────────────
// 控制柄（Signal 全 Copy：结构体本身 Copy，闭包按值捕获即可）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Ctl {
    // 外观主题
    theme_mode: Signal<Appearance>,
    // 数据库
    db_busy: Signal<bool>,
    db_error: Signal<Option<SharedString>>,
    // 系统维护
    rebuild_busy: Signal<bool>,
    rebuild_msg: Signal<Option<SharedString>>,
    confirm_rebuild: Signal<bool>,
    // 操作日志：筛选
    type_sel: Signal<String>,
    action_sel: Signal<String>,
    kw_draft: Signal<String>,
    kw: Signal<String>,
    f_start: Signal<String>,
    f_end: Signal<String>,
    // 操作日志：状态
    loading: Signal<bool>,
    log_error: Signal<Option<SharedString>>,
    logs: Signal<Vec<LogRow>>,
    total: Signal<i64>,
    pages: Signal<i64>,
    types: Signal<Vec<SharedString>>,
    actions: Signal<Vec<SharedString>>,
    // 操作日志：清理
    keep_days: Signal<i64>,
    confirm_prune: Signal<bool>,
    prune_busy: Signal<bool>,
    prune_msg: Signal<Option<SharedString>>,
    // 表格实测宽（px 轨道现算）
    table_w: Signal<f32>,
}

/// 旧 `f.x || null`：空白条件不过滤。
fn opt(s: String) -> Option<String> {
    let t = s.trim().to_string();
    (!t.is_empty()).then_some(t)
}

/// 下拉值 → 过滤条件（首项 = 不过滤）。
fn filter_of(value: String, all: &str) -> Option<String> {
    (value != all).then_some(value)
}

impl Ctl {
    // ── 外观主题 ────────────────────────────────────────────────────────────
    fn pick_theme(self, mode: Appearance) {
        self.theme_mode.set(mode);
        set_color_scheme(mode);
        save_theme(mode);
    }

    // ── 数据库（旧 switchDb / resetDefaultDb / pickDbFile）──────────────────
    /// 旧页成功后 `window.location.reload()`；新壳 = `state::refresh()` 全站重拉。
    fn after_switch(self, result: Result<(), String>) {
        match result {
            Ok(()) => state::refresh(),
            Err(e) => self.db_error.set(Some(e.into())),
        }
        self.db_busy.set(false);
    }

    fn restore_default_db(self) {
        self.db_busy.set(true);
        self.db_error.set(None);
        spawn(async move {
            let result = state::db().restore_default();
            self.after_switch(result);
        });
    }

    fn pick_db_file(self) {
        self.db_busy.set(true);
        self.db_error.set(None);
        spawn(async move {
            let picked = pick_paths(
                OpenDialog::files()
                    .multiple(false)
                    .title("选择数据库文件")
                    .filter(FileFilter::new("数据库文件", ["db", "sqlite", "sqlite3"])),
            )
            .await;
            let result = match picked {
                Err(e) => Err(e),
                Ok(None) => {
                    self.db_busy.set(false); // 用户取消：回到可用状态
                    return;
                }
                Ok(Some(paths)) => match paths.first() {
                    Some(path) => state::db().switch(path),
                    None => {
                        self.db_busy.set(false);
                        return;
                    }
                },
            };
            self.after_switch(result);
        });
    }

    // ── 系统维护 ────────────────────────────────────────────────────────────
    fn do_rebuild(self) {
        self.rebuild_busy.set(true);
        self.rebuild_msg.set(None);
        let result =
            state::db().with(|c| expense::rebuild_spent_amounts(c).map_err(|e| e.to_string()));
        match result {
            Ok((items, budgets)) => {
                self.rebuild_msg.set(Some(
                    format!("重建完成：已重算 budget_items {items} 行、budgets {budgets} 行。")
                        .into(),
                ));
                state::refresh();
            }
            Err(e) => {
                self.rebuild_msg.set(Some(format!("重建失败：{e}").into()));
                state::report_error(e);
            }
        }
        self.rebuild_busy.set(false);
    }

    // ── 操作日志 ────────────────────────────────────────────────────────────
    fn reload_facets(self) {
        if let Ok((t, a)) =
            state::db().with(|c| logging::actionlog_facets(c).map_err(|e| e.to_string()))
        {
            self.types.set(t.into_iter().map(SharedString::from).collect());
            self.actions.set(a.into_iter().map(SharedString::from).collect());
        }
    }

    /// 旧 invokeLogQuery + append 分页：一次取前 `pages` 页（同序，等价于逐页 append）。
    fn run_query(self) {
        self.loading.set(true);
        let q = LogQuery {
            log_type: filter_of(self.type_sel.get(), ALL_TYPE),
            action: filter_of(self.action_sel.get(), ALL_ACTION),
            keyword: opt(self.kw.get()),
            start: opt(self.f_start.get()),
            end: opt(self.f_end.get()),
        };
        let limit = LOG_PAGE * self.pages.get().max(1);
        let result =
            state::db().with(|c| logging::query_actionlogs(c, &q, limit, 0).map_err(|e| e.to_string()));
        match result {
            Ok((rows, tot)) => {
                self.logs.set(rows.iter().map(LogRow::of).collect());
                self.total.set(tot);
                self.log_error.set(None);
            }
            Err(e) => {
                self.logs.set(Vec::new());
                self.total.set(0);
                self.log_error.set(Some(e.into()));
            }
        }
        self.loading.set(false);
    }

    /// 旧 commitKeyword：草稿与已提交值不同才提交（Enter 触发）。
    fn commit_keyword(self) {
        let draft = self.kw_draft.get();
        if draft != self.kw.get() {
            self.kw.set(draft);
        }
    }

    fn reset_filters(self) {
        self.kw_draft.set(String::new());
        self.type_sel.set(ALL_TYPE.to_string());
        self.action_sel.set(ALL_ACTION.to_string());
        self.kw.set(String::new());
        self.f_start.set(String::new());
        self.f_end.set(String::new());
        self.pages.set(1);
    }

    fn load_more(self) {
        self.pages.update(|p| *p += 1);
    }

    fn do_prune(self) {
        self.prune_busy.set(true);
        self.prune_msg.set(None);
        // 旧 Math.max(0, Math.floor(keepDays))
        let keep = self.keep_days.get().max(0);
        let result = state::db().with(|c| logging::prune_actionlogs(c, keep).map_err(|e| e.to_string()));
        match result {
            Ok(n) => {
                self.prune_msg.set(Some(format!("已清理 {n} 条旧日志").into()));
                state::refresh();
            }
            Err(e) => self.prune_msg.set(Some(e.into())),
        }
        self.prune_busy.set(false);
        self.confirm_prune.set(false);
    }

    fn tpl(self) -> SharedString {
        SharedString::from(cols_tpl(self.table_w.get()).to_string())
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 本页私有皮（照抄旧 fluent.css 的度量）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Normal,
    Primary,
    Danger,
}

/// 按钮（旧 `button` / `.primary-btn` / `.danger-btn`）：12px 字、6/14 内衬、
/// 4px 圆角、1px 描边、disabled 半透明；固定高度文字垂直居中。
fn tbtn(
    label: impl IntoReactive<SharedString> + 'static,
    kind: Kind,
    disabled: impl Fn() -> bool + Clone + 'static,
    on: impl Fn() + 'static,
) -> AnyElement {
    let primary = kind == Kind::Primary;
    let danger = kind == Kind::Danger;
    let press_disabled = disabled.clone();
    button()
        .h(px(30.0))
        .px(px(14.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .cursor_pointer()
        .disabled(move || disabled())
        .bg(move || {
            if primary {
                theme().primary
            } else if danger {
                theme().destructive
            } else {
                theme().card
            }
        })
        .text_color(move || {
            if primary || danger {
                AdaptiveColor::rgb(0xFFFFFF, 0xFFFFFF)
            } else {
                theme().foreground
            }
        })
        .border(px(1.0))
        .border_color(move || {
            if primary {
                theme().primary
            } else if danger {
                theme().destructive
            } else {
                theme().border
            }
        })
        .hover(|s| {
            s.bg(move || {
                if primary {
                    theme().primary.opacity(0.88)
                } else if danger {
                    theme().destructive.opacity(0.88)
                } else {
                    theme().accent
                }
            })
        })
        .active(|s| s.opacity(0.85))
        .on_press(move || {
            if !press_disabled() {
                on();
            }
        })
        .child(text(label).text_size(px(12.0)))
        .into_element()
}

/// 可展开卡片（旧 `.help-card`）：标题栏 12/16 内衬 + 15px 半粗 + ▾（展开转 180°），
/// hover 底色，展开区上 1px 分隔线。
fn expand_card(
    title: &'static str,
    open: Signal<bool>,
    body: impl Fn() -> AnyElement + 'static,
) -> AnyElement {
    view()
        .flex_col()
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .overflow_hidden()
        .child(
            button()
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(16.0))
                .py(px(12.0))
                .cursor_pointer()
                .hover(|s| s.bg(move || theme().accent))
                .on_press(move || open.update(|v| *v = !*v))
                .child(
                    text(title)
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().card_foreground),
                )
                .child(
                    text(move || if open.get() { "▴" } else { "▾" })
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(when(move || open.get(), move || body()))
        .into_element()
}

/// 卡片展开区（旧 `.help-card-body`：0/16/16 内衬 + 上分隔线）。
fn card_body(cells: Vec<AnyElement>) -> AnyElement {
    view()
        .flex_col()
        .px(px(16.0))
        .pb(px(16.0))
        .border_t(px(1.0))
        .border_color(move || theme().border)
        .child(cells)
        .into_element()
}

/// 小节（旧 `.help-section` / `.help-section-title` / `.help-text`：上 14、
/// 标题 14/600、正文 13 --text-secondary、行高 1.7、保留换行）。
fn help_section(title: &'static str, body: &'static str) -> AnyElement {
    view()
        .flex_col()
        .pt(px(14.0))
        .child(
            text(title)
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            text(body)
                .text_size(px(13.0))
                .line_height(LineHeight::Multiple(1.7))
                .mt(px(6.0))
                .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

/// 旧 `.form-hint` / 通用次级文字。
fn hint_text(s: impl IntoReactive<SharedString> + 'static) -> AnyElement {
    text(s)
        .text_size(px(13.0))
        .text_color(move || theme().muted_foreground)
        .into_element()
}

/// 旧 `.form-error`：红字 + 浅红底 + 描边（有错才出）。
fn error_box(msg: Signal<Option<SharedString>>) -> AnyElement {
    dynamic(move || match msg.get() {
        None => vec![],
        Some(msg) => vec![view()
            .mt(px(8.0))
            .px(px(12.0))
            .py(px(8.0))
            .rounded(px(4.0))
            .border(px(1.0))
            .border_color(move || theme().destructive.opacity(0.5))
            .bg(move || theme().destructive.opacity(0.08))
            .child(
                text(msg)
                    .text_size(px(12.0))
                    .text_color(move || theme().destructive),
            )
            .into_element()],
    })
}

/// 筛选行标签（旧 `.expense-filter label`）。
fn sub_label(s: &'static str) -> AnyElement {
    text(s)
        .text_size(px(13.0))
        .text_color(move || theme().muted_foreground)
        .into_element()
}

/// 筛选行文本框（旧 `.expense-filter input`：4/6 内衬、1px 描边、28 高）。
fn filter_field(
    value: impl IntoReactive<String> + 'static,
    set: impl Fn(&str) + 'static,
    placeholder: &'static str,
    width: f32,
    on_submit: impl Fn() + 'static,
) -> AnyElement {
    input()
        .value(value)
        .placeholder(placeholder)
        .on_change(move |v: &str| set(v))
        .on_submit(move |_v: &str| on_submit())
        .w(px(width))
        .flex_shrink_0()
        .h(px(28.0))
        .px_2()
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().input)
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .text_size(px(13.0))
        .into_element()
}

/// 日志筛选下拉（facet 选项来自数据库；首项 = 全部）。
fn facet_select(
    sel: Signal<String>,
    all_title: &'static str,
    options: Signal<Vec<SharedString>>,
    width: f32,
) -> AnyElement {
    select().popup_class(crate::ui::POPUP_CLASS)
        .items(move || {
            let mut items = vec![SelectItem::new(all_title, all_title)];
            items.extend(options.get().into_iter().map(|o| SelectItem::new(o.clone(), o)));
            items
        })
        .value(move || SelectValue::Controlled(Some(SharedString::from(sel.get()))))
        .on_change(move |v: &Option<SharedString>| {
            if let Some(v) = v {
                sel.set(v.to_string());
            }
        })
        .w(px(width))
        .h(px(28.0))
        .trigger(
            view()
                .w(px(width))
                .h(px(28.0))
                .flex_row()
                .items_center()
                .justify_between()
                .px_2()
                .gap_2()
                .rounded(move || theme().radius)
                .border(px(1.0))
                .border_color(move || theme().input)
                .bg(move || theme().background)
                .child(
                    text(move || sel.get())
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
                ),
        )
        .item_class("rounded-md px-2 py-1.5 text-sm focus:bg-accent selected:font-medium")
        .into_element()
}

/// 主题单选（旧 `<input type="radio" name="theme-mode">` + 文字标签）。
fn theme_radio(mode: Appearance, label: &'static str, ctl: Ctl) -> AnyElement {
    radio()
        .checked(move || ctl.theme_mode.get() == mode)
        .on_change(move |_on: &bool| ctl.pick_theme(mode))
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .cursor_pointer()
        .child(
            view()
                .size(px(16.0))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(999.0))
                .border(px(1.0))
                .border_color(move || {
                    if ctl.theme_mode.get() == mode {
                        theme().primary
                    } else {
                        theme().input
                    }
                })
                .child(dynamic(move || {
                    if ctl.theme_mode.get() == mode {
                        vec![view()
                            .size(px(8.0))
                            .rounded(px(999.0))
                            .bg(move || theme().primary)
                            .into_element()]
                    } else {
                        vec![]
                    }
                })),
        )
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
        .into_element()
}

// ── 日志表（旧 .data-table + .help-log-wrap）─────────────────────────────────

/// grid 行（旧 `<tr>`）：表头与数据行共用同一 px 轨道模板。
fn grid_row(cells: Vec<AnyElement>, tpl: SharedString, min_height: f32) -> View {
    view()
        .grid()
        .grid_template_columns(tpl)
        .items_start()
        .gap_0()
        .w_full()
        .min_h(px(min_height))
        .flex_shrink_0()
        .child(cells)
}

/// 旧 `th`：12px/500、--text-secondary、nowrap、列间 1px 右分隔线（末列无）。
fn g_head(label: &'static str, last: bool) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .px_2()
        .py_2()
        .min_w(px(0.0))
        .overflow_hidden()
        .border_r(px(1.0))
        .border_color(move || theme().border)
        .when(last, |v| v.border_r(px(0.0)))
        .child(
            text(label)
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

/// 旧 `td`：4/8 内衬、顶对齐（`.help-log-wrap tbody td{vertical-align:top}`）。
fn g_cell(value: impl IntoReactive<SharedString> + 'static, nowrap: bool) -> AnyElement {
    view()
        .flex_row()
        .items_start()
        .px_2()
        .py_1()
        .min_w(px(0.0))
        .overflow_hidden()
        .when(nowrap, |v| v.whitespace_nowrap())
        .child(
            text(value)
                .text_size(px(12.0))
                .text_color(move || theme().foreground),
        )
        .into_element()
}

/// 原/新数据格（旧 `.help-log-cell-diff`：12px、--text-secondary、pre-wrap、可断词）。
fn g_diff_cell(value: impl IntoReactive<SharedString> + 'static) -> AnyElement {
    view()
        .flex_row()
        .items_start()
        .px_2()
        .py_1()
        .min_w(px(0.0))
        .overflow_hidden()
        .child(
            text(value)
                .text_size(px(12.0))
                .line_height(LineHeight::Multiple(1.5))
                .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

/// 状态行（旧 `.help-log-status`：13px、--text-secondary、上下 12px）。
fn log_status(cells: Vec<AnyElement>) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .py(px(12.0))
        .child(cells)
        .into_element()
}

/// 通用弹窗（旧 `.dialog-container`：头（16px 标题 + ×）/体（20 内衬）/足）。
fn dialog_frame(
    width: f32,
    title: &'static str,
    body: AnyElement,
    footer: Vec<AnyElement>,
    on_cancel: Rc<dyn Fn()>,
) -> AnyElement {
    dialog()
        .on_cancel({
            let f = on_cancel.clone();
            move || f()
        })
        .flex_1()
        .items_center()
        .justify_center()
        .child({
            // 旧 .dialog-overlay：点遮罩关闭
            let f = on_cancel.clone();
            view()
                .absolute()
                .inset(px(0.0))
                .bg(rgba(0x00000066))
                .on_press(move || f())
        })
        .child(
            view()
                .w(px(width))
                .rounded(move || theme().radius)
                .border(px(1.0))
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .shadow_lg()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px_4()
                        .py(px(16.0))
                        .border_b(px(1.0))
                        .border_color(move || theme().border)
                        .child(
                            text(title)
                                .text_size(px(16.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(close_x({
                            let f = on_cancel.clone();
                            move || f()
                        })),
                )
                .child(view().px_4().py(px(20.0)).child(body))
                .child(
                    view()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .px_4()
                        .py(px(12.0))
                        .border_t(px(1.0))
                        .border_color(move || theme().border)
                        .child(footer),
                ),
        )
        .into_element()
}

/// 旧 `.close-btn`：透明底 × 按钮。
fn close_x(on: impl Fn() + 'static) -> AnyElement {
    button()
        .px_1()
        .flex_row()
        .items_center()
        .cursor_pointer()
        .hover(|s| s.bg(move || theme().accent))
        .on_press(move || on())
        .child(
            text("×")
                .text_size(px(20.0))
                .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

/// 底部留白：最后一张卡不贴视口底边。
fn spacer_footer() -> AnyElement {
    view().h(px(24.0)).into_element()
}

// ─────────────────────────────────────────────────────────────────────────────
// 页面
// ─────────────────────────────────────────────────────────────────────────────

#[component]
pub fn Page() -> impl IntoElement {
    let ctl = Ctl {
        theme_mode: signal(load_theme()),
        db_busy: signal(false),
        db_error: signal(None),
        rebuild_busy: signal(false),
        rebuild_msg: signal(None),
        confirm_rebuild: signal(false),
        type_sel: signal(ALL_TYPE.to_string()),
        action_sel: signal(ALL_ACTION.to_string()),
        kw_draft: signal(String::new()),
        kw: signal(String::new()),
        f_start: signal(String::new()),
        f_end: signal(String::new()),
        loading: signal(true),
        log_error: signal(None),
        logs: signal(Vec::new()),
        total: signal(0_i64),
        pages: signal(1_i64),
        types: signal(Vec::new()),
        actions: signal(Vec::new()),
        keep_days: signal(KEEP_DAYS_DEFAULT),
        confirm_prune: signal(false),
        prune_busy: signal(false),
        prune_msg: signal(None),
        table_w: signal(NATURAL_W),
    };
    // 与 lib.rs::apply_saved_theme 同步（启动时已套用；组件内保持同一状态）
    set_color_scheme(ctl.theme_mode.get_untracked());

    // 旧 invoke("db_path")（写库/切换后重取）
    let db_path = computed(move || {
        state::touch();
        state::db().path().display().to_string()
    });

    // 旧 useEffect[mount]：筛选项
    let ctl_facets = ctl;
    effect(move || {
        let _ = state::touch();
        ctl_facets.reload_facets();
    });
    // 旧 useEffect[reloadKey, logFilters]：日志查询（筛选/分页/refresh 都重拉）
    let ctl_query = ctl;
    effect(move || {
        let _ = state::touch();
        let _ = (
            ctl_query.type_sel.get(),
            ctl_query.action_sel.get(),
            ctl_query.kw.get(),
            ctl_query.f_start.get(),
            ctl_query.f_end.get(),
            ctl_query.pages.get(),
        );
        ctl_query.run_query();
    });

    // 旧 defaultOpen：外观主题 / 数据库 / 系统维护 默认展开，其余收起
    let open_appearance = signal(true);
    let open_database = signal(true);
    let open_maint = signal(true);
    let open_intro = signal(false);
    let open_help = signal(false);
    let open_logs = signal(false);

    // ── 外观主题 ─────────────────────────────────────────────────────────────
    let appearance_card = expand_card("外观主题", open_appearance, {
        move || {
            card_body(vec![
                help_section(
                    "显示主题",
                    "选择“跟随系统”时，随操作系统的深浅色设置实时切换。主题偏好保存在本机。",
                ),
                view()
                    .flex_row()
                    .items_center()
                    .mt(px(14.0))
                    .child(
                        radio_group()
                            .flex_row()
                            .items_center()
                            .gap(px(20.0))
                            .child(theme_radio(Appearance::Light, "浅色", ctl))
                            .child(theme_radio(Appearance::Dark, "深色", ctl))
                            .child(theme_radio(Appearance::System, "跟随系统", ctl)),
                    )
                    .into_element(),
            ])
        }
    });

    // ── 数据库 ───────────────────────────────────────────────────────────────
    let database_card = expand_card("数据库", open_database, {
        let ctl = ctl;
        move || {
            card_body(vec![
                view()
                    .flex_col()
                    .pt(px(14.0))
                    .gap_1()
                    .line_height(LineHeight::Multiple(1.8))
                    .child(hint_text("当前数据库："))
                    .child(
                        text(move || db_path.get())
                            .text_size(px(13.0))
                            .text_color(move || theme().foreground)
                            .flex_1()
                            .min_w(px(0.0))
                            .into_element(),
                    )
                    .into_element(),
                view()
                    .pt(px(8.0))
                    .child(hint_text(
                        "提示：切换数据库后页面将自动重新加载；新数据库会自动补建缺失的表并执行迁移。",
                    ))
                    .into_element(),
                error_box(ctl.db_error),
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .pt(px(12.0))
                    .child(tbtn(
                        "恢复默认数据库",
                        Kind::Normal,
                        {
                            let ctl = ctl;
                            move || ctl.db_busy.get()
                        },
                        move || ctl.restore_default_db(),
                    ))
                    .child(tbtn(
                        move || {
                            if ctl.db_busy.get() {
                                SharedString::from("切换中...")
                            } else {
                                SharedString::from("选择其他数据库文件…")
                            }
                        },
                        Kind::Primary,
                        {
                            let ctl = ctl;
                            move || ctl.db_busy.get()
                        },
                        move || ctl.pick_db_file(),
                    ))
                    .into_element(),
            ])
        }
    });

    // ── 系统维护 ─────────────────────────────────────────────────────────────
    let maint_card = expand_card("系统维护", open_maint, {
        let ctl = ctl;
        move || {
            card_body(vec![
                help_section(
                    "重建支出统计",
                    "预算树中各科目显示的“支出额”来自预算表的统计列，个别历史操作可能使其与支出记录不一致（明细弹窗合计与树中数字对不上）。此处按支出记录全量重算所有统计列：操作幂等、不改任何业务数据，可放心执行。",
                ),
                view()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .pt(px(14.0))
                    .child(tbtn(
                        move || {
                            if ctl.rebuild_busy.get() {
                                SharedString::from("正在重建…")
                            } else {
                                SharedString::from("重建支出统计")
                            }
                        },
                        Kind::Normal,
                        {
                            let ctl = ctl;
                            move || ctl.rebuild_busy.get()
                        },
                        move || ctl.confirm_rebuild.set(true),
                    ))
                    .child(dynamic(move || match ctl.rebuild_msg.get() {
                        None => vec![],
                        Some(msg) => vec![view()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(hint_text(msg))
                            .into_element()],
                    }))
                    .into_element(),
            ])
        }
    });

    // ── 软件简介（文案逐条照旧页）────────────────────────────────────────────
    let intro_card = expand_card("软件简介", open_intro, || {
        card_body(vec![
            help_section("科研工具集 - ResearchToolset", "基于 Rust + Tauri 的跨平台科研工具软件"),
            help_section(
                "项目简介",
                "目前软件的功能主要为科研经费管理，旨在帮助科研人员高效管理和追踪项目资金使用情况。\n\n后续将不断丰富功能模块，目标是形成一个功能多样的工具集。\n\n项目源于本人日常科研工作需要，利用VSCode+Cline+DeepSeek进行开发，项目代码还比较混乱，可能有很多重复代码和未知bug，未必适用于所有科研工作者，请谨慎使用。",
            ),
            help_section(
                "主要功能",
                "- 经费追踪\n  用于项目实施阶段的经费执行情况追踪的工具\n\n  - 项目管理\n    - 添加、编辑、删除项目信息\n    - 支持多种项目类别（国家自然科学基金、国家重点研发计划等）\n    - 项目基本信息维护（项目编号、起止时间、总经费等）\n\n  - 预算管理\n    - 总预算管理\n    - 添加、编辑、删除年度预算信息\n    - 直观显示总预算及年度预算的预算额、支出额、结余额、执行率\n    - 总预算及年度预算执行情况统计，按类别、时间分布统计饼图\n\n  - 支出管理\n    - 添加、编辑、删除支出记录\n    - 支持批量导入支出信息\n    - 支持导入支出凭证\n    - 支出记录排序、筛选、导出\n\n- 预算编制\n  - 用于课题申请阶段的预算编制工具，功能开发中\n\n- 小工具\n  - 间接经费计算器\n\n- 更多功能待添加……",
            ),
            help_section(
                "计划",
                "- [x] UI 全面重构（Fluent 风格）\n- [x] 支出信息批量导入\n- [x] 支出信息列表排序、筛选、导出\n- [x] 支出凭证插入、导出\n- [x] 预算管理列表执行率进度条\n- [x] 预算管理界面统计图表\n  - [x] 按列表支出分布\n  - [x] 按时间支出分布\n- [x] 预算编制功能模块\n- [x] 预算编制数据导出 (明细、汇总、分年度)\n- [x] 丰富主页功能 (项目概览、最近活动)",
            ),
            help_section("系统要求", "- 跨平台（Windows / macOS / Linux）"),
            help_section(
                "依赖项",
                "- Rust + Tauri 2\n- React\n- SQLite (rusqlite)\n- ECharts\n- jQueryGantt (项目进度页)",
            ),
            help_section(
                "注意事项",
                "- 建议定期备份数据库文件\n- 批量导入数据时请使用系统提供的模板",
            ),
            help_section(
                "许可证",
                "ResearchToolset使用 GPLv3 许可证进行授权。\n\n版权所有 © 2025 by Likang1988.",
            ),
        ])
    });

    // ── 使用帮助 ─────────────────────────────────────────────────────────────
    let help_card = expand_card("使用帮助", open_help, || {
        card_body(vec![
            help_section(
                "系统介绍",
                "科研项目经费管理系统是一个帮助科研人员高效管理项目经费的工具。\n系统提供项目管理、经费追踪等功能，让您轻松掌控项目资金使用情况。",
            ),
            help_section(
                "功能指南",
                "1. 项目管理：\n   - 添加新项目：点击'添加项目'按钮，填写项目信息\n   - 编辑项目：选择项目后点击'编辑项目'按钮\n   - 删除项目：选择项目后点击'删除项目'按钮\n\n2. 经费管理：\n   - 点击项目列表中的'经费管理'按钮\n   - 可以添加、编辑、删除经费记录\n   - 支持批量导入支出记录",
            ),
            help_section(
                "常见问题",
                "Q: 如何批量导入支出记录？\nA: 在经费管理页面点击'批量导入'按钮，选择Excel文件即可。\n\nQ: 如何查看项目支出明细？\nA: 在经费管理页面可以查看所有支出记录。\n\nQ: 如何导出经费报表？\nA: 目前正在开发导出功能，敬请期待。",
            ),
        ])
    });

    // ── 操作日志 ─────────────────────────────────────────────────────────────
    let logs_card = expand_card("操作日志", open_logs, {
        let ctl = ctl;
        move || logs_body(ctl)
    });

    // ── 弹窗层（旧 dialog-overlay：重建 420 / 清理 440）───────────────────────
    let overlays = dynamic(move || {
        let mut nodes: Vec<AnyElement> = Vec::new();
        if ctl.confirm_rebuild.get() {
            nodes.push(rebuild_dialog(ctl));
        }
        if ctl.confirm_prune.get() {
            nodes.push(prune_dialog(ctl));
        }
        nodes
    });

    view()
        .flex_1()
        .min_h(px(0.0))
        .overflow_hidden()
        .child(
            // 旧 .help-page：padding 16 + 纵向滚动；.help-cards：gap 12、max-width 960
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .p_4()
                .child(
                    view()
                        .flex_col()
                        .gap(px(12.0))
                        .w_full()
                        .max_w(px(960.0))
                        .min_w(px(0.0))
                        .child(appearance_card)
                        .child(database_card)
                        .child(maint_card)
                        .child(intro_card)
                        .child(help_card)
                        .child(logs_card)
                        .child(spacer_footer()),
                ),
        )
        .child(overlays)
}

// ─────────────────────────────────────────────────────────────────────────────
// 操作日志卡体（旧「操作日志」卡片全部内容）
// ─────────────────────────────────────────────────────────────────────────────

fn logs_body(ctl: Ctl) -> AnyElement {
    card_body(vec![
        // 筛选行（旧 .expense-filter）
        view()
            .flex_row()
            .items_center()
            .flex_wrap()
            .gap(px(6.0))
            .px(px(12.0))
            .py(px(8.0))
            .mt(px(14.0))
            .rounded(move || theme().radius)
            .border(px(1.0))
            .border_color(move || theme().border)
            .bg(move || theme().muted.opacity(0.3))
            .child(sub_label("类型:"))
            .child(facet_select(ctl.type_sel, ALL_TYPE, ctl.types, 130.0))
            .child(sub_label("动作:"))
            .child(facet_select(ctl.action_sel, ALL_ACTION, ctl.actions, 130.0))
            .child(sub_label("关键词:"))
            .child(filter_field(
                move || ctl.kw_draft.get(),
                {
                    let ctl = ctl;
                    move |v: &str| ctl.kw_draft.set(v.to_string())
                },
                "描述 / 相关信息",
                160.0,
                {
                    let ctl = ctl;
                    move || ctl.commit_keyword()
                },
            ))
            .child(sub_label("时间:"))
            .child(filter_field(
                move || ctl.f_start.get(),
                {
                    let ctl = ctl;
                    move |v: &str| ctl.f_start.set(v.to_string())
                },
                "YYYY-MM-DD",
                120.0,
                {
                    let ctl = ctl;
                    move || ctl.commit_keyword()
                },
            ))
            .child(sub_label("至"))
            .child(filter_field(
                move || ctl.f_end.get(),
                {
                    let ctl = ctl;
                    move |v: &str| ctl.f_end.set(v.to_string())
                },
                "YYYY-MM-DD",
                120.0,
                {
                    let ctl = ctl;
                    move || ctl.commit_keyword()
                },
            ))
            .child(tbtn("重置", Kind::Normal, || false, {
                let ctl = ctl;
                move || ctl.reset_filters()
            }))
            // 旧 .filter-actions { margin-left: auto } → 弹性垫开
            .child(view().flex_1().min_w(px(0.0)))
            .child(tbtn("清理旧日志", Kind::Normal, {
                let ctl = ctl;
                move || ctl.prune_busy.get()
            }, {
                let ctl = ctl;
                move || ctl.confirm_prune.set(true)
            }))
            .into_element(),
        // 清理结果（旧 .help-log-status + × 关闭）
        dynamic(move || match ctl.prune_msg.get() {
            None => vec![],
            Some(msg) => vec![log_status(vec![
                hint_text(msg),
                close_x({
                    let ctl = ctl;
                    move || ctl.prune_msg.set(None)
                }),
            ])],
        }),
        // 加载 / 错误 / 空态 / 计数 + 表格
        dynamic(move || log_content(ctl)),
        // 加载更多（旧 logs.length < logTotal 时居中显示）
        dynamic(move || {
            let shown = ctl.logs.get().len() as i64;
            let total = ctl.total.get();
            if ctl.loading.get() || ctl.log_error.get().is_some() || shown >= total {
                return vec![];
            }
            vec![view()
                .flex_row()
                .justify_center()
                .mt(px(8.0))
                .child(tbtn(
                    move || {
                        if ctl.loading.get() {
                            SharedString::from("加载中…")
                        } else {
                            SharedString::from(format!("加载更多（还有 {} 条）", total - shown))
                        }
                    },
                    Kind::Normal,
                    {
                        let ctl = ctl;
                        move || ctl.loading.get()
                    },
                    {
                        let ctl = ctl;
                        move || ctl.load_more()
                    },
                ))
                .into_element()]
        }),
    ])
}

/// 旧 `{loading ? … : error ? … : logs.length === 0 ? … : <>表格</>}`。
fn log_content(ctl: Ctl) -> Vec<AnyElement> {
    if ctl.loading.get() {
        return vec![log_status(vec![hint_text("正在加载操作日志…")])];
    }
    if let Some(err) = ctl.log_error.get() {
        return vec![log_status(vec![text(err)
            .text_size(px(13.0))
            .text_color(move || theme().destructive)
            .into_element()])];
    }
    if ctl.logs.get().is_empty() {
        return vec![log_status(vec![hint_text("没有符合条件的操作日志")])];
    }
    vec![
        dynamic(move || {
            let total = ctl.total.get();
            let shown = ctl.logs.get().len();
            log_status(vec![hint_text(format!("共 {total} 条，已显示 {shown} 条"))])
        }),
        view()
            .flex_col()
            .mt(px(12.0))
            .rounded(move || theme().radius)
            .border(px(1.0))
            .border_color(move || theme().border)
            .overflow_hidden()
            .child(table_head(ctl))
            .on_layout({
                let ctl = ctl;
                move |b: &Bounds<Points>| {
                    let w = b.size.width.0.round();
                    if ctl.table_w.get_untracked() != w {
                        ctl.table_w.set(w);
                    }
                }
            })
            .child(
                // 旧 .help-log-wrap：max-height 480 + overflow auto
                scroll()
                    .w_full()
                    .max_h(px(480.0))
                    .min_h(px(0.0))
                    .child(dynamic(move || table_rows(ctl))),
            )
            .into_element(),
    ]
}

fn table_head(ctl: Ctl) -> AnyElement {
    grid_row(
        vec![
            g_head("时间", false),
            g_head("类型", false),
            g_head("动作", false),
            g_head("描述", false),
            g_head("相关信息", false),
            g_head("原数据", false),
            g_head("新数据", true),
        ],
        ctl.tpl(),
        32.0,
    )
    .bg(move || theme().muted)
    .border_b(px(1.0))
    .border_color(move || theme().border)
    .into_element()
}

fn table_rows(ctl: Ctl) -> AnyElement {
    view()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .child(each(
            move || ctl.logs.get(),
            |r: &LogRow| r.id,
            move |row: ReadSignal<LogRow>, _idx: ReadSignal<usize>| {
                let tpl = ctl.tpl();
                view()
                    .flex_col()
                    .w_full()
                    .hover(|s| s.bg(move || theme().accent))
                    .border_b(px(1.0))
                    .border_color(move || theme().border.opacity(0.5))
                    .child(grid_row(
                        vec![
                            g_cell(move || row.get().time.clone(), true),
                            g_cell(move || row.get().type_.clone(), false),
                            g_cell(move || row.get().action.clone(), false),
                            g_cell(move || row.get().desc.clone(), false),
                            g_cell(move || row.get().related.clone(), false),
                            g_diff_cell(move || row.get().old.clone()),
                            g_diff_cell(move || row.get().new.clone()),
                        ],
                        tpl,
                        32.0,
                    ))
                    .into_element()
            },
        ))
        .into_element()
}

// ─────────────────────────────────────────────────────────────────────────────
// 两个确认弹窗（旧 .dialog-overlay：重建 420 宽 / 清理 440 宽）
// ─────────────────────────────────────────────────────────────────────────────

fn rebuild_dialog(ctl: Ctl) -> AnyElement {
    let close: Rc<dyn Fn()> = {
        let ctl = ctl;
        Rc::new(move || ctl.confirm_rebuild.set(false))
    };
    dialog_frame(
        420.0,
        "确认重建支出统计",
        hint_text("将按支出记录重算全部项目的预算支出统计列，业务数据不受影响。确定继续？"),
        vec![
            tbtn("取消", Kind::Normal, || false, {
                let close = close.clone();
                move || close()
            }),
            tbtn("重建", Kind::Primary, || false, {
                let ctl = ctl;
                move || {
                    ctl.confirm_rebuild.set(false);
                    ctl.do_rebuild();
                }
            }),
        ],
        close,
    )
}

fn prune_dialog(ctl: Ctl) -> AnyElement {
    let close: Rc<dyn Fn()> = {
        let ctl = ctl;
        Rc::new(move || ctl.confirm_prune.set(false))
    };
    let body = view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(6.0))
        .child(hint_text("将删除早于保留期的日志，保留最近"))
        .child(
            // 旧 `<input type="number" min={0} style={{width:64}}>`
            input()
                .value(move || ctl.keep_days.get().to_string())
                .on_change(move |v: &str| {
                    let digits: String = v.chars().filter(|c| c.is_ascii_digit()).take(9).collect();
                    ctl.keep_days.set(digits.parse::<i64>().unwrap_or(0));
                })
                .w(px(64.0))
                .h(px(28.0))
                .px_2()
                .rounded(move || theme().radius)
                .border(px(1.0))
                .border_color(move || theme().input)
                .bg(move || theme().background)
                .text_color(move || theme().foreground)
                .text_size(px(13.0))
                .into_element(),
        )
        .child(hint_text("天。清理行为本身会记入日志。确定继续？"))
        .into_element();
    dialog_frame(
        440.0,
        "清理操作日志",
        body,
        vec![
            tbtn("取消", Kind::Normal, {
                let ctl = ctl;
                move || ctl.prune_busy.get()
            }, {
                let close = close.clone();
                move || close()
            }),
            tbtn(
                move || {
                    if ctl.prune_busy.get() {
                        SharedString::from("清理中…")
                    } else {
                        SharedString::from("确认清理")
                    }
                },
                Kind::Danger,
                {
                    let ctl = ctl;
                    move || ctl.prune_busy.get()
                },
                {
                    let ctl = ctl;
                    move || ctl.do_prune()
                },
            ),
        ],
        close,
    )
}
