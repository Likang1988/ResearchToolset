//! 学术活动页：逐条复刻旧 React 页 `src/pages/ProjectActivityPage.tsx`
//! + `src/components/ActivityFormDialog.tsx`（真源已抽出到
//! `.dsh-tmp/old-src/`，规格清单见 `.dsh-tmp/activity-checklist.md`）。
//!
//! 骨架（自上而下，照旧页渲染条件）：
//! 1. 工具条（`.expense-toolbar`）：标题「活动管理」(16px/600，`margin-right:auto`) +
//!    右侧三键：添加活动(primary) / 编辑活动(disabled=选中数≠1) / 删除活动(danger,
//!    disabled=未勾选)。
//! 2. 错误卡（`.placeholder-card` 红字）：`操作失败：{error}`。
//! 3. 筛选行（`.expense-filter`）：关键词(200) / 类型 / 状态 / 活动日期起止 / 重置筛选
//!    + 右端 `.filter-actions`：导出信息、导出材料。
//! 4. 加载中 → 占位卡「正在加载活动数据…」；否则 `.table-frame` + 10 列 grid 表。
//! 5. 三个弹窗：批量删除确认(400) / 附件删除确认(400) / 活动表单(560)。
//!
//! `academic_activities` 是全局表（无 project_id）→ 本页**无项目下拉**（旧页同）。
//! 数据：`activity::list_activities`（`ORDER BY start_date DESC`，type/status 已是中文
//! label）；写操作 `add_activity` / `update_activity`（附件动作也走整行 `update_activity`，
//! 活动没有独立的 `*_attachment_path` 函数）；批量删除 `delete_activities`（返回被删行
//! 的附件路径，提交后清盘；注意 core 只删「有附件」的行——旧页同一函数，语义一致）。
//! 附件：`save_attachment(kind=Activity)` → `{root}/activities/{活动类型}/{时间戳}_{原名}`；
//! 列表加载后用 `check_attachments_exist` 标记「程序外删除」的缺失附件（红色按钮）。
//! 导出：`excel::export_activities_to_xlsx`（9 列，不含附件列，导出全部活动）。
//!
//! 表格皮：旧页是 `<table class="data-table">`（th `width/minWidth` + td 默认左对齐、
//! `.voucher-cell` 居中）。NSH 里一律 **CSS grid 行**：表头行与每个数据行套同一个
//! template（`cols_tpl()`），轨道全用 px（`1fr`/`minmax()` 在 NSH 会按轨道最大值展开），
//! 4 个可伸缩列（活动名称/主办方/活动地点/参与人员）按 `on_layout` 量到的表格宽度现算。
//!
//! 共享小 helper 全部内联在本文件（禁建共享文件、不改他页可见性）。

use std::path::{Path, PathBuf};

use chrono::Local;
use nsh_base::{alert_dialog, button, dialog, input, select, theme, SelectItem, SelectValue};
use nsh_core::canvas::LineCap;
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use rusqlite::Connection;

use research_toolset_core::attachments::{self, AttachmentContext, AttachmentKind};
use research_toolset_core::excel;
use research_toolset_core::models::AcademicActivity;
use research_toolset_core::services::activity::{
    self, ActivityInput, ACTIVITY_STATUSES, ACTIVITY_TYPES,
};
use research_toolset_core::DbError;

use crate::state;

// ─────────────────────────────────────────────────────────────────────────────
// 常量（逐字抄旧页 / fluent.css）
// ─────────────────────────────────────────────────────────────────────────────

/// 旧 `dateDefaults.ts`：无数据时的日期筛选起点。
const EMPTY_RANGE_START: &str = "2020-01-01";
/// 旧筛选下拉哨兵项。
const ALL_TYPE: &str = "全部类型";
const ALL_STATUS: &str = "全部状态";

/// 警示红（旧 `.hint style color`、`.form-error`、`voucher-btn.missing`）。
const RED: u32 = 0xC62828;
/// 旧 `button.danger-btn` 底色 / hover。
const DANGER_BG: u32 = 0xD134_38;
const DANGER_HOVER: u32 = 0xA4262C;
/// 旧 `.voucher-btn.missing` 边框。
const MISS_BORDER: u32 = 0xE0A3A3;
/// 旧 `.form-info` 底色。
const INFO_BG: u32 = 0xF0F6FF;

/// 旧 `.page-title`（16px / 600）与 `.expense-filter`（13px）等字号。
const FS_LABEL: f32 = 13.0;
const FS_CELL: f32 = 13.0;
const FS_HEAD: f32 = 12.0;
const FS_BTN: f32 = 12.0;
const FS_BTN_MENU: f32 = 13.0;
const FS_TITLE: f32 = 16.0;

/// 表格列：定宽（旧 th `width`）。
const W_CHECK: f32 = 40.0;
const W_TYPE: f32 = 80.0;
const W_STATUS: f32 = 80.0;
const W_START: f32 = 110.0;
const W_END: f32 = 110.0;
const W_ATT: f32 = 90.0;
/// 表格列：旧 th `minWidth`（可伸缩列的下限）。
const MIN_NAME: f32 = 180.0;
const MIN_ORG: f32 = 140.0;
const MIN_PLACE: f32 = 130.0;
/// 旧「参与人员」列无 width：按剩余宽度分配，这里给同样的下限（= 内容自然宽近似）。
const MIN_PEOPLE: f32 = 160.0;
/// 表格自然最小宽 = 定宽轨道之和 + 四个伸缩列下限之和（旧页此时出横向滚动条）。
const NATURAL_MIN: f32 =
    W_CHECK + W_TYPE + W_STATUS + W_START + W_END + W_ATT + MIN_NAME + MIN_ORG + MIN_PLACE + MIN_PEOPLE;

fn today_str() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

/// 旧导出文件名时间戳 `YYYYMMDD_HHMMSS`。
fn stamp() -> String {
    Local::now().format("%Y%m%d_%H%M%S").to_string()
}

/// 毫秒时间戳（旧 `Date.now()`，导出附件重名重试用）。
fn millis() -> u128 {
    Local::now().timestamp_millis().max(0) as u128
}

/// 文件名（旧 `path.split(/[\\/]/).pop()`）。
fn file_name_of(path: &str) -> String {
    path.rsplit_once(['/', '\\'])
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| path.to_string())
}

/// 旧 `x.trim() || null`。
fn trim_opt(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn xlsx_filter() -> FileFilter {
    FileFilter::new("Excel", ["xlsx"])
}

// ─────────────────────────────────────────────────────────────────────────────
// 视图模型（core 模型无 PartialEq，不进 computed）
// ─────────────────────────────────────────────────────────────────────────────

/// 一行活动（含「程序外删除」附件缺失标记）。
#[derive(Clone, PartialEq, Default)]
struct RowVm {
    id: i64,
    name: String,
    r#type: String,
    status: String,
    organizer: String,
    start_date: String,
    end_date: String,
    location: String,
    participants: String,
    description: String,
    attachment: Option<String>,
    missing: bool,
}

impl RowVm {
    fn of(a: AcademicActivity, missing: bool) -> Self {
        RowVm {
            id: a.id,
            name: a.name,
            r#type: a.r#type,
            status: a.status.clone().unwrap_or_default(),
            organizer: a.organizer.clone().unwrap_or_default(),
            start_date: a.start_date.clone().unwrap_or_default(),
            end_date: a.end_date.clone().unwrap_or_default(),
            location: a.location.clone().unwrap_or_default(),
            participants: a.participants.clone().unwrap_or_default(),
            description: a.description.clone().unwrap_or_default(),
            attachment: a.attachment_path,
            missing,
        }
    }

    /// 回写库用：行 → ActivityInput（附件路径由调用方给最终值）。
    fn input(&self, attachment: Option<String>) -> ActivityInput {
        ActivityInput {
            name: self.name.clone(),
            r#type: self.r#type.clone(),
            status: opt_none_if_empty(&self.status),
            organizer: opt_none_if_empty(&self.organizer),
            start_date: opt_none_if_empty(&self.start_date),
            end_date: opt_none_if_empty(&self.end_date),
            location: opt_none_if_empty(&self.location),
            participants: opt_none_if_empty(&self.participants),
            description: opt_none_if_empty(&self.description),
            attachment_path: attachment,
        }
    }
}

fn opt_none_if_empty(s: &str) -> Option<String> {
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

/// 活动表单（旧 ActivityFormDialog 全部 state；`id = 0` = 新增）。
#[derive(Clone, PartialEq)]
struct Form {
    id: i64,
    name: String,
    r#type: String,
    status: String,
    organizer: String,
    start_date: String,
    end_date: String,
    location: String,
    participants: String,
    description: String,
    /// 编辑回填的现有附件路径（`currentAttachment`）。
    cur_att: Option<String>,
    /// 弹窗内新选的源文件（`newFile`，空串 = 未选）。
    new_file: String,
    /// 「移除附件」标记（`removed`）。
    removed: bool,
    err: String,
    loading: bool,
    submitting: bool,
}

impl Default for Form {
    fn default() -> Self {
        Form {
            id: 0,
            name: String::new(),
            r#type: ACTIVITY_TYPES[0].to_string(),
            status: ACTIVITY_STATUSES[0].to_string(),
            organizer: String::new(),
            start_date: today_str(),
            end_date: today_str(),
            location: String::new(),
            participants: String::new(),
            description: String::new(),
            cur_att: None,
            new_file: String::new(),
            removed: false,
            err: String::new(),
            loading: false,
            submitting: false,
        }
    }
}

impl Form {
    fn of(a: AcademicActivity) -> Self {
        Form {
            id: a.id,
            name: a.name.clone(),
            r#type: a.r#type.clone(),
            status: a.status.clone().unwrap_or_else(|| ACTIVITY_STATUSES[0].to_string()),
            organizer: a.organizer.clone().unwrap_or_default(),
            start_date: a.start_date.clone().unwrap_or_else(today_str),
            end_date: a.end_date.clone().unwrap_or_else(today_str),
            location: a.location.clone().unwrap_or_default(),
            participants: a.participants.clone().unwrap_or_default(),
            description: a.description.clone().unwrap_or_default(),
            cur_att: a.attachment_path.clone(),
            new_file: String::new(),
            removed: false,
            err: String::new(),
            loading: false,
            submitting: false,
        }
    }

    /// 旧 `attachmentLabel()`。
    fn att_label(&self) -> String {
        if self.removed {
            return "无附件 (待移除)".to_string();
        }
        if !self.new_file.is_empty() {
            return file_name_of(&self.new_file);
        }
        if let Some(p) = &self.cur_att {
            return file_name_of(p);
        }
        "无附件".to_string()
    }

    /// 旧 `canRemove`。
    fn can_remove(&self) -> bool {
        !self.new_file.is_empty() || self.cur_att.is_some()
    }

    /// 旧 `selectBtnText`。
    fn select_btn(&self) -> &'static str {
        if self.cur_att.is_some() || !self.new_file.is_empty() {
            "重新选择/替换"
        } else {
            "选择文件"
        }
    }

    /// 旧 `computeAttachmentState()` → (动作, 原路径, 新文件)。
    fn att_state(&self) -> (&'static str, Option<String>, Option<String>) {
        if self.removed {
            return match &self.cur_att {
                Some(p) => ("delete", Some(p.clone()), None),
                None => ("none", None, None),
            };
        }
        if !self.new_file.is_empty() {
            if let Some(p) = &self.cur_att {
                if p != &self.new_file {
                    return ("replace", Some(p.clone()), Some(self.new_file.clone()));
                }
            } else {
                return ("add", None, Some(self.new_file.clone()));
            }
        }
        ("none", self.cur_att.clone(), None)
    }
}

/// 批量删除确认（旧 `confirmingDelete`）。
#[derive(Clone, PartialEq)]
struct DeleteAsk {
    count: usize,
}

/// 附件删除确认（旧 `confirmAttDelete`）。
#[derive(Clone, PartialEq)]
struct AttAsk {
    row: RowVm,
}

// ─────────────────────────────────────────────────────────────────────────────
// 皮层积木（定高按钮/标签一律 flex_row + items_center + justify_center）
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// 旧 `button` 默认（白底描边）
    Normal,
    /// 旧 `.primary-btn`
    Primary,
    /// 旧 `.danger-btn`
    Danger,
    /// 旧 `.expense-filter button`（灰底紧凑）
    Filter,
    /// 旧 `.file-select-btn`（描边、hover 变蓝；danger 变体红字）
    File,
}

/// 通用按钮（旧 `button`：font 12 / padding 6px 14px / radius 4 / 边框 var(--border)）。
fn btn<L, D, F>(label: L, kind: Kind, disabled: D, on: F) -> AnyElement
where
    L: Fn() -> SharedString + 'static,
    D: Fn() -> bool + 'static,
    F: Fn() + 'static,
{
    let (h, padx) = match kind {
        Kind::Filter => (26.0, 10.0),
        Kind::File => (28.0, 12.0),
        _ => (30.0, 14.0),
    };
    button()
        .h(px(h))
        .px(px(padx))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .flex_shrink_0()
        .disabled(move || disabled())
        .cursor_pointer()
        .bg(move || match kind {
            Kind::Primary => adaptive(0x0078D4, 0x4CC2FF),
            Kind::Danger => adaptive(DANGER_BG, DANGER_BG),
            Kind::Filter => adaptive(0xF5F5F5, 0x1F2123),
            Kind::Normal | Kind::File => theme().card,
        })
        .border(px(1.0))
        .border_color(move || match kind {
            Kind::Primary => adaptive(0x0078D4, 0x4CC2FF),
            Kind::Danger => adaptive(DANGER_BG, DANGER_BG),
            _ => theme().border,
        })
        .hover(|s| {
            s.bg(move || match kind {
                Kind::Primary => adaptive(0x005A9E, 0x4CC2FF),
                Kind::Danger => adaptive(DANGER_HOVER, DANGER_HOVER),
                Kind::File => theme().card,
                _ => theme().accent,
            })
        })
        .active(|s| s.opacity(0.85))
        .on_press(move || on())
        .child(
            text(label)
                .text_size(px(FS_BTN))
                .text_color(move || match kind {
                    Kind::Primary | Kind::Danger => AdaptiveColor::rgb(0xFFFFFF, 0xFFFFFF),
                    _ => theme().foreground,
                }),
        )
        .into_element()
}

fn btn_str(
    label: &'static str,
    kind: Kind,
    disabled: impl Fn() -> bool + 'static,
    on: impl Fn() + 'static,
) -> AnyElement {
    btn(move || SharedString::from(label), kind, disabled, on)
}

/// 主题相关的浅色/深色双值色（旧 CSS 硬编码色在深色主题下按文末 dark 变量近似）。
fn adaptive(light: u32, dark: u32) -> AdaptiveColor {
    AdaptiveColor::rgb(light, dark)
}

/// 自绘勾选框（旧 `input[type=checkbox]` 16px）。
fn check_box(checked: impl Fn() -> bool + Clone + 'static, on_toggle: impl Fn() + 'static) -> AnyElement {
    button()
        .w(px(16.0))
        .h(px(16.0))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(3.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .cursor_pointer()
        .bg({
            let checked = checked.clone();
            move || {
                if checked() {
                    adaptive(0x0078D4, 0x4CC2FF)
                } else {
                    theme().card
                }
            }
        })
        .on_press(move || on_toggle())
        .child({
            let checked = checked;
            text(move || if checked() { "✓" } else { "" })
                .text_size(px(11.0))
                .text_color(move || theme().primary_foreground)
        })
        .into_element()
}

/// 受控文本框（旧 `.form-group input` / `.expense-filter input`）。
fn field(
    get: impl Fn() -> String + Clone + 'static,
    set: impl Fn(String) + 'static,
    placeholder: &'static str,
    multiline: bool,
    height: f32,
) -> AnyElement {
    let mut el = input()
        .value({
            let get = get.clone();
            move || get()
        })
        .placeholder(placeholder)
        .on_change(move |t: &str| set(t.to_string()))
        .text_size(px(FS_CELL))
        .px_2()
        .py(px(5.0))
        .w_full()
        .min_w(px(0.0))
        .rounded(px(4.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .text_color(move || theme().foreground)
        .bg(move || theme().card);
    if multiline {
        el = el.multiline(true).h(px(height));
    } else {
        el = el.h(px(height));
    }
    el.into_element()
}

/// 上标签下控件（旧 `.form-group`）。
fn f_row(label: &'static str, control: impl IntoElement) -> View {
    view()
        .gap(px(4.0))
        .flex_shrink_0()
        .child(
            text(label)
                .text_size(px(FS_LABEL))
                .text_color(move || theme().muted_foreground),
        )
        .child(control)
}

/// select 自绘触发器（NSH 默认触发器不显示当前值）。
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
        .px_2()
        .rounded(px(4.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().card);
    let v = match width {
        Some(w) => v.w(px(w)).flex_shrink_0(),
        None => v.flex_1().min_w(px(0.0)),
    };
    v.child(
        text(label)
            .text_size(px(FS_CELL))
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

/// 枚举下拉（值即中文 label）。
fn enum_select(
    value: impl Fn() -> String + Clone + 'static,
    items: Vec<SelectItem>,
    width: Option<f32>,
    height: f32,
    on: impl Fn(String) + 'static,
) -> AnyElement {
    let trig_w = width;
    let sel = select().popup_class(crate::ui::POPUP_CLASS)
        .item_class(crate::ui::ITEM_CLASS)
        .render_item(|i: &nsh_base::SelectEntry| crate::ui::sel_item(i))
        .offset(px(4.0))
        .items(items)
        .value({
            let value = value.clone();
            move || SelectValue::Controlled(Some(SharedString::from(value())))
        })
        .trigger(sel_trigger(
            {
                let value = value.clone();
                move || SharedString::from(value())
            },
            trig_w,
            height,
        ))
        .h(px(height))
        .on_change(move |next: &Option<SharedString>| {
            if let Some(v) = next {
                on(v.to_string());
            }
        });
    match width {
        Some(w) => sel.w(px(w)).into_element(),
        None => sel.w_full().into_element(),
    }
}

fn type_items(with_all: bool) -> Vec<SelectItem> {
    let mut v: Vec<SelectItem> = Vec::new();
    if with_all {
        v.push(SelectItem::new(ALL_TYPE, ALL_TYPE));
    }
    v.extend(ACTIVITY_TYPES.iter().map(|t| SelectItem::new(*t, *t)));
    v
}

fn status_items(with_all: bool) -> Vec<SelectItem> {
    let mut v: Vec<SelectItem> = Vec::new();
    if with_all {
        v.push(SelectItem::new(ALL_STATUS, ALL_STATUS));
    }
    v.extend(ACTIVITY_STATUSES.iter().map(|s| SelectItem::new(*s, *s)));
    v
}

fn muted(value: impl IntoReactive<SharedString> + 'static, size: f32) -> View {
    view().child(
        text(value)
            .text_size(px(size))
            .text_color(move || theme().muted_foreground),
    )
}

fn divider() -> AnyElement {
    view()
        .h(px(1.0))
        .my(px(4.0))
        .mx(px(6.0))
        .flex_shrink_0()
        .bg(move || theme().border)
        .into_element()
}

/// 旧 `.form-error`。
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
                    .flex_shrink_0()
                    .border(px(1.0))
                    .border_color(adaptive(0xEF9A9A, 0xEF9A9A))
                    .bg(move || theme().destructive.opacity(0.12))
                    .child(
                        text(msg)
                            .text_size(px(FS_LABEL))
                            .text_color(adaptive(RED, RED)),
                    )
                    .into_element(),
            )
        }
    })
    .into_element()
}

/// 旧 `.form-info`（编辑回填时的「正在加载活动数据…」）。
fn form_info(shown: impl Fn() -> bool + 'static, msg: &'static str) -> AnyElement {
    dynamic(move || {
        if shown() {
            Some(
                view()
                    .px_3()
                    .py(px(8.0))
                    .rounded(px(4.0))
                    .flex_shrink_0()
                    .bg(adaptive(INFO_BG, INFO_BG).opacity(0.6))
                    .child(text(msg).text_size(px(FS_HEAD)).text_color(theme().foreground))
                    .into_element(),
            )
        } else {
            None
        }
    })
    .into_element()
}

/// 旧 `.placeholder-card`。
fn placeholder_card(msg: impl Into<SharedString>, red: bool) -> AnyElement {
    let msg = msg.into();
    view()
        .flex_shrink_0()
        .p_6()
        .rounded(px(8.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            text(msg)
                .text_size(px(FS_HEAD))
                .text_color(move || {
                    if red {
                        adaptive(RED, RED)
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
        .into_element()
}

/// 弹窗外壳（旧 `.dialog-overlay` + `.dialog-container`：max-width 90% / max-height 90vh，头/体/足）。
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
                .rounded(px(8.0))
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
                        .px(px(20.0))
                        .py(px(16.0))
                        .flex_shrink_0()
                        .border_b(px(1.0))
                        .border_color(move || theme().border)
                        .child(
                            text(title)
                                .text_size(px(FS_TITLE))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(close_button(on_close)),
                )
                .child(
                    scroll()
                        .flex_auto()
                        .min_h(px(0.0))
                        .px(px(20.0))
                        .py(px(20.0))
                        .child(view().gap(px(12.0)).child(body)),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .px(px(20.0))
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
        .w(px(22.0))
        .h(px(22.0))
        .flex_row()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(move || theme().accent))
        .on_press(move || on_close())
        .child(
            text("×")
                .text_size(px(20.0))
                .text_color(move || theme().foreground),
        )
        .into_element()
}

// ─────────────────────────────────────────────────────────────────────────────
// 表格皮（旧 `.table-frame` + `.data-table`）：grid 行，px 轨道，表头/数据同一 template
// ─────────────────────────────────────────────────────────────────────────────

/// 10 列 template：4 个可伸缩列（活动名称 / 主办方 / 活动地点 / 参与人员）按面板宽现算。
/// 定宽轨道 = 旧 th width（40/80/80/110/110/90）；伸缩列下限 = 旧 th minWidth。
fn cols_tpl(panel: f32) -> String {
    let fixed = W_CHECK + W_TYPE + W_STATUS + W_START + W_END + W_ATT;
    let mins = MIN_NAME + MIN_ORG + MIN_PLACE + MIN_PEOPLE;
    let avail = (panel - 2.0 - fixed).max(mins);
    let extra = avail - mins;
    // 旧 auto 布局：按各列 minWidth 比例分摊剩余宽度
    let w = |min: f32| (min + extra * (min / mins)).round().max(1.0) as i32;
    format!(
        "{}px {}px {}px {}px {}px {}px {}px {}px {}px {}px",
        W_CHECK as i32,
        w(MIN_NAME),
        W_TYPE as i32,
        W_STATUS as i32,
        w(MIN_ORG),
        W_START as i32,
        W_END as i32,
        w(MIN_PLACE),
        w(MIN_PEOPLE),
        W_ATT as i32,
    )
}

/// grid 行（旧 `<tr>`）。
fn grid_row(cells: Vec<AnyElement>, template: &str, height: f32) -> View {
    view()
        .grid()
        .grid_template_columns(SharedString::from(template.to_string()))
        .items_center()
        .gap_0()
        .w_full()
        .min_w(px(NATURAL_MIN))
        .h(px(height))
        .flex_shrink_0()
        .child(cells)
}

/// grid 表头行（旧 `thead tr`：`--header-bg` 底 + 下 1px 边线；sticky 由「表头不进滚动区」实现）。
fn grid_head(cells: Vec<AnyElement>, template: &str) -> View {
    grid_row(cells, template, 32.0)
        .bg(adaptive(0xEEEEEE, 0x2E3033))
        .border_b(px(1.0))
        .border_color(move || theme().border)
}

/// grid 表头格（旧 th：12px `--text-secondary`、weight 500、padding 8、右 1px 分隔线）。
fn g_head(label: &'static str, first: bool, last: bool, center: bool) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .px_2()
        .min_w(px(0.0))
        .overflow_hidden()
        .when(center, |v| v.justify_center())
        .when(!center, |v| v.justify_start())
        .when(first, |v| v.justify_center())
        .border_r(px(1.0))
        .border_color(move || theme().border)
        .when(last, |v| v.border_r(px(0.0)))
        .child(
            text(label)
                .truncate()
                .text_size(px(FS_HEAD))
                .text_color(move || theme().muted_foreground),
        )
        .into_element()
}

/// grid 数据格（旧 td：13px、padding 4/8、下 1px 分隔线；`center` = 居中）。
fn g_cell(
    value: impl IntoReactive<SharedString> + 'static,
    center: bool,
) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .px_2()
        .min_w(px(0.0))
        .overflow_hidden()
        .when(center, |v| v.justify_center())
        .border_b(px(1.0))
        .border_color(move || theme().border.opacity(0.4))
        .child(
            text(value)
                .truncate()
                .text_size(px(FS_CELL))
                .text_color(move || theme().foreground),
        )
        .into_element()
}

/// grid 容器格（勾选 / 附件按钮等非文本内容）。
fn g_box(content: AnyElement, center: bool) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .min_w(px(0.0))
        .overflow_hidden()
        .when(center, |v| v.justify_center())
        .border_b(px(1.0))
        .border_color(move || theme().border.opacity(0.4))
        .child(content)
        .into_element()
}

// ─────────────────────────────────────────────────────────────────────────────
// 状态层（Ctl）：页内信号 + core 直连查询 + 联动动作
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Ctl {
    /// 全局数据版本（Page 顶层捕获；写库后 bump → effect 重查。
    /// 处理器里不现取 `state::ctx()`（use_context 在闭包深处不可靠））。
    version: Signal<u64>,
    // 数据
    rows: Signal<Vec<RowVm>>,
    loading: Signal<bool>,
    /// 旧 `error`（页面顶部红字「操作失败：…」）
    error: Signal<String>,
    // 筛选
    kw: Signal<String>,
    f_type: Signal<String>,
    f_status: Signal<String>,
    f_start: Signal<String>,
    f_end: Signal<String>,
    /// 旧 `boundsInitRef`：日期默认范围只回填一次
    bounds_init: Signal<bool>,
    // 选择
    picked: Signal<Vec<i64>>,
    // 行内附件菜单（-1 = 关闭）
    att_menu: Signal<i64>,
    // 弹窗
    form: Signal<Option<Form>>,
    del_ask: Signal<Option<DeleteAsk>>,
    att_ask: Signal<Option<AttAsk>>,
    // 量到的表格宽度（现算 px 轨道）
    table_w: Signal<f32>,
    // 派生
    filtered: Memo<Vec<RowVm>>,
}

impl Ctl {
    /// 旧 `alert(...)`。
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

    fn read<T>(&self, what: &str, f: impl FnOnce(&Connection) -> Result<T, DbError>) -> Result<T, String> {
        state::db()
            .with(|c| f(c).map_err(|e| format!("{what}: {e}")))
    }

    /// 同上，但闭包自己出中文错误串（用于「先查行再改附件路径」这类组合动作）。
    fn read_str<T>(&self, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        state::db().with(|c| f(c))
    }

    /// 旧 `refresh()`：列表 + 附件缺失校验（校验失败不阻断列表）。
    ///
    /// 写库成功后一律走 `wrote()`（bump 全局 version → 本 effect 重查），
    /// 不直接在这里查——保持与 state::refresh 约定一致。
    fn reload(self) {
        self.loading.set(true);
        let list = match self.read("查询学术活动失败", |c| activity::list_activities(c)) {
            Ok(v) => v,
            Err(e) => {
                self.error.set(e);
                self.loading.set(false);
                return;
            }
        };
        self.error.set(String::new());
        let paths: Vec<String> = list.iter().filter_map(|a| a.attachment_path.clone()).collect();
        let exists = attachments::check_attachments_exist(&paths);
        let mut flags = exists.into_iter();
        let rows: Vec<RowVm> = list
            .into_iter()
            .map(|a| {
                let missing = a
                    .attachment_path
                    .as_ref()
                    .map(|_| !flags.next().unwrap_or(true))
                    .unwrap_or(false);
                RowVm::of(a, missing)
            })
            .collect();
        // 旧 boundsInitRef：首帧拿到数据后一次性填默认日期范围（用户清空后不再回填）
        if !self.bounds_init.get_untracked() {
            let (min, max) = date_bounds(&rows);
            if min.is_some() || max.is_some() {
                self.f_start.set(min.clone().unwrap_or_default());
                self.f_end.set(max.clone().unwrap_or_default());
            } else {
                self.f_start.set(EMPTY_RANGE_START.to_string());
                self.f_end.set(today_str());
            }
            self.bounds_init.set(true);
        }
        self.rows.set(rows);
        self.loading.set(false);
    }

    /// 写库后：令全局版本信号失效 → Page 的 effect 重查（等价旧页写完后 refresh()）。
    fn wrote(self) {
        self.version.update(|v| *v += 1);
    }

    fn toggle_select(self, id: i64) {
        self.picked.update(|v| match v.iter().position(|x| *x == id) {
            Some(i) => {
                v.remove(i);
            }
            None => v.push(id),
        });
    }

    /// 旧 `toggleSelectAll`：全选态 → 清空，否则全选当前筛选结果。
    fn toggle_select_all(self) {
        let rows = self.filtered.get_untracked();
        let picked = self.picked.get_untracked();
        let all_on = !rows.is_empty() && rows.iter().all(|r| picked.contains(&r.id));
        self.picked.set(if all_on {
            Vec::new()
        } else {
            rows.iter().map(|r| r.id).collect()
        });
    }

    /// 旧 `resetFilters`（日期回默认范围）。
    fn reset_filters(self) {
        self.kw.set(String::new());
        self.f_type.set(ALL_TYPE.to_string());
        self.f_status.set(ALL_STATUS.to_string());
        let (min, max) = date_bounds(&self.rows.get_untracked());
        self.f_start.set(min.unwrap_or_else(|| EMPTY_RANGE_START.to_string()));
        self.f_end.set(max.unwrap_or_else(today_str));
    }

    // ── 工具栏 ──

    /// 旧「添加活动」。
    fn open_add(self) {
        self.form.set(Some(Form::default()));
    }

    /// 旧「编辑活动」（选中一行 → ActivityFormDialog `editingId`）。
    fn open_edit(self) {
        let sel = self.picked.get_untracked();
        if sel.len() != 1 {
            self.info("请选中一行活动进行编辑");
            return;
        }
        let id = sel[0];
        self.form.set(Some(Form {
            loading: true,
            ..Form::default()
        }));
        let ctl = self;
        spawn(async move {
            match ctl.read("查询学术活动失败", |c| activity::get_activity_by_id(c, id)) {
                Ok(Some(a)) => ctl.form.set(Some(Form::of(a))),
                Ok(None) => ctl.form.update(|f| {
                    if let Some(f) = f {
                        f.loading = false;
                        f.err = "未找到该活动记录，可能已被删除。".to_string();
                    }
                }),
                Err(e) => ctl.form.update(|f| {
                    if let Some(f) = f {
                        f.loading = false;
                        f.err = e;
                    }
                }),
            }
        });
    }

    fn patch_form(self, f: impl FnOnce(&mut Form)) {
        self.form.update(|cur| {
            if let Some(form) = cur {
                f(form);
            }
        });
    }

    /// 渲染期读表单字段（**跟踪**订阅 `form`：编辑回填/换文件后控件要重绘）。
    fn form_get(&self, get: impl Fn(&Form) -> String) -> String {
        match self.form.get() {
            Some(f) => get(&f),
            None => String::new(),
        }
    }

    fn form_busy(&self) -> bool {
        matches!(self.form.get_untracked(), Some(f) if f.loading || f.submitting)
    }

    /// 旧 `handleSubmit`：仅名称必填；提交 = 先处理附件（add/replace/delete/none）再入库。
    fn submit_form(self) {
        let Some(form) = self.form.get_untracked() else {
            return;
        };
        self.patch_form(|f| {
            f.err = String::new();
            f.submitting = true;
        });
        let name = form.name.trim().to_string();
        if name.is_empty() {
            self.patch_form(|f| {
                f.submitting = false;
                f.err = "活动名称不能为空".to_string();
            });
            return;
        }
        let (action, old_path, new_file) = form.att_state();
        let type_label = form.r#type.clone();
        let ctl = self;
        let edit_id = form.id;
        let input = ActivityInput {
            name,
            r#type: form.r#type.clone(),
            status: trim_opt(&form.status),
            organizer: trim_opt(&form.organizer),
            start_date: trim_opt(&form.start_date),
            end_date: trim_opt(&form.end_date),
            location: trim_opt(&form.location),
            participants: trim_opt(&form.participants),
            description: trim_opt(&form.description),
            attachment_path: None,
        };
        spawn(async move {
            // 旧 applyAttachment
            let att: Result<Option<String>, String> = (|| -> Result<Option<String>, String> {
                match action {
                    "delete" => {
                        if let Some(p) = &old_path {
                            attachments::delete_attachment(Path::new(p)).map_err(|e| e.to_string())?;
                        }
                        Ok(None)
                    }
                    "add" | "replace" => {
                        let src = PathBuf::from(new_file.unwrap_or_default());
                        let old = if action == "replace" {
                            old_path.as_deref().map(Path::new)
                        } else {
                            None
                        };
                        save_activity_attachment(&src, &type_label, old)
                            .map(|p| Some(p.to_string_lossy().into_owned()))
                    }
                    _ => Ok(old_path.clone()),
                }
            })();
            let attachment_path = match att {
                Ok(p) => p,
                Err(e) => {
                    ctl.patch_form(|f| {
                        f.submitting = false;
                        f.err = e.clone();
                    });
                    ctl.info(format!("处理活动附件失败：{e}"));
                    return;
                }
            };
            let mut input = input.clone();
            input.attachment_path = attachment_path;
            let result = ctl.read(
                if edit_id > 0 { "更新学术活动失败" } else { "新增学术活动失败" },
                |c| {
                    if edit_id > 0 {
                        activity::update_activity(c, edit_id, input.clone()).map(|_| ())
                    } else {
                        activity::add_activity(c, input.clone()).map(|_| ())
                    }
                },
            );
            match result {
                Ok(()) => {
                    // 旧 handleSubmitActivity：清空勾选 + refresh + 关窗
                    ctl.picked.set(Vec::new());
                    ctl.form.set(None);
                    ctl.wrote();
                }
                Err(e) => {
                    // 旧 ActivityFormDialog：提交失败 → 弹窗内 .form-error 显示，弹窗不关
                    ctl.patch_form(|f| {
                        f.submitting = false;
                        f.err = e.clone();
                    });
                }
            }
        });
    }

    /// 旧「删除活动」→ 自绘确认框。
    fn ask_delete(self) {
        let picked = self.picked.get_untracked();
        if picked.is_empty() {
            self.info("请先勾选要删除的活动行");
            return;
        }
        self.del_ask.set(Some(DeleteAsk { count: picked.len() }));
    }

    /// 旧 `confirmDelete`：删库（core 同时返回附件路径）→ 清盘 → 清勾选 → refresh。
    fn confirm_delete(self) {
        let ids = self.picked.get_untracked();
        self.del_ask.set(None);
        let ctl = self;
        spawn(async move {
            match ctl.read("删除学术活动失败", |c| activity::delete_activities(c, &ids)) {
                Ok(paths) => {
                    for p in paths.into_iter().flatten() {
                        let _ = attachments::delete_attachment(Path::new(&p));
                    }
                    ctl.picked.set(Vec::new());
                    ctl.wrote();
                }
                Err(e) => ctl.error.set(e),
            }
        });
    }

    // ── 导出 ──

    /// 旧 `handleExportExcel`（导出全部活动，9 列不含附件）。
    fn export_excel(self) {
        let ctl = self;
        spawn(async move {
            let answer = pick_save_path(
                SaveDialog::new()
                    .file_name(format!("活动信息_{}.xlsx", stamp()))
                    .filter(xlsx_filter()),
            )
            .await;
            let Ok(Some(path)) = answer else { return };
            let list = match ctl.read("查询学术活动失败", |c| activity::list_activities(c)) {
                Ok(v) => v,
                Err(e) => {
                    ctl.info(format!("导出失败：{e}"));
                    return;
                }
            };
            match excel::export_activities_to_xlsx(&path, &list) {
                Ok(()) => ctl.info(format!("导出成功：{}", path.display())),
                Err(e) => ctl.info(format!("导出失败：{e}")),
            }
        });
    }

    /// 旧 `handleExportAttachments`：直接拷进所选目录（无子目录），重名加时间戳再递增序号。
    fn export_attachments(self) {
        let rows: Vec<RowVm> = self
            .filtered
            .get_untracked()
            .into_iter()
            .filter(|r| r.attachment.is_some())
            .collect();
        if rows.is_empty() {
            self.info("当前筛选结果中没有带附件的活动");
            return;
        }
        let ctl = self;
        spawn(async move {
            let answer = pick_paths(OpenDialog::folders().title("选择附件保存位置")).await;
            let Ok(Some(dirs)) = answer else { return };
            let Some(dir) = dirs.first() else { return };
            let mut count = 0_usize;
            let mut skipped = 0_usize;
            let mut failure: Option<String> = None;
            for r in &rows {
                let Some(p) = r.attachment.as_deref() else { continue };
                if r.missing {
                    skipped += 1;
                    continue;
                }
                let filename = file_name_of(p);
                let (base, ext) = match filename.rfind('.') {
                    Some(i) if i > 0 => (&filename[..i], &filename[i..]),
                    _ => (filename.as_str(), ""),
                };
                let attempts = [
                    dir.join(&filename),
                    dir.join(format!("{base}_{}{ext}", millis())),
                ];
                let mut ok = false;
                for cand in attempts.iter() {
                    if copy_file(Path::new(p), cand).is_ok() {
                        ok = true;
                        break;
                    }
                }
                if !ok {
                    // 旧页第三道兜底：{base}_2{ext}、{base}_3{ext}…
                    for n in 2..=8usize {
                        let cand = dir.join(format!("{base}_{n}{ext}"));
                        if copy_file(Path::new(p), &cand).is_ok() {
                            ok = true;
                            break;
                        }
                    }
                }
                if !ok {
                    failure = Some(format!("无法复制附件 {filename}"));
                    break;
                }
                count += 1;
            }
            match failure {
                Some(err) => ctl.info(format!("导出附件失败：{err}")),
                None => {
                    let mut msg = format!("导出完成，共 {count} 个活动附件");
                    if skipped > 0 {
                        msg.push_str(&format!("\n（{skipped} 个附件文件缺失，已跳过）"));
                    }
                    if count > 0 {
                        msg.push_str(&format!("\n保存位置：{}", dir.display()));
                    }
                    ctl.info(msg);
                }
            }
        });
    }

    // ── 行内附件菜单（旧 handleAttachmentAction） ──

    fn att_action(self, row: RowVm, action: &'static str) {
        self.att_menu.set(-1);
        let path = row.attachment.clone();
        // 只读动作前置检查：文件已被程序外删除
        if path.is_some() && row.missing && matches!(action, "view" | "download" | "open_path") {
            self.info(MISSING_HINT);
            return;
        }
        let ctl = self;
        match action {
            "view" => {
                let Some(p) = path else {
                    self.info("附件不存在");
                    return;
                };
                spawn(async move {
                    if let Err(e) = open_path(&p).await {
                        ctl.info(format!("无法打开附件：{e}"));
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
                        let dir = Path::new(&p).parent().map(Path::to_path_buf);
                        if let Some(dir) = dir {
                            if let Err(e) = open_path(dir).await {
                                ctl.info(format!("无法打开附件路径：{e}"));
                            }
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
                            .file_name(&name)
                            .filter(FileFilter::new("所有文件", ["*"])),
                    )
                    .await;
                    let Ok(Some(dest)) = answer else { return };
                    match copy_file(Path::new(&p), &dest) {
                        Ok(()) => ctl.info(format!("附件已保存到：\n{}", dest.display())),
                        Err(e) => ctl.info(format!("保存附件失败：{e}")),
                    }
                });
            }
            "upload" | "replace" => {
                let old = path.clone().map(PathBuf::from);
                let type_label = row.r#type.clone();
                let id = row.id;
                spawn(async move {
                    let answer = pick_paths(OpenDialog::files().title("选择活动附件文件")).await;
                    let Ok(Some(files)) = answer else { return };
                    let Some(src) = files.first() else { return };
                    let new = match save_activity_attachment(src, &type_label, old.as_deref()) {
                        Ok(p) => p.to_string_lossy().into_owned(),
                        Err(e) => {
                            ctl.info(format!("更新活动附件失败：{e}"));
                            return;
                        }
                    };
                    let r = ctl.read_str(|c| {
                        let a = activity::get_activity_by_id(c, id)
                            .map_err(|e| e.to_string())?
                            .ok_or_else(|| "活动记录不存在".to_string())?;
                        let row = RowVm::of(a, false);
                        activity::update_activity(c, id, row.input(Some(new.clone())))
                            .map_err(|e| e.to_string())
                    });
                    match r {
                        Ok(()) => ctl.wrote(),
                        Err(e) => ctl.info(format!("更新活动附件失败：{e}")),
                    }
                });
            }
            _ => {
                // delete：无附件先提示，再开「确认删除附件」弹窗
                if path.is_none() {
                    self.info("没有可删除的附件");
                    return;
                }
                self.att_ask.set(Some(AttAsk { row }));
            }
        }
    }

    /// 旧 `executeAttachmentDelete`。
    fn confirm_att_delete(self) {
        let Some(row) = self.att_ask.get_untracked().map(|a| a.row) else {
            return;
        };
        self.att_ask.set(None);
        let Some(p) = row.attachment.clone() else {
            return;
        };
        let ctl = self;
        spawn(async move {
            if let Err(e) = attachments::delete_attachment(Path::new(&p)) {
                ctl.info(format!("删除附件失败：{e}"));
                return;
            }
            let r = ctl.read_str(|c| {
                let a = activity::get_activity_by_id(c, row.id)
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| "活动记录不存在".to_string())?;
                let cur = RowVm::of(a, false);
                activity::update_activity(c, row.id, cur.input(None)).map_err(|e| e.to_string())
            });
            match r {
                Ok(()) => ctl.wrote(),
                Err(e) => ctl.info(format!("删除附件失败：{e}")),
            }
        });
    }

    /// 表单「选择文件 / 重新选择替换」。
    fn pick_form_file(self) {
        let ctl = self;
        spawn(async move {
            let answer = pick_paths(OpenDialog::files().title("选择附件文件")).await;
            if let Ok(Some(files)) = answer {
                if let Some(f) = files.first() {
                    ctl.patch_form(|form| {
                        form.new_file = f.to_string_lossy().into_owned();
                        form.removed = false;
                        form.err = String::new();
                    });
                }
            }
        });
    }

    /// 旧 `removeAttachment`。
    fn remove_form_file(self) {
        self.patch_form(|f| {
            if !f.new_file.is_empty() {
                f.new_file = String::new();
                if f.cur_att.is_some() {
                    f.removed = false;
                } else {
                    f.removed = true;
                }
            } else if f.cur_att.is_some() {
                f.removed = true;
                f.new_file = String::new();
            }
        });
    }
}

const MISSING_HINT: &str =
    "该活动附件文件已被删除（可能为程序外操作）。\n可通过「替换」重新上传附件，或「删除」清理此附件记录。";

/// 旧 `dateRange`：现有活动开始日期 min/max。
fn date_bounds(rows: &[RowVm]) -> (Option<String>, Option<String>) {
    let mut min: Option<String> = None;
    let mut max: Option<String> = None;
    for r in rows {
        if r.start_date.is_empty() {
            continue;
        }
        if min.as_deref().is_none_or(|m| r.start_date.as_str() < m) {
            min = Some(r.start_date.clone());
        }
        if max.as_deref().is_none_or(|m| r.start_date.as_str() > m) {
            max = Some(r.start_date.clone());
        }
    }
    (min, max)
}

/// 旧 `filteredActivities` 的单条判定。
fn matches(r: &RowVm, kw: &str, ft: &str, fs: &str, start: &str, end: &str) -> bool {
    if ft != ALL_TYPE && r.r#type != ft {
        return false;
    }
    if fs != ALL_STATUS && r.status != fs {
        return false;
    }
    if !kw.is_empty() {
        let hay = format!(
            "{} {} {} {}",
            r.name, r.description, r.participants, r.location
        )
        .to_lowercase();
        if !hay.contains(kw) {
            return false;
        }
    }
    if r.start_date.is_empty() {
        return false; // 无开始日期：旧页日期条件将其筛除
    }
    if !start.is_empty() && r.start_date.as_str() < start {
        return false;
    }
    if !end.is_empty() && r.start_date.as_str() > end {
        return false;
    }
    true
}

/// 活动附件落盘（kind=Activity → `{root}/activities/{类别}/`；old 非空 = 替换并删旧）。
fn save_activity_attachment(
    source: &Path,
    type_label: &str,
    old: Option<&Path>,
) -> Result<PathBuf, String> {
    let ctx = AttachmentContext {
        financial_code: None,
        category: Some(type_label.to_string()),
        amount: None,
        date: None,
        base_folder: None,
    };
    attachments::save_attachment(
        state::db().root_dir(),
        AttachmentKind::Activity,
        source,
        &ctx,
        old,
    )
    .map_err(|e| format!("{e}"))
}

fn copy_file(source: &Path, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目标目录失败：{e}"))?;
    }
    std::fs::copy(source, dest).map(|_| ()).map_err(|e| e.to_string())
}

// ─────────────────────────────────────────────────────────────────────────────
// 渲染
// ─────────────────────────────────────────────────────────────────────────────

/// 工具条（旧 `.expense-toolbar`）。
fn toolbar(ctl: Ctl) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap_2()
        .flex_shrink_0()
        .child(
            text("活动管理")
                .text_size(px(FS_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .flex_1()
                .min_w(px(0.0))
                .text_color(move || theme().foreground),
        )
        .child(btn_str("添加活动", Kind::Primary, || false, move || {
            ctl.open_add()
        }))
        .child(btn_str(
            "编辑活动",
            Kind::Normal,
            move || ctl.picked.get().len() != 1,
            move || ctl.open_edit(),
        ))
        .child(btn_str(
            "删除活动",
            Kind::Danger,
            move || ctl.picked.get().is_empty(),
            move || ctl.ask_delete(),
        ))
        .into_element()
}

fn sub_label(text_value: &'static str) -> AnyElement {
    text(text_value)
        .text_size(px(FS_LABEL))
        .flex_shrink_0()
        .text_color(move || theme().muted_foreground)
        .into_element()
}

/// 筛选行（旧 `.expense-filter`）。
fn filter_bar(ctl: Ctl) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(6.0))
        .px(px(12.0))
        .py(px(8.0))
        .flex_shrink_0()
        .rounded(px(8.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().muted.opacity(0.5))
        .child(sub_label("关键词:"))
        .child(
            view()
                .w(px(200.0))
                .flex_shrink_0()
                .child(field(
                    move || ctl.kw.get(),
                    move |v| ctl.kw.set(v),
                    "按名称/描述/参与人员/地点搜索",
                    false,
                    28.0,
                )),
        )
        .child(sub_label("类型:"))
        .child(enum_select(
            move || ctl.f_type.get(),
            type_items(true),
            Some(110.0),
            28.0,
            move |v| ctl.f_type.set(v),
        ))
        .child(sub_label("状态:"))
        .child(enum_select(
            move || ctl.f_status.get(),
            status_items(true),
            Some(110.0),
            28.0,
            move |v| ctl.f_status.set(v),
        ))
        .child(sub_label("活动日期:"))
        .child(
            view()
                .w(px(112.0))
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
        .child(text("至").text_size(px(FS_LABEL)).flex_shrink_0().text_color(move || theme().foreground))
        .child(
            view()
                .w(px(112.0))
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
        .child(btn_str("重置筛选", Kind::Filter, || false, move || {
            ctl.reset_filters()
        }))
        .child(view().flex_1().min_w(px(0.0)))
        .child(btn_str("导出信息", Kind::Filter, || false, move || {
            ctl.export_excel()
        }))
        .child(btn_str("导出材料", Kind::Filter, || false, move || {
            ctl.export_attachments()
        }))
        .into_element()
}

/// 附件按钮（旧 `.voucher-btn`：28×28、有附件回形针、无附件加号、缺失标红）。
fn voucher_btn(ctl: Ctl, row: RowVm) -> AnyElement {
    let has = row.attachment.is_some();
    let missing = row.missing;
    let tip: &'static str = if has {
        if missing {
            "附件文件缺失（点击查看处理）"
        } else {
            "管理附件"
        }
    } else {
        "添加附件"
    };
    view()
        .w(px(28.0))
        .h(px(28.0))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .tooltip(crate::ui::tip(text(tip.to_string())))
        .cursor_pointer()
        .border(px(1.0))
        .border_color(move || {
            if missing {
                adaptive(MISS_BORDER, MISS_BORDER)
            } else if has {
                theme().primary.opacity(0.4)
            } else {
                theme().border
            }
        })
        .bg(move || theme().card)
        .hover(|s| {
            s.bg(move || {
                if missing {
                    adaptive(0xFDECEA, 0xFDECEA).opacity(0.5)
                } else {
                    theme().accent
                }
            })
        })
        .active(|s| s.opacity(0.85))
        .on_press({
            let r = row.clone();
            move || {
                let open = ctl.att_menu.get_untracked() == r.id;
                ctl.att_menu.set(if open { -1 } else { r.id });
            }
        })
        .child(
            canvas({
                let stroke = move || -> Hsla {
                    if missing {
                        rgb(RED).to_hsla()
                    } else if has {
                        rgb(0x0078D4).to_hsla()
                    } else {
                        color(theme().muted_foreground)
                    }
                };
                move || {
                    let p = Painter::new()
                        .stroke_color(stroke())
                        .line_width(px(1.4))
                        .line_cap(LineCap::Round);
                    if has {
                        // 旧 svg：M11.5 4.5 v6 a3.5 … V4 a2 2 0 0 1 4 0 v6.5
                        p.begin_path()
                            .move_to(11.5, 4.5)
                            .line_to(11.5, 10.5)
                            .arc(8.0, 10.5, 3.5, Radians(0.0), Radians(std::f32::consts::PI))
                            .line_to(4.5, 4.0)
                            .arc(
                                6.5,
                                4.0,
                                2.0,
                                Radians(std::f32::consts::PI),
                                Radians(std::f32::consts::TAU),
                            )
                            .line_to(8.5, 10.5)
                            .stroke()
                    } else {
                        p.line_width(px(1.5))
                            .begin_path()
                            .move_to(8.0, 3.0)
                            .line_to(8.0, 13.0)
                            .move_to(3.0, 8.0)
                            .line_to(13.0, 8.0)
                            .stroke()
                    }
                }
            })
            .w(px(16.0))
            .h(px(16.0))
            .flex_shrink_0(),
        )
        .into_element()
}

/// 行内附件菜单（旧 `.voucher-menu`：absolute 挂按钮下方，宽 ≥110）。
fn voucher_menu(ctl: Ctl, row: RowVm) -> AnyElement {
    let has = row.attachment.is_some();
    view()
        .absolute()
        .top(px(30.0))
        .left(px(-10.0))
        .min_w(px(110.0))
        .p_1()
        .rounded(px(8.0))
        .bg(move || theme().popover)
        .text_color(move || theme().popover_foreground)
        .border(px(1.0))
        .border_color(move || theme().border)
        .child(if has {
            vec![
                voucher_item(ctl, "查看", row.clone(), "view"),
                voucher_item(ctl, "路径", row.clone(), "open_path"),
                voucher_item(ctl, "下载", row.clone(), "download"),
                voucher_item(ctl, "替换", row.clone(), "replace"),
                divider(),
                voucher_item(ctl, "删除", row.clone(), "delete"),
            ]
        } else {
            vec![voucher_item(ctl, "上传附件", row.clone(), "upload")]
        })
        .into_element()
}

fn voucher_item(ctl: Ctl, label: &'static str, row: RowVm, action: &'static str) -> AnyElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(4.0))
        .cursor_pointer()
        .hover(|s| s.bg(move || theme().accent))
        .on_press(move || {
            ctl.att_menu.set(-1);
            ctl.att_action(row.clone(), action);
        })
        .child(
            text(label)
                .text_size(px(FS_BTN_MENU))
                .text_color(move || {
                    if action == "delete" {
                        adaptive(RED, RED)
                    } else {
                        theme().foreground
                    }
                }),
        )
        .into_element()
}

/// 一行活动（旧 `<tr>`）。
fn data_row(ctl: Ctl, tpl: String, r: RowVm) -> AnyElement {
    let id = r.id;
    let for_menu = r.clone();
    grid_row(
        vec![
            g_box(
                check_box(
                    {
                        let c = ctl;
                        move || c.picked.get().iter().any(|x| *x == id)
                    },
                    move || ctl.toggle_select(id),
                ),
                false,
            ),
            g_cell(r.name.clone(), false),
            g_cell(r.r#type.clone(), false),
            g_cell(r.status.clone(), false),
            g_cell(r.organizer.clone(), false),
            g_cell(r.start_date.clone(), false),
            g_cell(r.end_date.clone(), false),
            g_cell(r.location.clone(), false),
            g_cell(r.participants.clone(), false),
            view()
                .relative()
                .flex_row()
                .items_center()
                .justify_center()
                .min_w(px(0.0))
                .border_b(px(1.0))
                .border_color(move || theme().border.opacity(0.4))
                .child(voucher_btn(ctl, for_menu.clone()))
                .child(when(
                    move || ctl.att_menu.get() == id,
                    move || voucher_menu(ctl, for_menu.clone()),
                ))
                .into_element(),
        ],
        &tpl,
        32.0,
    )
    .hover(|s| s.bg(move || theme().accent.opacity(0.4)))
    .into_element()
}

/// 表体（旧 `.table-frame` > `.data-table`：表头固定、表体滚动、空态提示）。
fn table_frame(ctl: Ctl) -> AnyElement {
    let tpl = cols_tpl(ctl.table_w.get());
    let head = vec![
        g_box(
            check_box(
                {
                    let c = ctl;
                    move || {
                        let rows = c.filtered.get();
                        let picked = c.picked.get();
                        !rows.is_empty() && rows.iter().all(|r| picked.contains(&r.id))
                    }
                },
                move || ctl.toggle_select_all(),
            ),
            true,
        ),
        g_head("活动名称", false, false, true),
        g_head("类型", false, false, true),
        g_head("状态", false, false, true),
        g_head("主办方", false, false, true),
        g_head("开始日期", false, false, true),
        g_head("结束日期", false, false, true),
        g_head("活动地点", false, false, true),
        g_head("参与人员", false, false, true),
        g_head("活动附件", false, true, true),
    ];
    view()
        .flex_1()
        .min_h(px(0.0))
        .rounded(px(8.0))
        .border(px(1.0))
        .border_color(move || theme().border)
        .overflow_hidden()
        .on_layout({
            let sig = ctl.table_w;
            move |b: &Bounds<Points>| {
                let w = b.size.width.0.round();
                if w > 1.0 && sig.get_untracked() != w {
                    sig.set(w);
                }
            }
        })
        .child(grid_head(head, &tpl).into_element())
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .child(dynamic(move || {
                    let tpl = cols_tpl(ctl.table_w.get());
                    let rows = ctl.filtered.get();
                    if rows.is_empty() {
                        return vec![view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .justify_center()
                            .py_6()
                            .child(
                                text("暂无活动记录")
                                    .text_size(px(FS_CELL))
                                    .text_color(move || theme().muted_foreground),
                            )
                            .into_element()];
                    }
                    rows.into_iter().map(|r| data_row(ctl, tpl.clone(), r)).collect()
                }))
                .into_element(),
        )
        .into_element()
}

/// 表单「活动附件」行（旧 label + `.file-path-label` + 选择/移除按钮 + hint 行）。
fn att_field(ctl: Ctl) -> AnyElement {
    view()
        .gap(px(4.0))
        .flex_shrink_0()
        .child(
            text("活动附件")
                .text_size(px(FS_LABEL))
                .text_color(move || theme().muted_foreground),
        )
        .child(dynamic(move || {
            let Some(f) = ctl.form.get() else {
                return Vec::<AnyElement>::new();
            };
            let label = f.att_label();
            let can_remove = f.can_remove();
            let busy = f.loading;
            let mut out: Vec<AnyElement> = vec![
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .max_w(px(220.0))
                            .overflow_hidden()
                            .tooltip(crate::ui::tip(text(label.clone())))
                            .child(
                                text(label.clone())
                                    .truncate()
                                    .text_size(px(FS_LABEL))
                                    .text_color(move || theme().muted_foreground),
                            ),
                    )
                    .child(btn_str(
                        f.select_btn(),
                        Kind::File,
                        move || busy,
                        move || ctl.pick_form_file(),
                    ))
                    .child(btn_str(
                        "移除附件",
                        Kind::File,
                        move || !can_remove || busy,
                        move || ctl.remove_form_file(),
                    ))
                    .into_element(),
            ];
            let hint = if f.cur_att.is_some() && !f.removed && f.new_file.is_empty() {
                Some(format!("当前附件: {}", f.cur_att.clone().unwrap_or_default()))
            } else if !f.new_file.is_empty() {
                Some(format!("已选: {}", f.new_file))
            } else {
                None
            };
            if let Some(h) = hint {
                out.push(muted(h, 11.0).into_element());
            }
            out
        }))
        .into_element()
}

/// 活动表单弹窗（旧 `ActivityFormDialog`，宽 560）。
fn form_dialog(ctl: Ctl) -> AnyElement {
    let Some(f) = ctl.form.get_untracked() else {
        return view().into_element();
    };
    let title = if f.id > 0 { "编辑活动信息" } else { "新增活动信息" };
    let g = |ctl: Ctl, get: fn(&Form) -> String| move || ctl.form_get(move |f| get(f));
    let s = |ctl: Ctl, set: fn(&mut Form, String)| move |v: String| {
        ctl.patch_form(move |f| set(f, v));
    };
    let body = view()
        .gap(px(12.0))
        .child(form_error(move || match ctl.form.get() {
            Some(f) => f.err.clone(),
            None => String::new(),
        }))
        .child(form_info(
            move || matches!(ctl.form.get(), Some(f) if f.loading),
            "正在加载活动数据…",
        ))
        .child(f_row(
            "活动名称 *",
            field(g(ctl, |f| f.name.clone()), s(ctl, |f, v| f.name = v), "请输入活动名称，必填", false, 30.0),
        ))
        .child(f_row(
            "活动类型",
            enum_select(
                g(ctl, |f| f.r#type.clone()),
                type_items(false),
                None,
                30.0,
                move |v| ctl.patch_form(|f| f.r#type = v),
            ),
        ))
        .child(f_row(
            "活动状态",
            enum_select(
                g(ctl, |f| f.status.clone()),
                status_items(false),
                None,
                30.0,
                move |v| ctl.patch_form(|f| f.status = v),
            ),
        ))
        .child(f_row(
            "主办方",
            field(g(ctl, |f| f.organizer.clone()), s(ctl, |f, v| f.organizer = v), "请输入主办方", false, 30.0),
        ))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_shrink_0()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(f_row(
                            "开始日期",
                            crate::ui::date_field(g(ctl, |f| f.start_date.clone()), s(ctl, |f, v| f.start_date = v), "YYYY-MM-DD", 30.0, -1.0, || {}),
                        )),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(f_row(
                            "结束日期",
                            crate::ui::date_field(g(ctl, |f| f.end_date.clone()), s(ctl, |f, v| f.end_date = v), "YYYY-MM-DD", 30.0, -1.0, || {}),
                        )),
                ),
        )
        .child(f_row(
            "活动地点",
            field(g(ctl, |f| f.location.clone()), s(ctl, |f, v| f.location = v), "请输入活动地点", false, 30.0),
        ))
        .child(f_row(
            "参与人员",
            field(g(ctl, |f| f.participants.clone()), s(ctl, |f, v| f.participants = v), "请输入参与人员", true, 44.0),
        ))
        .child(f_row(
            "活动描述",
            field(g(ctl, |f| f.description.clone()), s(ctl, |f, v| f.description = v), "请输入活动描述", true, 62.0),
        ))
        .child(att_field(ctl));
    let busy = move || ctl.form_busy();
    modal(
        title,
        560.0,
        move || ctl.form.set(None),
        body,
        vec![
            btn_str(
                "取消",
                Kind::Normal,
                {
                    let b = busy.clone();
                    move || b()
                },
                move || ctl.form.set(None),
            ),
            btn(
                move || {
                    SharedString::from(if matches!(ctl.form.get_untracked(), Some(f) if f.submitting) {
                        "保存中..."
                    } else {
                        "保存"
                    })
                },
                Kind::Primary,
                busy,
                move || ctl.submit_form(),
            ),
        ],
    )
}

/// 批量删除确认（旧自绘对话框，宽 400）。
fn delete_dialog(ctl: Ctl) -> AnyElement {
    let Some(ask) = ctl.del_ask.get_untracked() else {
        return view().into_element();
    };
    let n = ask.count;
    modal(
        "确认删除",
        400.0,
        move || ctl.del_ask.set(None),
        view().child(
            text(format!(
                "确定要删除选中的 {n} 条活动记录吗？相关附件也将被删除（如果存在）。此操作不可恢复。"
            ))
            .text_size(px(FS_CELL))
            .text_color(move || theme().foreground),
        ),
        vec![
            btn_str("取消", Kind::Normal, || false, move || ctl.del_ask.set(None)),
            btn_str("确认删除", Kind::Primary, || false, move || ctl.confirm_delete()),
        ],
    )
}

/// 附件删除确认（旧自绘对话框，宽 400）。
fn att_delete_dialog(ctl: Ctl) -> AnyElement {
    if ctl.att_ask.get_untracked().is_none() {
        return view().into_element();
    }
    modal(
        "确认删除附件",
        400.0,
        move || ctl.att_ask.set(None),
        view().child(
            text("确定要删除该活动的附件文件吗？此操作不可恢复。")
                .text_size(px(FS_CELL))
                .text_color(move || theme().foreground),
        ),
        vec![
            btn_str("取消", Kind::Normal, || false, move || ctl.att_ask.set(None)),
            btn_str("确认删除", Kind::Primary, || false, move || ctl.confirm_att_delete()),
        ],
    )
}

#[component]
pub fn Page() -> impl IntoElement {
    let ctx = state::ctx();

    let rows = signal(Vec::<RowVm>::new());
    let loading = signal(true);
    let error = signal(String::new());
    let kw = signal(String::new());
    let f_type = signal(ALL_TYPE.to_string());
    let f_status = signal(ALL_STATUS.to_string());
    let f_start = signal(String::new());
    let f_end = signal(String::new());
    let bounds_init = signal(false);
    let picked = signal(Vec::<i64>::new());
    let att_menu = signal(-1_i64);
    let form = signal(None::<Form>);
    let del_ask = signal(None::<DeleteAsk>);
    let att_ask = signal(None::<AttAsk>);
    let table_w = signal(0.0_f32);

    // 旧 filteredActivities
    let filtered = computed(move || {
        let k = kw.get().trim().to_lowercase();
        let ft = f_type.get();
        let fs = f_status.get();
        let start = f_start.get();
        let end = f_end.get();
        rows.get()
            .into_iter()
            .filter(|r| matches(r, &k, &ft, &fs, start.trim(), end.trim()))
            .collect()
    });

    let ctl = Ctl {
        version: ctx.version,
        rows,
        loading,
        error,
        kw,
        f_type,
        f_status,
        f_start,
        f_end,
        bounds_init,
        picked,
        att_menu,
        form,
        del_ask,
        att_ask,
        table_w,
        filtered,
    };

    // 旧 useEffect([]) + 写库后 refresh()：首帧与任何数据变化后重查
    effect(move || {
        let _ = ctx.version.get();
        ctl.reload();
    });

    view()
        .flex_1()
        .min_h(px(0.0))
        .gap(px(12.0))
        .overflow_hidden()
        .child(toolbar(ctl))
        .child(dynamic(move || {
            let err = ctl.error.get();
            if err.is_empty() {
                None
            } else {
                Some(placeholder_card(format!("操作失败：{err}"), true).into_element())
            }
        }))
        .child(filter_bar(ctl))
        .child(dynamic(move || {
            if ctl.loading.get() {
                return placeholder_card("正在加载活动数据…", false).into_element();
            }
            table_frame(ctl)
        }))
        .child(when(
            move || ctl.del_ask.get().is_some(),
            move || delete_dialog(ctl),
        ))
        .child(when(
            move || ctl.att_ask.get().is_some(),
            move || att_delete_dialog(ctl),
        ))
        .child(when(
            move || ctl.form.get().is_some(),
            move || form_dialog(ctl),
        ))
        .into_element()
}
