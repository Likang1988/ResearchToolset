//! 学术活动页（Native Shell 重构）。
//!
//! 列（对齐旧页 src/pages/ProjectActivityPage.tsx）：勾选 / 活动名称 / 类型 /
//! 状态 / 主办方 / 开始日期 / 结束日期 / 活动地点 / 参与人员 / 活动附件。
//! `academic_activities` 为全局表（无 project_id），本页无项目下拉。
//! 筛选：关键词（名称/描述/参与人员/地点 contains）+ 类型/状态下拉 +
//! 开始日期范围（文本 YYYY-MM-DD；初值=数据 min/max，空数据兜底 2020-01-01～
//! 今天，对齐 src/dateDefaults.ts）。旧页无 start_date 的行会被日期条件筛除，
//! 本页一致。
//! 工具栏：添加 / 编辑（选中一行）/ 批量删除（alert_dialog 确认，删库后清盘）/
//! 导出信息（Excel）/ 刷新。附件动作窗：查看 / 路径 / 下载 / 替换 / 删除
//! （无附件时=上传）。活动附件路径规则 kind=activity（`activities/{类别}/`）；
//! 写库统一走 `update_activity`（活动无独立 *_attachment_path 函数，
//! 见 core services::activity 与 src-tauri update_activity 语义）。
//!
//! 共享小 helper 内联在本文件（同构三页各自内联一份，禁建共享文件）。

use std::path::{Path, PathBuf};

use chrono::Local;
use nsh_base::{alert_dialog, button, dialog as nsh_dialog, input, select, theme, SelectEntry, SelectItem};
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;

use research_toolset_core::attachments::{self, AttachmentContext, AttachmentKind};
use research_toolset_core::excel;
use research_toolset_core::models::AcademicActivity;
use research_toolset_core::services::activity::{
    self, ActivityInput, ACTIVITY_STATUSES, ACTIVITY_TYPES,
};

use crate::state;
use crate::ui;

// ───────────────────── 内联小组合 helper（同构三页各留一份） ─────────────────────

/// 数据为空时日期筛选的兜底起点（对齐 src/dateDefaults.ts）。
const EMPTY_RANGE_START: &str = "2020-01-01";

/// 今天（YYYY-MM-DD）。
fn today_str() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

/// 导出文件名时间戳（对齐旧页 YYYYMMDD_HHMMSS）。
fn export_ts() -> String {
    Local::now().format("%Y%m%d_%H%M%S").to_string()
}

/// 空串/全空白 → None（表单可选项统一处理）。
fn to_opt(s: &str) -> Option<String> {
    let t = s.trim().to_string();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

/// 单行受控文本框。
fn text_box(placeholder: &'static str, sig: Signal<String>, width: f32) -> Input {
    input()
        .value(move || sig.get())
        .placeholder(placeholder)
        .on_change(move |t: &str| sig.set(t.to_string()))
        .w(px(width))
        .min_w(px(width))
        .h(px(30.0))
        .px_2()
        .rounded(px(6.0))
        .border(px(1.0))
        .border_color(move || theme().input)
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
}

/// 多行文本框（表单描述用）。
fn text_area(placeholder: &'static str, sig: Signal<String>, width: f32) -> Input {
    input()
        .value(move || sig.get())
        .placeholder(placeholder)
        .on_change(move |t: &str| sig.set(t.to_string()))
        .multiline(true)
        .w(px(width))
        .min_w(px(width))
        .h(px(72.0))
        .px_2()
        .py(px(6.0))
        .rounded(px(6.0))
        .border(px(1.0))
        .border_color(move || theme().input)
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
}

/// 枚举下拉：`sig` 直接存中文 label（含「全部…」哨兵项），自绘触发框。
fn enum_select(
    sig: Signal<String>,
    items: &[&'static str],
    width: f32,
    a11y: &'static str,
) -> impl IntoElement {
    let sel_items: Vec<SelectItem> = items.iter().map(|t| SelectItem::new(*t, *t)).collect();
    select()
        .items(sel_items)
        .value(move || {
            let s: SharedString = sig.get().into();
            Some(s)
        })
        .on_change(move |next: &Option<SharedString>| {
            if let Some(next) = next {
                sig.set(next.to_string());
            }
        })
        .accessibility_label(a11y)
        .offset(px(4.0))
        .popup_class("max-h-80 rounded-lg border border-border bg-popover p-1 text-popover-foreground shadow-md")
        .item_class("rounded-md px-2 py-1.5 text-sm focus:bg-accent selected:font-medium")
        .render_item(|item: &SelectEntry| {
            view()
                .flex_row()
                .items_center()
                .px_2()
                .py(px(6.0))
                .child(text(item.title.clone()).text_size(px(13.0)))
        })
        .trigger(
            view()
                .w(px(width))
                .min_w(px(width))
                .h(px(30.0))
                .flex_row()
                .items_center()
                .justify_between()
                .px_2()
                .rounded(px(6.0))
                .border(px(1.0))
                .border_color(move || theme().input)
                .hover(|s| s.bg(move || theme().accent))
                .overflow_hidden()
                .child(text(move || sig.get()).text_size(px(13.0)).text_color(move || theme().foreground))
                .child(
                    text("▾")
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
}

/// 自绘复选框（勾选列/全选列共用）。
fn check_box(on: bool, on_press: impl Fn() + 'static) -> impl IntoElement {
    view()
        .w(px(16.0))
        .min_w(px(16.0))
        .h(px(16.0))
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .border(px(1.0))
        .border_color(move || theme().input)
        .bg(move || if on { theme().primary } else { theme().background })
        .on_press(on_press)
        .child(on.then(|| {
            text("✓")
                .text_size(px(12.0))
                .text_color(move || theme().primary_foreground)
        }))
}

/// 勾选切换。
fn toggle_id(sel: Signal<Vec<i64>>, id: i64) {
    sel.update(|v| match v.iter().position(|x| *x == id) {
        Some(i) => {
            v.remove(i);
        }
        None => v.push(id),
    });
}

/// 表格单元格：`grow` 时 flex_1+min_w(width)，否则定宽不可缩。
fn cell(value: String, width: f32, grow: bool) -> View {
    let v = view().overflow_hidden().child(
        text(value)
            .text_size(px(13.0))
            .text_color(move || theme().foreground),
    );
    if grow {
        v.flex_1().min_w(px(width))
    } else {
        v.w(px(width)).min_w(px(width)).flex_shrink(0.0)
    }
}

/// 表头单元格（与 cell 同宽规则）。
fn head_cell(label: &'static str, width: f32, grow: bool) -> View {
    let v = view().overflow_hidden().child(
        text(label)
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || theme().muted_foreground),
    );
    if grow {
        v.flex_1().min_w(px(width))
    } else {
        v.w(px(width)).min_w(px(width)).flex_shrink(0.0)
    }
}

/// 原生 alert 信息窗（替代旧页 alert()）。
fn show_alert(title: &'static str, message: String) {
    let answer = alert_dialog()
        .title(title)
        .description(message)
        .action("ok", "确定")
        .show();
    spawn(async move {
        let _ = answer.await;
    });
}

/// 确认删除（原生 alert；destructive 动作 = 确认）。
fn confirm_delete(message: String, on_yes: impl FnOnce() + 'static) {
    let answer = alert_dialog()
        .title("确认删除")
        .description(message)
        .cancel("cancel", "取消")
        .destructive("delete", "确认删除")
        .show();
    spawn(async move {
        if answer
            .await
            .is_ok_and(|r| r.action.as_deref() == Some("delete"))
        {
            on_yes();
        }
    });
}

/// 动作窗条目按钮（整行宽；danger 红字）。
fn menu_button(
    label: &'static str,
    danger: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .w(percentage(100.0))
        .px_3()
        .py(px(8.0))
        .rounded(px(6.0))
        .items_center()
        .hover(|s| s.bg(move || theme().accent))
        .active(|s| s.opacity(0.8))
        .on_press(on_press)
        .child(
            text(label)
                .text_size(px(13.5))
                .text_color(move || {
                    if danger {
                        theme().destructive
                    } else {
                        theme().card_foreground
                    }
                }),
        )
}

/// 居中卡片模态（表单/附件动作窗）：区域进出控制显隐。
fn modal(
    open: Signal<bool>,
    width: f32,
    body: impl Fn() -> Vec<AnyElement> + 'static,
) -> If {
    when(open, move || {
        nsh_dialog()
            .on_cancel(move || open.set(false))
            .flex_1()
            .items_center()
            .justify_center()
            .child(
                view()
                    .absolute()
                    .inset_0()
                    .bg(move || theme().foreground.opacity(0.35))
                    .on_press(move || open.set(false)),
            )
            .child(
                view()
                    .w(px(width))
                    .max_h(px(560.0))
                    .gap_2()
                    .p_4()
                    .rounded(px(10.0))
                    .bg(move || theme().card)
                    .text_color(move || theme().card_foreground)
                    .border(px(1.0))
                    .border_color(move || theme().border)
                    .children(body()),
            )
    })
}

// ───────────────────────────────── 页面 ─────────────────────────────────

/// 列表行（附附件缺失标记）。
#[derive(Clone)]
struct ActivityRow {
    a: AcademicActivity,
    missing: bool,
}

/// 页面信号集合。
#[derive(Clone, Copy)]
struct Ctx {
    keyword: Signal<String>,
    filter_type: Signal<String>,
    filter_status: Signal<String>,
    start_date: Signal<String>,
    end_date: Signal<String>,
    date_init: Signal<bool>,
    selected: Signal<Vec<i64>>,
    att_open: Signal<bool>,
    att_id: Signal<i64>,
    form_open: Signal<bool>,
    form_edit: Signal<i64>,
    f_name: Signal<String>,
    f_type: Signal<String>,
    f_status: Signal<String>,
    f_organizer: Signal<String>,
    f_start: Signal<String>,
    f_end: Signal<String>,
    f_location: Signal<String>,
    f_participants: Signal<String>,
    f_desc: Signal<String>,
    /// 编辑回填的现有附件路径。
    f_old_att: Signal<Option<String>>,
    /// 弹窗内新选的源文件（add/replace 用）。
    f_new_file: Signal<PathBuf>,
    /// 弹窗内是否要求删除附件。
    f_remove_att: Signal<bool>,
    f_err: Signal<String>,
}

const ALL_TYPE: &str = "全部类型";
const ALL_STATUS: &str = "全部状态";

fn type_items() -> Vec<&'static str> {
    std::iter::once(ALL_TYPE).chain(ACTIVITY_TYPES).collect()
}

fn status_items() -> Vec<&'static str> {
    std::iter::once(ALL_STATUS).chain(ACTIVITY_STATUSES).collect()
}

/// 查询全部活动（附件缺失一并核验），出错回空表。
fn load_rows() -> Vec<ActivityRow> {
    let list = state::db()
        .with(|c| activity::list_activities(c).map_err(|e| e.to_string()))
        .unwrap_or_default();
    let paths: Vec<String> = list.iter().filter_map(|a| a.attachment_path.clone()).collect();
    let exists = attachments::check_attachments_exist(&paths);
    let mut flags = exists.into_iter();
    list.into_iter()
        .map(|a| {
            let missing = a
                .attachment_path
                .as_ref()
                .map(|_| !flags.next().unwrap_or(true))
                .unwrap_or(false);
            ActivityRow { a, missing }
        })
        .collect()
}

/// 现有数据的开始日期 min/max。
fn date_bounds(rows: &[ActivityRow]) -> (Option<String>, Option<String>) {
    let mut min: Option<String> = None;
    let mut max: Option<String> = None;
    for r in rows {
        if let Some(d) = &r.a.start_date {
            if !d.is_empty() {
                if min.as_deref().is_none_or(|m| d.as_str() < m) {
                    min = Some(d.clone());
                }
                if max.as_deref().is_none_or(|m| d.as_str() > m) {
                    max = Some(d.clone());
                }
            }
        }
    }
    (min, max)
}

/// 本地筛选（对齐旧页）：类型/状态相等；关键词命中 name/description/participants/location；
/// 开始日期必须存在且落在 [start, end] 闭区间。
fn activity_matches(
    a: &AcademicActivity,
    kw: &str,
    ft: &str,
    fs: &str,
    start: &str,
    end: &str,
) -> bool {
    if ft != ALL_TYPE && a.r#type != ft {
        return false;
    }
    if fs != ALL_STATUS && a.status.as_deref().unwrap_or("") != fs {
        return false;
    }
    if !kw.is_empty() {
        let hay = format!(
            "{} {} {} {}",
            a.name,
            a.description.clone().unwrap_or_default(),
            a.participants.clone().unwrap_or_default(),
            a.location.clone().unwrap_or_default(),
        )
        .to_lowercase();
        if !hay.contains(kw) {
            return false;
        }
    }
    let Some(sd) = &a.start_date else {
        return false; // 无开始日期：旧页日期条件将其筛除
    };
    if !start.is_empty() && sd.as_str() < start {
        return false;
    }
    if !end.is_empty() && sd.as_str() > end {
        return false;
    }
    true
}

fn by_id(id: i64) -> Option<AcademicActivity> {
    state::db()
        .with(|c| activity::get_activity_by_id(c, id).map_err(|e| e.to_string()))
        .ok()
        .flatten()
}

/// 首次加载后填默认日期范围（min/max 或兜底；只填一次）。
fn init_date_bounds(ctx: Ctx, rows: &[ActivityRow]) {
    if ctx.date_init.get() {
        return;
    }
    match date_bounds(rows) {
        (Some(min), Some(max)) => {
            ctx.start_date.set(min);
            ctx.end_date.set(max);
        }
        _ => {
            ctx.start_date.set(EMPTY_RANGE_START.to_string());
            ctx.end_date.set(today_str());
        }
    }
    ctx.date_init.set(true);
}

/// 用 kind=activity 落 `activities/{活动类别}/`；old_path 非空即替换（删旧）。
fn save_activity_attachment(
    source: &Path,
    type_label: &str,
    old: Option<&Path>,
) -> Result<PathBuf, String> {
    let att_ctx = AttachmentContext {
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
        &att_ctx,
        old,
    )
    .map_err(|e| e.to_string())
}

/// 由活动行构造 ActivityInput（附件路径由调用方给最终值）。
fn input_from(a: &AcademicActivity, attachment_path: Option<String>) -> ActivityInput {
    ActivityInput {
        name: a.name.clone(),
        r#type: a.r#type.clone(),
        status: a.status.clone(),
        organizer: a.organizer.clone(),
        start_date: a.start_date.clone(),
        end_date: a.end_date.clone(),
        location: a.location.clone(),
        participants: a.participants.clone(),
        description: a.description.clone(),
        attachment_path,
    }
}

/// 附件动作窗：上传/替换。
fn upload_attachment(ctx: Ctx, id: i64) {
    ctx.att_open.set(false);
    let answer = pick_paths(OpenDialog::files().title("选择活动附件文件"));
    spawn(async move {
        let Ok(Some(files)) = answer.await else {
            return;
        };
        let Some(src) = files.into_iter().next() else {
            return;
        };
        let result = state::db().with(|c| {
            let a = activity::get_activity_by_id(c, id)
                .map_err(|e| e.to_string())?
                .ok_or("活动记录不存在")?;
            let old = a.attachment_path.clone().map(PathBuf::from);
            let new = save_activity_attachment(&src, &a.r#type, old.as_deref())?;
            activity::update_activity(
                c,
                id,
                input_from(&a, Some(new.to_string_lossy().into_owned())),
            )
            .map_err(|e| e.to_string())
        });
        match result {
            Ok(()) => state::refresh(),
            Err(e) => state::report_error(format!("更新活动附件失败: {e}")),
        }
    });
}

const MISSING_HINT: &str =
    "该活动附件文件已被删除（可能为程序外操作）。\n可通过「替换」重新上传附件，或「删除」清理此附件记录。";

/// 附件动作窗内容。
fn att_menu(ctx: Ctx) -> Vec<AnyElement> {
    let close = {
        let ctx = ctx;
        move || ctx.att_open.set(false)
    };
    let Some(a) = by_id(ctx.att_id.get()) else {
        return vec![
            text("活动记录不存在").text_size(px(13.5)).into_element(),
            menu_button("关闭", false, close).into_element(),
        ];
    };
    let id = a.id;
    let mut out: Vec<AnyElement> = vec![text("活动附件")
        .text_size(px(15.0))
        .font_weight(FontWeight::SEMIBOLD)
        .into_element()];
    match a.attachment_path.clone() {
        None => {
            out.push(
                menu_button("上传附件", false, move || upload_attachment(ctx, id)).into_element(),
            );
        }
        Some(p) => {
            out.push(
                text(p.clone())
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground)
                    .into_element(),
            );
            {
                // 查看
                let p = p.clone();
                let open = ctx.att_open;
                out.push(
                    menu_button("查看", false, move || {
                        open.set(false);
                        if !Path::new(&p).is_file() {
                            show_alert("附件缺失", MISSING_HINT.to_string());
                            return;
                        }
                        let p = p.clone();
                        spawn(async move {
                            if let Err(e) = open_path(&p).await {
                                state::report_error(format!("无法打开附件: {e}"));
                            }
                        });
                    })
                    .into_element(),
                );
            }
            {
                // 路径
                let p = p.clone();
                let open = ctx.att_open;
                out.push(
                    menu_button("路径", false, move || {
                        open.set(false);
                        if !Path::new(&p).is_file() {
                            show_alert("附件缺失", MISSING_HINT.to_string());
                            return;
                        }
                        let dir = Path::new(&p).parent().map(Path::to_path_buf);
                        let p = p.clone();
                        spawn(async move {
                            if reveal_path(&p).await.is_err() {
                                if let Some(dir) = dir {
                                    if let Err(e) = open_path(dir).await {
                                        state::report_error(format!("无法打开附件路径: {e}"));
                                    }
                                }
                            }
                        });
                    })
                    .into_element(),
                );
            }
            {
                // 下载
                let p = p.clone();
                let open = ctx.att_open;
                out.push(
                    menu_button("下载", false, move || {
                        open.set(false);
                        if !Path::new(&p).is_file() {
                            show_alert("附件缺失", MISSING_HINT.to_string());
                            return;
                        }
                        let name = Path::new(&p)
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "attachment".into());
                        let src = p.clone();
                        let answer =
                            pick_save_path(SaveDialog::new().file_name(name).title("另存附件"));
                        spawn(async move {
                            let Ok(Some(dest)) = answer.await else {
                                return;
                            };
                            match std::fs::copy(&src, &dest) {
                                Ok(_) => {
                                    show_alert("附件已保存", format!("{}", dest.to_string_lossy()))
                                }
                                Err(e) => state::report_error(format!("保存附件失败: {e}")),
                            }
                        });
                    })
                    .into_element(),
                );
            }
            out.push(
                menu_button("替换", false, move || upload_attachment(ctx, id)).into_element(),
            );
            out.push(
                view()
                    .h(px(1.0))
                    .bg(move || theme().border)
                    .into_element(),
            );
            {
                // 删除附件：删文件 + update_activity 置空
                let p = p.clone();
                let open = ctx.att_open;
                out.push(
                    menu_button("删除", true, move || {
                        open.set(false);
                        let p = p.clone();
                        confirm_delete(
                            "确定要删除该活动的附件文件吗？此操作不可恢复。".to_string(),
                            move || {
                                spawn(async move {
                                    if let Err(e) = attachments::delete_attachment(Path::new(&p)) {
                                        state::report_error(format!("删除附件失败: {e}"));
                                        return;
                                    }
                                    let r = state::db().with(|c| {
                                        let a = activity::get_activity_by_id(c, id)
                                            .map_err(|e| e.to_string())?
                                            .ok_or("活动记录不存在")?;
                                        activity::update_activity(c, id, input_from(&a, None))
                                            .map_err(|e| e.to_string())
                                    });
                                    match r {
                                        Ok(()) => state::refresh(),
                                        Err(e) => {
                                            state::report_error(format!("清除附件路径失败: {e}"))
                                        }
                                    }
                                });
                            },
                        );
                    })
                    .into_element(),
                );
            }
        }
    }
    out.push(menu_button("关闭", false, close).into_element());
    out
}

/// 打开新增表单（开始/结束日期默认今天，对齐旧对话框）。
fn open_add(ctx: Ctx) {
    ctx.f_name.set(String::new());
    ctx.f_type.set(ACTIVITY_TYPES[0].to_string());
    ctx.f_status.set(ACTIVITY_STATUSES[0].to_string());
    ctx.f_organizer.set(String::new());
    ctx.f_start.set(today_str());
    ctx.f_end.set(today_str());
    ctx.f_location.set(String::new());
    ctx.f_participants.set(String::new());
    ctx.f_desc.set(String::new());
    ctx.f_old_att.set(None);
    ctx.f_new_file.set(PathBuf::new());
    ctx.f_remove_att.set(false);
    ctx.f_err.set(String::new());
    ctx.form_edit.set(0);
    ctx.form_open.set(true);
}

/// 打开编辑表单。
fn open_edit(ctx: Ctx) {
    let sel = ctx.selected.get();
    if sel.len() != 1 {
        state::report_error("请选中一行活动进行编辑");
        return;
    }
    let Some(a) = by_id(sel[0]) else {
        state::report_error("未找到该活动记录，可能已被删除。");
        return;
    };
    ctx.f_name.set(a.name.clone());
    ctx.f_type.set(a.r#type.clone());
    ctx.f_status
        .set(a.status.clone().unwrap_or_else(|| ACTIVITY_STATUSES[0].to_string()));
    ctx.f_organizer.set(a.organizer.clone().unwrap_or_default());
    ctx.f_start.set(a.start_date.clone().unwrap_or_default());
    ctx.f_end.set(a.end_date.clone().unwrap_or_default());
    ctx.f_location.set(a.location.clone().unwrap_or_default());
    ctx.f_participants.set(a.participants.clone().unwrap_or_default());
    ctx.f_desc.set(a.description.clone().unwrap_or_default());
    ctx.f_old_att.set(a.attachment_path.clone());
    ctx.f_new_file.set(PathBuf::new());
    ctx.f_remove_att.set(false);
    ctx.f_err.set(String::new());
    ctx.form_edit.set(a.id);
    ctx.form_open.set(true);
}

/// 表单提交：先按附件状态处理文件（add/delete/none），再入库。
fn submit_form(ctx: Ctx) {
    let name = ctx.f_name.get().trim().to_string();
    if name.is_empty() {
        ctx.f_err.set("活动名称不能为空".into());
        return;
    }
    let type_label = ctx.f_type.get();
    let old = ctx.f_old_att.get();
    let new_file = ctx.f_new_file.get();
    let remove = ctx.f_remove_att.get();

    // 计算最终附件路径（add/replace 需先落文件）
    let final_path: Result<Option<String>, String> = (|| {
        if remove {
            if let Some(p) = &old {
                attachments::delete_attachment(Path::new(p)).map_err(|e| e.to_string())?;
            }
            Ok(None)
        } else if !new_file.as_os_str().is_empty() {
            let new = save_activity_attachment(
                &new_file,
                &type_label,
                old.as_deref().map(Path::new),
            )?;
            Ok(Some(new.to_string_lossy().into_owned()))
        } else {
            Ok(old.clone()) // none：编辑保留原路径；新增本就为 None
        }
    })();
    let attachment_path = match final_path {
        Ok(p) => p,
        Err(e) => {
            ctx.f_err.set(e.clone());
            state::report_error(format!("处理活动附件失败: {e}"));
            return;
        }
    };

    let input = ActivityInput {
        name,
        r#type: type_label,
        status: Some(ctx.f_status.get()),
        organizer: to_opt(&ctx.f_organizer.get()),
        start_date: to_opt(&ctx.f_start.get()),
        end_date: to_opt(&ctx.f_end.get()),
        location: to_opt(&ctx.f_location.get()),
        participants: to_opt(&ctx.f_participants.get()),
        description: to_opt(&ctx.f_desc.get()),
        attachment_path,
    };
    let edit = ctx.form_edit.get();
    let result = state::db().with(|c| {
        if edit > 0 {
            activity::update_activity(c, edit, input).map_err(|e| e.to_string())
        } else {
            activity::add_activity(c, input).map(|_| ()).map_err(|e| e.to_string())
        }
    });
    match result {
        Ok(()) => {
            ctx.form_open.set(false);
            ctx.selected.set(Vec::new());
            state::refresh();
        }
        Err(e) => {
            ctx.f_err.set(e.clone());
            state::report_error(e);
        }
    }
}

/// 批量删除（core 返回附件路径 → 提交后清盘，对齐 src-tauri delete_activities）。
fn delete_selected(ctx: Ctx) {
    let ids = ctx.selected.get();
    if ids.is_empty() {
        state::report_error("请先勾选要删除的活动行");
        return;
    }
    let n = ids.len();
    confirm_delete(
        format!("确定要删除选中的 {n} 条活动记录吗？相关附件也将被删除（如果存在）。此操作不可恢复。"),
        move || {
            spawn(async move {
                let r = state::db()
                    .with(|c| activity::delete_activities(c, &ids).map_err(|e| e.to_string()));
                match r {
                    Ok(paths) => {
                        for p in paths.into_iter().flatten() {
                            let _ = attachments::delete_attachment(Path::new(&p));
                        }
                        ctx.selected.set(Vec::new());
                        state::refresh();
                    }
                    Err(e) => state::report_error(format!("删除活动失败: {e}")),
                }
            });
        },
    );
}

/// 导出信息（Excel，9 列不含附件）。
fn export_excel(ctx: Ctx) {
    let _ = ctx;
    let name = format!("活动信息_{}.xlsx", export_ts());
    let answer = pick_save_path(
        SaveDialog::new()
            .file_name(name)
            .filter(FileFilter::new("Excel", ["xlsx"]))
            .title("导出活动信息"),
    );
    spawn(async move {
        let Ok(Some(path)) = answer.await else {
            return;
        };
        let list: Vec<AcademicActivity> = match state::db()
            .with(|c| activity::list_activities(c).map_err(|e| e.to_string()))
        {
            Ok(list) => list,
            Err(e) => {
                state::report_error(format!("查询活动失败: {e}"));
                return;
            }
        };
        match excel::export_activities_to_xlsx(&path, &list) {
            Ok(()) => show_alert("导出成功", path.to_string_lossy().into_owned()),
            Err(e) => state::report_error(format!("导出失败: {e}")),
        }
    });
}

/// 附件列按钮（缺失红字提示）。
fn attach_cell(row: &ActivityRow, ctx: Ctx) -> View {
    let id = row.a.id;
    let has = row.a.attachment_path.is_some();
    let missing = row.missing;
    let label = if !has {
        "上传附件"
    } else if missing {
        "附件缺失"
    } else {
        "附件 ▾"
    };
    view()
        .w(px(96.0))
        .flex_shrink(0.0)
        .items_center()
        .child(
            button()
                .px_2()
                .py(px(4.0))
                .rounded(px(6.0))
                .border(px(1.0))
                .border_color(move || theme().input)
                .active(|s| s.opacity(0.8))
                .on_press(move || {
                    let ctx = ctx;
                    ctx.att_id.set(id);
                    ctx.att_open.set(true);
                })
                .child(
                    text(label)
                        .text_size(px(12.5))
                        .text_color(move || {
                            if missing {
                                theme().destructive
                            } else if has {
                                theme().primary
                            } else {
                                theme().muted_foreground
                            }
                        }),
                ),
        )
}

/// 表单「活动附件」行：新增=选择按钮；编辑=显示当前 + 替换/清除。
fn att_row(ctx: Ctx) -> impl IntoElement {
    view().flex_row().items_center().gap_3().child(dynamic(move || {
        let remove = ctx.f_remove_att.get();
        let new = ctx.f_new_file.get();
        let old = ctx.f_old_att.get();
        let new_name = Path::new(&new)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut out: Vec<AnyElement> = Vec::new();
        // 显示：新选优先，其次当前（未标记删除）
        let shown = if !new_name.is_empty() {
            format!("已选: {new_name}")
        } else if remove || old.is_none() {
            "无附件".to_string()
        } else {
            format!(
                "当前: {}",
                Path::new(old.as_deref().unwrap())
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            )
        };
        out.push(
            text(shown)
                .text_size(px(12.5))
                .text_color(move || theme().muted_foreground)
                .into_element(),
        );
        // 选择/替换
        out.push(
            ui::ghost_button(
                if old.is_some() && new_name.is_empty() {
                    "替换"
                } else {
                    "选择文件"
                },
                move || {
                    let ctx = ctx;
                    let answer = pick_paths(OpenDialog::files().title("选择活动附件文件"));
                    spawn(async move {
                        if let Ok(Some(files)) = answer.await {
                            if let Some(f) = files.into_iter().next() {
                                ctx.f_new_file.set(f);
                                ctx.f_remove_att.set(false);
                            }
                        }
                    });
                },
            )
            .into_element(),
        );
        // 清除（有当前附件且未标记删除时）
        if old.is_some() && !remove {
            out.push(
                ui::ghost_button("清除附件", move || {
                    let ctx = ctx;
                    ctx.f_new_file.set(PathBuf::new());
                    ctx.f_remove_att.set(true);
                })
                .into_element(),
            );
        }
        out
    }))
}

/// 表单弹窗内容。
fn form_body(ctx: Ctx) -> Vec<AnyElement> {
    vec![
        dynamic(move || {
            let title = if ctx.form_edit.get() > 0 {
                "编辑活动信息"
            } else {
                "新增活动信息"
            };
            vec![text(title)
                .text_size(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .into_element()]
        }),
        dynamic(move || match ctx.f_err.get() {
            e if !e.is_empty() => vec![text(e)
                .text_size(px(12.5))
                .text_color(move || theme().destructive)
                .into_element()],
            _ => vec![],
        }),
        ui::form_row(
            "活动名称 *",
            text_box("请输入活动名称，必填", ctx.f_name, 460.0),
        )
        .into_element(),
        view()
            .flex_row()
            .gap_3()
            .child(
                ui::form_row(
                    "活动类型",
                    enum_select(ctx.f_type, &type_items(), 200.0, "活动类型"),
                ),
            )
            .child(
                ui::form_row(
                    "活动状态",
                    enum_select(ctx.f_status, &status_items(), 200.0, "活动状态"),
                ),
            )
            .into_element(),
        ui::form_row("主办方", text_box("请输入主办方", ctx.f_organizer, 460.0)).into_element(),
        view()
            .flex_row()
            .gap_3()
            .child(ui::form_row("开始日期", text_box("YYYY-MM-DD", ctx.f_start, 200.0)))
            .child(ui::form_row("结束日期", text_box("YYYY-MM-DD", ctx.f_end, 200.0)))
            .into_element(),
        ui::form_row("活动地点", text_box("请输入活动地点", ctx.f_location, 460.0)).into_element(),
        ui::form_row(
            "参与人员",
            text_box("请输入参与人员", ctx.f_participants, 460.0),
        )
        .into_element(),
        ui::form_row("活动描述", text_area("请输入活动描述", ctx.f_desc, 460.0)).into_element(),
        ui::form_row("活动附件", att_row(ctx)).into_element(),
        view()
            .flex_row()
            .justify_end()
            .gap_2()
            .child(ui::ghost_button("取消", move || ctx.form_open.set(false)))
            .child(ui::primary_button("保存", move || submit_form(ctx)))
            .into_element(),
    ]
}

/// 表格主体。
fn table_body(ctx: Ctx) -> AnyElement {
    dynamic(move || {
        state::touch();
        let kw = ctx.keyword.get().trim().to_lowercase();
        let ft = ctx.filter_type.get();
        let fs = ctx.filter_status.get();
        // 默认日期范围：首帧填一次；过滤用当前输入值（同一份数据只查一次）
        let all = load_rows();
        init_date_bounds(ctx, &all);
        let start = ctx.start_date.get();
        let end = ctx.end_date.get();
        let sel = ctx.selected.get();
        let rows: Vec<ActivityRow> = all
            .into_iter()
            .filter(|r| activity_matches(&r.a, &kw, &ft, &fs, start.trim(), end.trim()))
            .collect();
        let count = rows.len();
        let all_ids: Vec<i64> = rows.iter().map(|r| r.a.id).collect();
        let all_on = !all_ids.is_empty() && all_ids.iter().all(|id| sel.contains(id));
        let mut out: Vec<AnyElement> = vec![
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .px_2()
                .py(px(8.0))
                .border_b(px(1.0))
                .border_color(move || theme().border)
                .bg(move || theme().muted)
                .child(check_box(all_on, {
                    let s = ctx.selected;
                    let ids = all_ids.clone();
                    move || s.set(if all_on { Vec::new() } else { ids.clone() })
                }))
                .child(head_cell("活动名称", 180.0, true))
                .child(head_cell("类型", 80.0, false))
                .child(head_cell("状态", 80.0, false))
                .child(head_cell("主办方", 140.0, false))
                .child(head_cell("开始日期", 110.0, false))
                .child(head_cell("结束日期", 110.0, false))
                .child(head_cell("活动地点", 130.0, false))
                .child(head_cell("参与人员", 160.0, true))
                .child(head_cell("活动附件", 96.0, false))
                .into_element(),
        ];
        if rows.is_empty() {
            out.push(
                view()
                    .items_center()
                    .justify_center()
                    .py(px(48.0))
                    .child(
                        text("暂无活动记录")
                            .text_size(px(14.0))
                            .text_color(move || theme().muted_foreground),
                    )
                    .into_element(),
            );
        }
        for row in rows {
            let a = row.a.clone();
            let id = a.id;
            let checked = sel.contains(&id);
            let sel_sig = ctx.selected;
            out.push(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(px(7.0))
                    .border_b(px(1.0))
                    .border_color(move || theme().border)
                    .hover(|s| s.bg(move || theme().accent))
                    .child(check_box(checked, move || toggle_id(sel_sig, id)))
                    .child(cell(a.name.clone(), 180.0, true))
                    .child(cell(a.r#type.clone(), 80.0, false))
                    .child(cell(a.status.clone().unwrap_or_default(), 80.0, false))
                    .child(cell(a.organizer.clone().unwrap_or_default(), 140.0, false))
                    .child(cell(a.start_date.clone().unwrap_or_default(), 110.0, false))
                    .child(cell(a.end_date.clone().unwrap_or_default(), 110.0, false))
                    .child(cell(a.location.clone().unwrap_or_default(), 130.0, false))
                    .child(cell(a.participants.clone().unwrap_or_default(), 160.0, true))
                    .child(attach_cell(&row, ctx))
                    .into_element(),
            );
        }
        out.push(
            text(format!("共 {count} 条"))
                .text_size(px(12.5))
                .text_color(move || theme().muted_foreground)
                .into_element(),
        );
        out
    })
}

#[component]
pub fn Page() -> impl IntoElement {
    let ctx = Ctx {
        keyword: signal(String::new()),
        filter_type: signal(ALL_TYPE.to_string()),
        filter_status: signal(ALL_STATUS.to_string()),
        start_date: signal(String::new()),
        end_date: signal(String::new()),
        date_init: signal(false),
        selected: signal(Vec::new()),
        att_open: signal(false),
        att_id: signal(0_i64),
        form_open: signal(false),
        form_edit: signal(0_i64),
        f_name: signal(String::new()),
        f_type: signal(ACTIVITY_TYPES[0].to_string()),
        f_status: signal(ACTIVITY_STATUSES[0].to_string()),
        f_organizer: signal(String::new()),
        f_start: signal(String::new()),
        f_end: signal(String::new()),
        f_location: signal(String::new()),
        f_participants: signal(String::new()),
        f_desc: signal(String::new()),
        f_old_att: signal(None),
        f_new_file: signal(PathBuf::new()),
        f_remove_att: signal(false),
        f_err: signal(String::new()),
    };

    let reset_ctx = ctx;
    let bounds_ctx = ctx;
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text("活动管理")
                        .text_size(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(view().flex_1())
                .child(ui::primary_button("添加活动", move || open_add(ctx)))
                .child(ui::ghost_button("编辑活动", move || open_edit(ctx)))
                .child(ui::danger_button("删除活动", move || delete_selected(ctx)))
                .child(ui::ghost_button("导出信息", move || export_excel(ctx)))
                .child(ui::ghost_button("刷新", || state::refresh())),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text("关键词:")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(text_box("按名称/描述/参与人员/地点搜索", ctx.keyword, 220.0))
                .child(
                    text("类型:")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(enum_select(
                    ctx.filter_type,
                    &type_items(),
                    120.0,
                    "活动类型筛选",
                ))
                .child(
                    text("状态:")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(enum_select(
                    ctx.filter_status,
                    &status_items(),
                    120.0,
                    "活动状态筛选",
                ))
                .child(
                    text("活动日期:")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(text_box("YYYY-MM-DD", ctx.start_date, 110.0))
                .child(text("至").text_size(px(13.0)))
                .child(text_box("YYYY-MM-DD", ctx.end_date, 110.0))
                .child(ui::ghost_button("重置筛选", move || {
                    reset_ctx.keyword.set(String::new());
                    reset_ctx.filter_type.set(ALL_TYPE.to_string());
                    reset_ctx.filter_status.set(ALL_STATUS.to_string());
                    let rows = load_rows();
                    match date_bounds(&rows) {
                        (Some(min), Some(max)) => {
                            bounds_ctx.start_date.set(min);
                            bounds_ctx.end_date.set(max);
                        }
                        _ => {
                            bounds_ctx.start_date.set(EMPTY_RANGE_START.to_string());
                            bounds_ctx.end_date.set(today_str());
                        }
                    }
                    bounds_ctx.date_init.set(true);
                })),
        )
        .child(
            ui::card()
                .flex_1()
                .min_h(px(0.0))
                .overflow_hidden()
                .child(scroll().flex_1().min_h(px(0.0)).child(table_body(ctx))),
        )
        .child(modal(ctx.att_open, 300.0, move || att_menu(ctx)))
        .child(modal(ctx.form_open, 520.0, move || form_body(ctx)))
}
