//! 项目成果页（Native Shell 重构）。
//!
//! 列（对齐旧页 src/pages/ProjectOutcomePage.tsx）：勾选 / 成果名称 / 类型 /
//! 状态 / 作者·完成人 / 投稿·申请日期 / 发表·授权日期 / 期刊·授权单位 /
//! 描述 / 成果附件。
//! 筛选：项目下拉（全部成果/单项目）+ 关键词（名称/作者/期刊/描述 contains）
//! + 类型/状态下拉 + 发表·授权日期范围（文本 YYYY-MM-DD；初值=数据日期
//! min/max，空数据兜底 2020-01-01～今天，对齐 src/dateDefaults.ts；无日期行不参与过滤）。
//! 工具栏：添加 / 编辑（选中一行）/ 批量删除（alert_dialog 确认，删库后清盘）/
//! 导出信息（Excel）/ 刷新。附件动作窗：查看 / 路径 / 下载 / 替换 / 删除
//! （无附件时=上传），经 update_outcome_attachment_path 写库。
//!
//! 共享小 helper 内联在本文件（同构三页各自内联一份，禁建共享文件）。

use std::path::{Path, PathBuf};

use chrono::Local;
use nsh_base::{alert_dialog, button, dialog as nsh_dialog, input, select, theme, SelectEntry, SelectItem};
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;

use research_toolset_core::attachments::{self, AttachmentContext, AttachmentKind};
use research_toolset_core::excel;
use research_toolset_core::models::ProjectOutcome;
use research_toolset_core::services::outcome::{
    self, OutcomeInput, OUTCOME_STATUSES, OUTCOME_TYPES,
};
use research_toolset_core::services::project;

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

/// 日期字段展示（原样 YYYY-MM-DD）。
#[allow(dead_code)]
fn plain(s: Option<&String>) -> String {
    s.cloned().unwrap_or_default()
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
struct OutcomeRow {
    o: ProjectOutcome,
    missing: bool,
}

/// 页面信号集合。
#[derive(Clone, Copy)]
struct Ctx {
    /// 项目下拉：0 = 全部成果。
    project_choice: Signal<i64>,
    project_items: Signal<Vec<(i64, String)>>,
    keyword: Signal<String>,
    filter_type: Signal<String>,
    filter_status: Signal<String>,
    /// 发表/授权日期范围（YYYY-MM-DD，空 = 不限）。
    start_date: Signal<String>,
    end_date: Signal<String>,
    /// 默认日期范围只初始化一次（对齐旧页 boundsInitRef）。
    date_init: Signal<bool>,
    selected: Signal<Vec<i64>>,
    att_open: Signal<bool>,
    att_id: Signal<i64>,
    form_open: Signal<bool>,
    form_edit: Signal<i64>,
    f_name: Signal<String>,
    f_type: Signal<String>,
    f_status: Signal<String>,
    f_authors: Signal<String>,
    f_submit: Signal<String>,
    f_publish: Signal<String>,
    f_journal: Signal<String>,
    f_desc: Signal<String>,
    f_err: Signal<String>,
}

const ALL_TYPE: &str = "全部类型";
const ALL_STATUS: &str = "全部状态";

fn type_items() -> Vec<&'static str> {
    std::iter::once(ALL_TYPE).chain(OUTCOME_TYPES).collect()
}

fn status_items() -> Vec<&'static str> {
    std::iter::once(ALL_STATUS).chain(OUTCOME_STATUSES).collect()
}

/// 查询当前列表（附件缺失一并核验），出错回空表。
fn load_rows(choice: i64) -> Vec<OutcomeRow> {
    let list = state::db()
        .with(|c| {
            let r = match choice {
                pid if pid > 0 => outcome::list_outcomes_by_project(c, pid),
                _ => outcome::list_all_outcomes(c),
            };
            r.map_err(|e| e.to_string())
        })
        .unwrap_or_default();
    let paths: Vec<String> = list.iter().filter_map(|o| o.attachment_path.clone()).collect();
    let exists = attachments::check_attachments_exist(&paths);
    let mut flags = exists.into_iter();
    list.into_iter()
        .map(|o| {
            let missing = o
                .attachment_path
                .as_ref()
                .map(|_| !flags.next().unwrap_or(true))
                .unwrap_or(false);
            OutcomeRow { o, missing }
        })
        .collect()
}

/// 现有数据的发表/授权日期 min/max（默认范围用）。
fn date_bounds(rows: &[OutcomeRow]) -> (Option<String>, Option<String>) {
    let mut min: Option<String> = None;
    let mut max: Option<String> = None;
    for r in rows {
        if let Some(d) = &r.o.publish_date {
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

/// 本地筛选（对齐旧页）：类型/状态相等；关键词命中 name/authors/journal/description；
/// 有发表/授权日期才参与日期区间过滤。
fn outcome_matches(o: &ProjectOutcome, kw: &str, ft: &str, fs: &str, start: &str, end: &str) -> bool {
    if ft != ALL_TYPE && o.r#type != ft {
        return false;
    }
    if fs != ALL_STATUS && o.status.as_deref().unwrap_or("") != fs {
        return false;
    }
    if !kw.is_empty() {
        let hay = format!(
            "{} {} {} {}",
            o.name,
            o.authors.clone().unwrap_or_default(),
            o.journal.clone().unwrap_or_default(),
            o.description.clone().unwrap_or_default()
        )
        .to_lowercase();
        if !hay.contains(kw) {
            return false;
        }
    }
    if let Some(pd) = &o.publish_date {
        if !start.is_empty() && pd.as_str() < start {
            return false;
        }
        if !end.is_empty() && pd.as_str() > end {
            return false;
        }
    }
    true
}

fn by_id(id: i64) -> Option<ProjectOutcome> {
    state::db()
        .with(|c| outcome::get_outcome_by_id(c, id).map_err(|e| e.to_string()))
        .ok()
        .flatten()
}

fn project_code(pid: i64) -> Option<String> {
    state::db()
        .with(|c| project::list_projects(c).map_err(|e| e.to_string()))
        .ok()
        .and_then(|ps| {
            ps.into_iter()
                .find(|p| p.id == pid)
                .and_then(|p| p.financial_code)
        })
}

/// 首次加载后填默认日期范围（min/max 或兜底；只填一次，对齐旧页行为）。
fn init_date_bounds(ctx: Ctx, rows: &[OutcomeRow]) {
    if ctx.date_init.get() {
        return;
    }
    let (min, max) = date_bounds(rows);
    match (min, max) {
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

/// 上传/替换附件（成果附件目录 outcomes/{财务编号}/{类型}/）。
fn upload_attachment(ctx: Ctx, id: i64) {
    ctx.att_open.set(false);
    let answer = pick_paths(OpenDialog::files().title("选择成果文件"));
    spawn(async move {
        let Ok(Some(files)) = answer.await else {
            return;
        };
        let Some(src) = files.into_iter().next() else {
            return;
        };
        let result = state::db().with(|c| {
            let o = outcome::get_outcome_by_id(c, id)
                .map_err(|e| e.to_string())?
                .ok_or("成果记录不存在")?;
            let code = project::list_projects(c)
                .ok()
                .and_then(|ps| {
                    ps.into_iter()
                        .find(|p| p.id == o.project_id)
                        .and_then(|p| p.financial_code)
                });
            let att_ctx = AttachmentContext {
                financial_code: code,
                category: Some(o.r#type.clone()),
                amount: None,
                date: None,
                base_folder: Some("outcomes".into()),
            };
            let old = o.attachment_path.clone().map(PathBuf::from);
            let new = attachments::save_attachment(
                state::db().root_dir(),
                AttachmentKind::Default,
                &src,
                &att_ctx,
                old.as_deref(),
            )
            .map_err(|e| e.to_string())?;
            outcome::update_outcome_attachment_path(
                c,
                id,
                Some(new.to_string_lossy().into_owned()),
            )
            .map_err(|e| e.to_string())
        });
        match result {
            Ok(()) => state::refresh(),
            Err(e) => state::report_error(format!("更新成果附件失败: {e}")),
        }
    });
}

const MISSING_HINT: &str =
    "该成果附件文件已被删除（可能为程序外操作）。\n可通过「替换」重新上传附件，或「删除」清理此附件记录。";

/// 附件动作窗内容。
fn att_menu(ctx: Ctx) -> Vec<AnyElement> {
    let close = {
        let ctx = ctx;
        move || ctx.att_open.set(false)
    };
    let Some(o) = by_id(ctx.att_id.get()) else {
        return vec![
            text("成果记录不存在").text_size(px(13.5)).into_element(),
            menu_button("关闭", false, close).into_element(),
        ];
    };
    let id = o.id;
    let mut out: Vec<AnyElement> = vec![text("成果附件")
        .text_size(px(15.0))
        .font_weight(FontWeight::SEMIBOLD)
        .into_element()];
    match o.attachment_path.clone() {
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
                                Ok(_) => show_alert(
                                    "附件已保存",
                                    format!("{}", dest.to_string_lossy()),
                                ),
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
                // 删除附件
                let p = p.clone();
                let open = ctx.att_open;
                out.push(
                    menu_button("删除", true, move || {
                        open.set(false);
                        let p = p.clone();
                        confirm_delete(
                            "确定要删除该成果的附件文件吗？此操作不可恢复。".to_string(),
                            move || {
                                spawn(async move {
                                    if let Err(e) = attachments::delete_attachment(Path::new(&p)) {
                                        state::report_error(format!("删除附件失败: {e}"));
                                        return;
                                    }
                                    let r = state::db().with(|c| {
                                        outcome::update_outcome_attachment_path(c, id, None)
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

/// 打开新增表单（投稿/发表日期默认今天，对齐旧对话框）。
fn open_add(ctx: Ctx) {
    if ctx.project_choice.get() == 0 {
        state::report_error("请先选择一个项目，再添加成果");
        return;
    }
    ctx.f_name.set(String::new());
    ctx.f_type.set(OUTCOME_TYPES[0].to_string());
    ctx.f_status.set(OUTCOME_STATUSES[0].to_string());
    ctx.f_authors.set(String::new());
    ctx.f_submit.set(today_str());
    ctx.f_publish.set(today_str());
    ctx.f_journal.set(String::new());
    ctx.f_desc.set(String::new());
    ctx.f_err.set(String::new());
    ctx.form_edit.set(0);
    ctx.form_open.set(true);
}

/// 打开编辑表单。
fn open_edit(ctx: Ctx) {
    if ctx.project_choice.get() == 0 {
        state::report_error("请先选择一个项目，再编辑成果");
        return;
    }
    let sel = ctx.selected.get();
    if sel.len() != 1 {
        state::report_error("请选中一行成果进行编辑");
        return;
    }
    let Some(o) = by_id(sel[0]) else {
        state::report_error("未找到该成果记录，可能已被删除。");
        return;
    };
    ctx.f_name.set(o.name.clone());
    ctx.f_type.set(o.r#type.clone());
    ctx.f_status.set(
        o.status
            .clone()
            .unwrap_or_else(|| OUTCOME_STATUSES[0].to_string()),
    );
    ctx.f_authors.set(o.authors.clone().unwrap_or_default());
    ctx.f_submit.set(o.submit_date.clone().unwrap_or_default());
    ctx.f_publish.set(o.publish_date.clone().unwrap_or_default());
    ctx.f_journal.set(o.journal.clone().unwrap_or_default());
    ctx.f_desc.set(o.description.clone().unwrap_or_default());
    ctx.f_err.set(String::new());
    ctx.form_edit.set(o.id);
    ctx.form_open.set(true);
}

/// 表单提交（新增/编辑均不动附件路径——附件走列表按钮单独管理）。
fn submit_form(ctx: Ctx) {
    let name = ctx.f_name.get().trim().to_string();
    if name.is_empty() {
        ctx.f_err.set("成果名称不能为空".into());
        return;
    }
    let pid = ctx.project_choice.get();
    if pid == 0 {
        ctx.f_err.set("请先选择一个项目".into());
        return;
    }
    let input = OutcomeInput {
        project_id: pid,
        name,
        r#type: ctx.f_type.get(),
        status: Some(ctx.f_status.get()),
        authors: to_opt(&ctx.f_authors.get()),
        submit_date: to_opt(&ctx.f_submit.get()),
        publish_date: to_opt(&ctx.f_publish.get()),
        journal: to_opt(&ctx.f_journal.get()),
        description: to_opt(&ctx.f_desc.get()),
        attachment_path: None,
    };
    let edit = ctx.form_edit.get();
    let result = state::db().with(|c| {
        if edit > 0 {
            outcome::update_outcome(c, edit, input).map_err(|e| e.to_string())
        } else {
            outcome::add_outcome(c, input).map(|_| ()).map_err(|e| e.to_string())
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

/// 批量删除（core 返回附件路径 → 提交后清盘，对齐 src-tauri delete_outcomes）。
fn delete_selected(ctx: Ctx) {
    if ctx.project_choice.get() == 0 {
        state::report_error("请先选择一个项目，再删除成果");
        return;
    }
    let ids = ctx.selected.get();
    if ids.is_empty() {
        state::report_error("请先勾选要删除的成果行");
        return;
    }
    let n = ids.len();
    confirm_delete(
        format!("确定要删除选中的 {n} 条成果记录吗？相关附件也将被删除（如果存在）。此操作不可恢复。"),
        move || {
            spawn(async move {
                let r =
                    state::db().with(|c| outcome::delete_outcomes(c, &ids).map_err(|e| e.to_string()));
                match r {
                    Ok(paths) => {
                        for p in paths.into_iter().flatten() {
                            let _ = attachments::delete_attachment(Path::new(&p));
                        }
                        ctx.selected.set(Vec::new());
                        state::refresh();
                    }
                    Err(e) => state::report_error(format!("删除成果失败: {e}")),
                }
            });
        },
    );
}

/// 导出信息（Excel）。
fn export_excel(ctx: Ctx) {
    let pid = ctx.project_choice.get();
    let code = match pid {
        p if p > 0 => project_code(p)
            .filter(|c| !c.trim().is_empty())
            .unwrap_or_else(|| "项目".into()),
        _ => "全部".into(),
    };
    let name = format!("成果信息_{code}_{}.xlsx", export_ts());
    let answer = pick_save_path(
        SaveDialog::new()
            .file_name(name)
            .filter(FileFilter::new("Excel", ["xlsx"]))
            .title("导出成果信息"),
    );
    spawn(async move {
        let Ok(Some(path)) = answer.await else {
            return;
        };
        let list: Vec<ProjectOutcome> = match state::db().with(|c| {
            let r = match pid {
                p if p > 0 => outcome::list_outcomes_by_project(c, p),
                _ => outcome::list_all_outcomes(c),
            };
            r.map_err(|e| e.to_string())
        }) {
            Ok(list) => list,
            Err(e) => {
                state::report_error(format!("查询成果失败: {e}"));
                return;
            }
        };
        match excel::export_outcomes_to_xlsx(&path, &list) {
            Ok(()) => show_alert("导出成功", path.to_string_lossy().into_owned()),
            Err(e) => state::report_error(format!("导出失败: {e}")),
        }
    });
}

/// 附件列按钮（缺失红字提示）。
fn attach_cell(row: &OutcomeRow, ctx: Ctx) -> View {
    let id = row.o.id;
    let has = row.o.attachment_path.is_some();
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

/// 项目下拉（动态条目）。
fn project_select(ctx: Ctx) -> AnyElement {
    dynamic(move || {
        let items = ctx.project_items.get();
        let mut sel_items = vec![SelectItem::new("0", "全部成果")];
        sel_items.extend(
            items
                .iter()
                .map(|(id, title)| SelectItem::new(id.to_string(), title.clone())),
        );
        let current = ctx.project_choice.get();
        let label = if current == 0 {
            "全部成果".to_string()
        } else {
            items
                .iter()
                .find(|(id, _)| *id == current)
                .map(|(_, t)| t.clone())
                .unwrap_or_else(|| "全部成果".to_string())
        };
        select()
            .items(sel_items)
            .value(move || {
                let s: SharedString = ctx.project_choice.get().to_string().into();
                Some(s)
            })
            .on_change(move |next: &Option<SharedString>| {
                let id = next
                    .as_deref()
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0);
                ctx.project_choice.set(id);
                ctx.selected.set(Vec::new());
            })
            .accessibility_label("项目筛选")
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
                    .w(px(300.0))
                    .min_w(px(300.0))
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
                    .child(text(label).text_size(px(13.0)).text_color(move || theme().foreground))
                    .child(
                        text("▾")
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .into_element()
    })
}

/// 表单弹窗内容。
fn form_body(ctx: Ctx) -> Vec<AnyElement> {
    vec![
        dynamic(move || {
            let title = if ctx.form_edit.get() > 0 {
                "编辑成果信息"
            } else {
                "新增成果信息"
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
            "成果名称 *",
            text_box("请输入成果名称，必填", ctx.f_name, 460.0),
        )
        .into_element(),
        view()
            .flex_row()
            .gap_3()
            .child(
                ui::form_row(
                    "成果类型",
                    enum_select(ctx.f_type, &type_items(), 200.0, "成果类型"),
                ),
            )
            .child(
                ui::form_row(
                    "成果状态",
                    enum_select(ctx.f_status, &status_items(), 200.0, "成果状态"),
                ),
            )
            .into_element(),
        ui::form_row("作者/完成人", text_box("请输入作者/完成人", ctx.f_authors, 460.0))
            .into_element(),
        view()
            .flex_row()
            .gap_3()
            .child(
                ui::form_row(
                    "投稿/申请日期",
                    text_box("YYYY-MM-DD", ctx.f_submit, 200.0),
                ),
            )
            .child(
                ui::form_row(
                    "发表/授权日期",
                    text_box("YYYY-MM-DD", ctx.f_publish, 200.0),
                ),
            )
            .into_element(),
        ui::form_row("期刊/授权单位", text_box("请输入期刊/授权单位", ctx.f_journal, 460.0))
            .into_element(),
        ui::form_row("成果描述", text_area("请输入成果描述", ctx.f_desc, 460.0)).into_element(),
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
        let choice = ctx.project_choice.get();
        let kw = ctx.keyword.get().trim().to_lowercase();
        let ft = ctx.filter_type.get();
        let fs = ctx.filter_status.get();
        // 默认日期范围：首帧填一次；过滤用当前输入值（同一份数据只查一次）
        let all = load_rows(choice);
        init_date_bounds(ctx, &all);
        let start = ctx.start_date.get();
        let end = ctx.end_date.get();
        let sel = ctx.selected.get();
        let rows: Vec<OutcomeRow> = all
            .into_iter()
            .filter(|r| {
                outcome_matches(&r.o, &kw, &ft, &fs, start.trim(), end.trim())
            })
            .collect();
        let count = rows.len();
        let all_ids: Vec<i64> = rows.iter().map(|r| r.o.id).collect();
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
                .child(head_cell("成果名称", 180.0, true))
                .child(head_cell("类型", 80.0, false))
                .child(head_cell("状态", 100.0, false))
                .child(head_cell("作者/完成人", 140.0, false))
                .child(head_cell("投稿/申请日期", 110.0, false))
                .child(head_cell("发表/授权日期", 110.0, false))
                .child(head_cell("期刊/授权单位", 130.0, false))
                .child(head_cell("描述", 220.0, true))
                .child(head_cell("成果附件", 96.0, false))
                .into_element(),
        ];
        if rows.is_empty() {
            out.push(
                view()
                    .items_center()
                    .justify_center()
                    .py(px(48.0))
                    .child(
                        text("暂无成果记录")
                            .text_size(px(14.0))
                            .text_color(move || theme().muted_foreground),
                    )
                    .into_element(),
            );
        }
        for row in rows {
            let o = row.o.clone();
            let id = o.id;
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
                    .child(cell(o.name.clone(), 180.0, true))
                    .child(cell(o.r#type.clone(), 80.0, false))
                    .child(cell(o.status.clone().unwrap_or_default(), 100.0, false))
                    .child(cell(o.authors.clone().unwrap_or_default(), 140.0, false))
                    .child(cell(o.submit_date.clone().unwrap_or_default(), 110.0, false))
                    .child(cell(o.publish_date.clone().unwrap_or_default(), 110.0, false))
                    .child(cell(o.journal.clone().unwrap_or_default(), 130.0, false))
                    .child(cell(o.description.clone().unwrap_or_default(), 220.0, true))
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
        project_choice: signal(0_i64),
        project_items: signal(Vec::new()),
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
        f_type: signal(OUTCOME_TYPES[0].to_string()),
        f_status: signal(OUTCOME_STATUSES[0].to_string()),
        f_authors: signal(String::new()),
        f_submit: signal(String::new()),
        f_publish: signal(String::new()),
        f_journal: signal(String::new()),
        f_desc: signal(String::new()),
        f_err: signal(String::new()),
    };

    let items_sig = ctx.project_items;
    effect(move || {
        state::touch();
        let ps = state::db()
            .with(|c| project::list_projects(c).map_err(|e| e.to_string()))
            .unwrap_or_default();
        items_sig.set(
            ps.into_iter()
                .map(|p| {
                    let title = match p.financial_code.as_deref().filter(|c| !c.trim().is_empty()) {
                        Some(code) => format!("{code} {}", p.name),
                        None => p.name.clone(),
                    };
                    (p.id, title)
                })
                .collect(),
        );
    });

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
                    text("项目成果 -")
                        .text_size(px(13.5))
                        .text_color(move || theme().muted_foreground),
                )
                .child(project_select(ctx))
                .child(
                    text("成果管理")
                        .text_size(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(view().flex_1())
                .child(ui::primary_button("添加成果", move || open_add(ctx)))
                .child(ui::ghost_button("编辑成果", move || open_edit(ctx)))
                .child(ui::danger_button("删除成果", move || delete_selected(ctx)))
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
                .child(text_box("按名称/作者/期刊······", ctx.keyword, 160.0))
                .child(
                    text("类型:")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(enum_select(
                    ctx.filter_type,
                    &type_items(),
                    110.0,
                    "成果类型筛选",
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
                    "成果状态筛选",
                ))
                .child(
                    text("发表/授权日期:")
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
                    // 回到默认范围（min/max 或兜底），对齐旧页 resetFilters
                    let rows = load_rows(bounds_ctx.project_choice.get_untracked());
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
