//! 项目文档页（Native Shell 重构）。
//!
//! 列（对齐旧页 src/pages/ProjectDocumentPage.tsx）：勾选 / 文档名称 / 类型 /
//! 版本 / 关键词 / 上传时间 / 描述 / 文档附件。
//! 筛选：项目下拉（全部文档/单项目）+ 关键词（名称/描述/关键词 contains，忽略大小写）
//! + 类型下拉。工具栏：添加 / 编辑（选中一行）/ 批量删除（alert_dialog 确认，
//! 删库后清盘）；筛选行右侧：导出信息（Excel）/ 导出附件（拷到 文档附件_{财务编号}）。
//! 附件动作在行内按钮弹出的动作窗里：
//! 查看 / 路径 / 下载 / 替换 / 删除（无附件时=上传），附件经
//! attachments::save_attachment 落规则目录后由 update_document_file_path 写库。
//!
//! 共享小 helper 内联在本文件（同构三页各自内联一份，禁建共享文件）。

use std::path::{Path, PathBuf};

use nsh_base::{alert_dialog, input, select, theme, SelectEntry, SelectItem};
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;

use research_toolset_core::attachments::{self, AttachmentContext, AttachmentKind};
use research_toolset_core::excel;
use research_toolset_core::models::ProjectDocument;
use research_toolset_core::services::document::{self, DocumentInput, DOCUMENT_TYPES};
use research_toolset_core::services::project;

use crate::state;
use crate::ui;

// ───────────────────── 内联小组合 helper（同构三页各留一份） ─────────────────────

/// 数据为空时日期筛选的兜底起点（对齐 src/dateDefaults.ts；本页无日期筛选，留同构）。
/// 导出文件名时间戳（对齐旧页 YYYYMMDD_HHMMSS）。
// 批次 J · P0：私有副本上提，转调公共件（实现见 ui.rs / state.rs）。
fn export_ts() -> String {
    crate::ui::export_stamp()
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

/// 上传时间截断到分钟（同旧页 slice(0,16)）。
fn trunc_minute(s: &str) -> String {
    s.chars().take(16).collect()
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
        .text_size(px(crate::ui::FS_FIELD))
        .rounded(px(crate::ui::FIELD_RADIUS))
        .border(px(1.0))
        .border_color(move || theme().input)
        .focus(|s| s.border_color(crate::ui::accent()))
        .bg(crate::ui::field_bg())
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
        .text_size(px(crate::ui::FS_FIELD))
        .py(px(6.0))
        .rounded(px(crate::ui::FIELD_RADIUS))
        .border(px(1.0))
        .border_color(move || theme().input)
        .focus(|s| s.border_color(crate::ui::accent()))
        .bg(crate::ui::field_bg())
        .text_color(move || theme().foreground)
}

/// 枚举下拉：`sig` 直接存中文 label（含「全部…」哨兵项），自绘触发框。
fn enum_select(
    sig: Signal<String>,
    items: &[&'static str],
    width: f32,
    a11y: &'static str,
    h: f32,
) -> impl IntoElement {
    let sel_items: Vec<SelectItem> = items.iter().map(|t| SelectItem::new(*t, *t)).collect();
    select().popup_class(crate::ui::POPUP_CLASS)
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
        .item_class(crate::ui::ITEM_CLASS)
        .render_item(|item: &SelectEntry| {
            view()
                .flex_row()
                .items_center()
                .px_2()
                .py(px(6.0))
                .child(text(item.title.clone()).text_size(px(crate::ui::FS_FIELD)))
        })
        .trigger(
            view()
                .w(px(width))
                .min_w(px(width))
                .h(px(h))
                .flex_row()
                .items_center()
                .justify_between()
                .px_2()
                .rounded(px(crate::ui::FIELD_RADIUS))
                .border(px(1.0))
                .border_color(move || theme().input)
                .focus(|s| s.border_color(crate::ui::accent()))
                .cursor_pointer()
                .bg(crate::ui::field_bg())
                .hover(|s| s.bg(move || crate::ui::hover_bg()))
                .overflow_hidden()
                .child(text(move || sig.get()).text_size(px(crate::ui::FS_FIELD)).text_color(move || theme().foreground))
                .child(
                    text("▾")
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
}

/// 文档表出厂列宽（批次 D：全站统一 = 旧「支出管理表」形态）：
/// 勾选 40（旧 `th{width:40}`）/ **文档名称 = 让位列**（旧 `minWidth:200`）/ 类型 90 / 版本 70 /
/// 关键词 140（旧 `minWidth:140`）/ 上传时间 140（旧 `width:140`）/ 描述 220 / 文档附件 96。
/// 旧页唯一没写宽度的是「描述」（= 事实上的让位列），按统一规则让位改给主文本列「文档名称」，
/// 描述与关键词转为可拖定宽（初值 = 本页此前渲染出来的 220 / 140）。
const DOC_COLS: [f32; 8] = [40.0, 200.0, 90.0, 70.0, 140.0, 140.0, 220.0, 96.0];
/// 让位列下标（文档名称）。
const DOC_FILL: usize = 1;

/// 自绘复选框（勾选列/全选列共用）。
fn check_box(on: bool, on_press: impl Fn() + 'static) -> impl IntoElement {
    crate::ui::check_box(move || on, on_press)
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

/// 文本数据格（批次 D：皮 = `ui::cell`（旧 `tbody td` 12px / pad 4·8 / 下分隔线 / min_h 32），
/// 宽度 = `Cols::flexed(i,..)` 让位/定宽统一给；自动带 tooltip = 旧 `<td title>`）。
fn cell(ctx: Ctx, i: usize, value: String) -> View {
    let x = ctx.dcols;
    x.flexed(i, x.cell(value, crate::ui::Td::left()))
}

/// 表头格（皮 = `ui::head_cell`，旧 `thead th`：12px/**500**/pad 8/列间右竖线/**居中**；
/// 末列去右竖线；批次 D 起右缘挂 `.th-resizer` 把手，让位列「文档名称」不给）。
fn head_cell(ctx: Ctx, i: usize, label: &'static str) -> View {
    let x = ctx.dcols;
    let h = crate::ui::Head::default();
    let h = if i + 1 == x.count() { h.last() } else { h };
    x.flexed(i, x.head(i, label, h))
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

/// 附件动作菜单层（旧 `.voucher-menu-backdrop` + `.voucher-menu`：**挂在页面根**、
/// 由按钮位置定位，不在表格的滚动容器里 → 不会被 `overflow_hidden` 裁掉）。
fn att_menu_layer(ctx: Ctx) -> AnyElement {
    dynamic(move || {
        if !ctx.att_open.get() {
            return view().into_element();
        }
        let (x, y) = ctx.att_xy.get();
        // `overlay()` = 铺满页面且不占布局的一层（清单页右键菜单同一写法）
        overlay()
            .child(crate::ui::menu_backdrop(move || ctx.att_open.set(false)))
            .child(crate::ui::menu_at(
                crate::ui::MenuKind::Voucher,
                x,
                y,
                att_menu(ctx),
            ))
            .into_element()
    })
}

// ───────────────────────────────── 页面 ─────────────────────────────────

/// 列表行（附附件缺失标记）。
#[derive(Clone)]
struct DocRow {
    doc: ProjectDocument,
    missing: bool,
}

/// 页面信号集合（Signal 皆 Copy，handler 间共享）。
#[derive(Clone, Copy)]
struct Ctx {
    /// 项目下拉：0 = 全部文档。
    project_choice: Signal<i64>,
    /// 项目下拉条目（id, 显示名）。
    project_items: Signal<Vec<(i64, String)>>,
    keyword: Signal<String>,
    filter_type: Signal<String>,
    selected: Signal<Vec<i64>>,
    /// 文档表列宽（批次 D：可拖，`Cols` 信号组）
    dcols: crate::ui::Cols,
    // 附件动作菜单（旧 `.voucher-menu`：从按钮处定位弹出，故要记住锚点）
    att_open: Signal<bool>,
    att_xy: Signal<(f32, f32)>,
    att_id: Signal<i64>,
    // 表单弹窗
    form_open: Signal<bool>,
    form_edit: Signal<i64>,
    f_name: Signal<String>,
    f_type: Signal<String>,
    f_version: Signal<String>,
    f_keywords: Signal<String>,
    f_desc: Signal<String>,
    /// 新增模式选中的源文件（空 = 未选）。
    f_file: Signal<PathBuf>,
    /// 编辑模式已有附件路径回显文案。
    f_hint: Signal<String>,
    f_err: Signal<String>,
}

const ALL_TYPE: &str = "全部类型";

fn type_items() -> Vec<&'static str> {
    std::iter::once(ALL_TYPE).chain(DOCUMENT_TYPES).collect()
}

/// 查询当前列表（附件缺失一并核验），出错回空表。
fn load_rows(choice: i64) -> Vec<DocRow> {
    let docs = state::db()
        .with(|c| {
            let r = match choice {
                pid if pid > 0 => document::list_documents_by_project(c, pid),
                _ => document::list_all_documents(c),
            };
            r.map_err(|e| e.to_string())
        })
        .unwrap_or_default();
    let paths: Vec<String> = docs.iter().filter_map(|d| d.file_path.clone()).collect();
    let exists = attachments::check_attachments_exist(&paths);
    let mut flags = exists.into_iter();
    docs.into_iter()
        .map(|d| {
            let missing = d
                .file_path
                .as_ref()
                .map(|_| !flags.next().unwrap_or(true))
                .unwrap_or(false);
            DocRow { doc: d, missing }
        })
        .collect()
}

/// 本地筛选：类型相等 + 关键词命中 name/description/keywords（旧页同款）。
fn doc_matches(d: &ProjectDocument, kw: &str, ft: &str) -> bool {
    if ft != ALL_TYPE && d.doc_type != ft {
        return false;
    }
    if !kw.is_empty() {
        let hay = format!(
            "{} {} {}",
            d.name,
            d.description.clone().unwrap_or_default(),
            d.keywords.clone().unwrap_or_default()
        )
        .to_lowercase();
        if !hay.contains(kw) {
            return false;
        }
    }
    true
}

fn by_id(id: i64) -> Option<ProjectDocument> {
    state::db()
        .with(|c| document::get_document_by_id(c, id).map_err(|e| e.to_string()))
        .ok()
        .flatten()
}

/// 项目财务编号（附件目录与导出文件名用；在 conn 闭包外用，防锁重入）。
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

/// 上传/替换附件：选文件 → save_attachment 落规则目录 → update_document_file_path 写库。
fn upload_attachment(ctx: Ctx, id: i64) {
    ctx.att_open.set(false);
    let answer = pick_paths(OpenDialog::files().title("选择文档文件"));
    spawn(async move {
        let Ok(Some(files)) = answer.await else {
            return;
        };
        let Some(src) = files.into_iter().next() else {
            return;
        };
        let result = state::db().with(|c| {
            let d = document::get_document_by_id(c, id)
                .map_err(|e| e.to_string())?
                .ok_or("文档记录不存在")?;
            let code = project::list_projects(c)
                .ok()
                .and_then(|ps| {
                    ps.into_iter()
                        .find(|p| p.id == d.project_id)
                        .and_then(|p| p.financial_code)
                });
            let att_ctx = AttachmentContext {
                financial_code: code,
                category: Some(d.doc_type.clone()),
                amount: None,
                date: None,
                base_folder: Some("documents".into()),
            };
            let old = d.file_path.clone().map(PathBuf::from);
            let new = attachments::save_attachment(
                state::db().root_dir(),
                AttachmentKind::Default,
                &src,
                &att_ctx,
                old.as_deref(),
            )
            .map_err(|e| e.to_string())?;
            document::update_document_file_path(c, id, Some(new.to_string_lossy().into_owned()))
                .map_err(|e| e.to_string())
        });
        match result {
            Ok(()) => state::refresh(),
            Err(e) => state::report_error(format!("更新文档附件失败：{e}")),
        }
    });
}


/// 附件动作菜单（旧 `.voucher-menu`：条目只有 button，宽度自适应 min-width 110）。
fn att_menu(ctx: Ctx) -> Vec<AnyElement> {
    let close = {
        let ctx = ctx;
        move || ctx.att_open.set(false)
    };
    let Some(d) = by_id(ctx.att_id.get()) else {
        return vec![crate::ui::menu_row(
            crate::ui::MenuKind::Voucher,
            "关闭",
            false,
            close,
        )];
    };
    let id = d.id;
    let mut out: Vec<AnyElement> = Vec::new();
    match d.file_path.clone() {
        None => {
            out.push(crate::ui::menu_row(
                crate::ui::MenuKind::Voucher,
                "上传附件",
                false,
                move || {
                    close();
                    upload_attachment(ctx, id);
                },
            ));
        }
        Some(p) => {
            {
                // 查看
                let p = p.clone();
                let o = ctx.att_open;
                out.push(
                    crate::ui::menu_row(crate::ui::MenuKind::Voucher, "查看", false, move || {
                        o.set(false);
                        if !Path::new(&p).is_file() {
                            show_alert("附件缺失", crate::ui::missing_hint("文档"));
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
                // 路径（资源管理器定位，失败退回打开所在目录）
                let p = p.clone();
                let o = ctx.att_open;
                out.push(
                    crate::ui::menu_row(crate::ui::MenuKind::Voucher, "路径", false, move || {
                        o.set(false);
                        if !Path::new(&p).is_file() {
                            show_alert("附件缺失", crate::ui::missing_hint("文档"));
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
                // 下载 = 另存副本（目标已存在直接覆盖，从简）
                let p = p.clone();
                let o = ctx.att_open;
                out.push(
                    crate::ui::menu_row(crate::ui::MenuKind::Voucher, "下载", false, move || {
                        o.set(false);
                        if !Path::new(&p).is_file() {
                            show_alert("附件缺失", crate::ui::missing_hint("文档"));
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
                                Err(e) => state::report_error(format!("保存附件失败：{e}")),
                            }
                        });
                    })
                    .into_element(),
                );
            }
            out.push(crate::ui::menu_row(
                crate::ui::MenuKind::Voucher,
                "替换",
                false,
                move || {
                    close();
                    upload_attachment(ctx, id);
                },
            ));
            out.push(crate::ui::menu_divider());
            {
                // 删除附件：确认 → 删文件 + 路径置空
                let p = p.clone();
                let o = ctx.att_open;
                out.push(
                    crate::ui::menu_row(crate::ui::MenuKind::Voucher, "删除", true, move || {
                        o.set(false);
                        let p = p.clone();
                        confirm_delete(
                            "确定要删除该文档的附件文件吗？此操作不可恢复。".to_string(),
                            move || {
                                spawn(async move {
                                    if let Err(e) = attachments::delete_attachment(Path::new(&p)) {
                                        state::report_error(format!("删除附件失败：{e}"));
                                        return;
                                    }
                                    let r = state::db().with(|c| {
                                        document::update_document_file_path(c, id, None)
                                            .map_err(|e| e.to_string())
                                    });
                                    match r {
                                        Ok(()) => state::refresh(),
                                        Err(e) => state::report_error(format!("清除附件路径失败：{e}")),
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
    let _ = close;
    out
}

/// 打开新增表单。
fn open_add(ctx: Ctx) {
    if ctx.project_choice.get() == 0 {
        state::report_error("请先选择一个项目，再添加文档");
        return;
    }
    ctx.f_name.set(String::new());
    ctx.f_type.set(DOCUMENT_TYPES[0].to_string());
    ctx.f_version.set(String::new());
    ctx.f_keywords.set(String::new());
    ctx.f_desc.set(String::new());
    ctx.f_file.set(PathBuf::new());
    ctx.f_hint.set(String::new());
    ctx.f_err.set(String::new());
    ctx.form_edit.set(0);
    ctx.form_open.set(true);
}

/// 打开编辑表单（core get_document_by_id 回填）。
fn open_edit(ctx: Ctx) {
    if ctx.project_choice.get() == 0 {
        state::report_error("请先选择一个项目，再编辑文档");
        return;
    }
    let sel = ctx.selected.get();
    if sel.len() != 1 {
        state::report_error("请选中一行文档进行编辑");
        return;
    }
    let Some(d) = by_id(sel[0]) else {
        state::report_error("未找到该文档记录，可能已被删除。");
        return;
    };
    ctx.f_name.set(d.name.clone());
    ctx.f_type.set(d.doc_type.clone());
    ctx.f_version.set(d.version.clone().unwrap_or_default());
    ctx.f_keywords.set(d.keywords.clone().unwrap_or_default());
    ctx.f_desc.set(d.description.clone().unwrap_or_default());
    ctx.f_file.set(PathBuf::new());
    ctx.f_hint.set(match &d.file_path {
        Some(p) => format!("当前附件: {p}"),
        None => "当前无附件，可在列表中通过「上传附件」添加。".to_string(),
    });
    ctx.f_err.set(String::new());
    ctx.form_edit.set(d.id);
    ctx.form_open.set(true);
}

/// 表单提交（新增 = 选文件 + save_attachment + add_document；编辑 = update_document 不动附件）。
fn submit_form(ctx: Ctx) {
    let name = ctx.f_name.get().trim().to_string();
    if name.is_empty() {
        ctx.f_err.set("文档名称不能为空".into());
        return;
    }
    let pid = ctx.project_choice.get();
    if pid == 0 {
        ctx.f_err.set("请先选择一个项目".into());
        return;
    }
    let doc_type = ctx.f_type.get();
    let version = to_opt(&ctx.f_version.get());
    let keywords = to_opt(&ctx.f_keywords.get());
    let description = to_opt(&ctx.f_desc.get());
    let edit = ctx.form_edit.get();
    let file = ctx.f_file.get();
    let code = project_code(pid);
    let result = state::db().with(|c| {
        if edit > 0 {
            document::update_document(
                c,
                edit,
                DocumentInput {
                    project_id: pid,
                    name,
                    doc_type,
                    version,
                    description,
                    keywords,
                    file_path: None, // 编辑不改附件
                },
            )
            .map_err(|e| e.to_string())
        } else {
            if file.as_os_str().is_empty() {
                return Err("请选择要上传的文件".to_string());
            }
            let att_ctx = AttachmentContext {
                financial_code: code,
                category: Some(doc_type.clone()),
                amount: None,
                date: None,
                base_folder: Some("documents".into()),
            };
            let new = attachments::save_attachment(
                state::db().root_dir(),
                AttachmentKind::Default,
                &file,
                &att_ctx,
                None,
            )
            .map_err(|e| e.to_string())?;
            document::add_document(
                c,
                DocumentInput {
                    project_id: pid,
                    name,
                    doc_type,
                    version,
                    description,
                    keywords,
                    file_path: Some(new.to_string_lossy().into_owned()),
                },
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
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

/// 批量删除（core 返回被删行附件路径 → 提交后清盘，对齐 src-tauri delete_documents）。
fn delete_selected(ctx: Ctx) {
    if ctx.project_choice.get() == 0 {
        state::report_error("请先选择一个项目，再删除文档");
        return;
    }
    let ids = ctx.selected.get();
    if ids.is_empty() {
        state::report_error("请先勾选要删除的文档行");
        return;
    }
    let n = ids.len();
    confirm_delete(
        format!("确定要删除选中的 {n} 条文档记录吗？相关文件也将被删除。此操作不可恢复。"),
        move || {
            spawn(async move {
                let r =
                    state::db().with(|c| document::delete_documents(c, &ids).map_err(|e| e.to_string()));
                match r {
                    Ok(paths) => {
                        for p in paths.into_iter().flatten() {
                            let _ = attachments::delete_attachment(Path::new(&p));
                        }
                        ctx.selected.set(Vec::new());
                        state::refresh();
                    }
                    Err(e) => state::report_error(format!("删除文档失败：{e}")),
                }
            });
        },
    );
}

/// 导出信息（Excel）：全部模式导全部，否则导当前项目。
fn export_excel(ctx: Ctx) {
    let pid = ctx.project_choice.get();
    let code = match pid {
        // 旧页文件名：selectedProject?.financial_code ?? "全部"（空/缺省一律「全部」）
        p if p > 0 => project_code(p)
            .filter(|c| !c.trim().is_empty())
            .unwrap_or_else(|| "全部".into()),
        _ => "全部".into(),
    };
    let name = format!("文档信息_{code}_{}.xlsx", export_ts());
    let answer = pick_save_path(
        SaveDialog::new()
            .file_name(name)
            .filter(FileFilter::new("Excel", ["xlsx"]))
            .title("导出文档信息"),
    );
    spawn(async move {
        let Ok(Some(path)) = answer.await else {
            return;
        };
        let docs: Vec<ProjectDocument> = match state::db().with(|c| {
            let r = match pid {
                p if p > 0 => document::list_documents_by_project(c, p),
                _ => document::list_all_documents(c),
            };
            r.map_err(|e| e.to_string())
        }) {
            Ok(docs) => docs,
            Err(e) => {
                state::report_error(format!("查询文档失败：{e}"));
                return;
            }
        };
        match excel::export_documents_to_xlsx(&path, &docs) {
            Ok(()) => show_alert("导出成功", path.to_string_lossy().into_owned()),
            Err(e) => state::report_error(format!("导出失败：{e}")),
        }
    });
}

/// 导出附件（旧 handleExportAttachments）：选目录 → 把当前筛选结果里带附件的文档
/// 拷贝到 `文档附件_{financial_code}`（无编号=项目名兜底「项目」）。
/// 缺失文件跳过不中断；目标重名时 base_1.ext 递增改名（对齐旧页 copy 失败重试）。
fn export_attachments(ctx: Ctx) {
    if ctx.project_choice.get() == 0 {
        state::report_error("请先选择一个项目（「全部文档」模式不支持导出附件）");
        return;
    }
    let kw = ctx.keyword.get().trim().to_lowercase();
    let ft = ctx.filter_type.get();
    let rows: Vec<DocRow> = load_rows(ctx.project_choice.get())
        .into_iter()
        .filter(|r| doc_matches(&r.doc, &kw, &ft))
        .filter(|r| r.doc.file_path.is_some())
        .collect();
    if rows.is_empty() {
        state::report_error("当前筛选结果中没有带附件的文档");
        return;
    }
    let code = project_code(ctx.project_choice.get())
        .filter(|c| !c.trim().is_empty())
        .unwrap_or_else(|| "项目".into());
    spawn(async move {
        let answer = pick_paths(OpenDialog::folders().title("选择附件保存位置")).await;
        let Ok(Some(dirs)) = answer else {
            return;
        };
        let Some(dir) = dirs.first() else {
            return;
        };
        let base = dir.join(format!("文档附件_{code}"));
        if let Err(e) = std::fs::create_dir_all(&base) {
            state::report_error(format!("导出附件失败：{e}"));
            return;
        }
        let mut count = 0_usize;
        let mut skipped_missing = 0_usize;
        for r in &rows {
            let Some(p) = r.doc.file_path.as_deref() else {
                continue;
            };
            if r.missing {
                skipped_missing += 1; // 源文件已被程序外删除：跳过不中断
                continue;
            }
            let filename = Path::new(p)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "attachment".into());
            // 目标已存在 → base_1.ext 递增（std::fs::copy 默认覆盖，先显式探测）
            let mut dest = base.join(&filename);
            let mut counter = 1_u32;
            while dest.exists() {
                if counter > 999 {
                    state::report_error(format!("导出附件失败：{filename} 重名过多"));
                    return;
                }
                let (b, ext) = match filename.rfind('.') {
                    Some(i) if i > 0 => (filename[..i].to_string(), filename[i..].to_string()),
                    _ => (filename.clone(), String::new()),
                };
                dest = base.join(format!("{b}_{counter}{ext}"));
                counter += 1;
            }
            match std::fs::copy(p, &dest) {
                Ok(_) => count += 1,
                Err(e) => {
                    state::report_error(format!("导出附件失败：{e}"));
                    return;
                }
            }
        }
        let mut msg = format!("导出完成，共 {count} 个文档附件");
        if skipped_missing > 0 {
            msg.push_str(&format!("\n（{skipped_missing} 个附件文件缺失，已跳过）"));
        }
        if count > 0 {
            msg.push_str(&format!("\n保存位置：{}", base.display()));
        }
        show_alert("导出附件", msg);
    });
}

/// 附件列按钮（缺失红字提示）。
fn attach_cell(row: &DocRow, ctx: Ctx) -> View {
    let id = row.doc.id;
    let has = row.doc.file_path.is_some();
    let missing = row.missing;
    // 批次 I（用户点名统一）：随经费页凭证皮 —— 24×24 📎/＋ 图标芯片，常态灰框、
    // hover 蓝框 + 8% 淡蓝底、缺失 destructive 红边；原「上传/缺失/附件 ▾」文字义转 tooltip。
    let glyph = if has { "📎" } else { "＋" };
    let tip: &'static str = if !has {
        "添加附件"
    } else if missing {
        "附件文件缺失（点击查看处理）"
    } else {
        "管理附件"
    };
    view()
        .flex_row()
        .w_full()
        .items_center()
        .justify_center()
        // 旧 `.voucher-menu` 的锚点 = 按钮矩形左上角。NSH 里 `Button` 组件的事件不带坐标
        // （press 被它自己吞成 ButtonEvent），所以这格手画并在 `PressEvent` 里取页面坐标。
        .child(
            view()
                .w(px(24.0))
                .h(px(24.0))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .justify_center()
                .rounded(px(crate::ui::FIELD_RADIUS))
                .border(px(1.0))
                .border_color(move || {
                    if missing {
                        theme().destructive
                    } else {
                        theme().border
                    }
                })
                .bg(move || crate::ui::accent().opacity(0.0))
                .tooltip(crate::ui::tip(text(tip)))
                .cursor_pointer()
                .hover(|s| {
                    if missing {
                        s.bg(move || crate::ui::adaptive(0xFDECEA, 0xFDECEA).opacity(0.5))
                    } else {
                        s.border_color(move || crate::ui::accent())
                            .bg(move || crate::ui::accent().opacity(0.08))
                    }
                })
                .active(|s| s.opacity(crate::ui::PRESS_OPACITY))
                .on_press_down(move |e: &PressEvent| {
                    let ctx = ctx;
                    ctx.att_xy.set((e.page_position.x.0, e.page_position.y.0));
                    ctx.att_id.set(id);
                    ctx.att_open.set(true);
                })
                .child(
                    text(glyph)
                        .text_size(px(14.0))
                        .text_color(move || {
                            if missing {
                                theme().destructive
                            } else if has {
                                crate::ui::accent()
                            } else {
                                theme().muted_foreground
                            }
                        }),
                ),
        )
}

/// 项目下拉（动态条目，随项目表变化重建）。
fn project_select(ctx: Ctx) -> AnyElement {
    dynamic(move || {
        let items = ctx.project_items.get();
        let mut sel_items = vec![SelectItem::new("0", "全部文档")];
        sel_items.extend(
            items
                .iter()
                .map(|(id, title)| SelectItem::new(id.to_string(), title.clone())),
        );
        let current = ctx.project_choice.get();
        let label = if current == 0 {
            "全部文档".to_string()
        } else {
            items
                .iter()
                .find(|(id, _)| *id == current)
                .map(|(_, t)| t.clone())
                .unwrap_or_else(|| "全部文档".to_string())
        };
        select().popup_class(crate::ui::POPUP_CLASS)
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
            .item_class(crate::ui::ITEM_CLASS)
            .render_item(|item: &SelectEntry| {
                view()
                    .flex_row()
                    .items_center()
                    .px_2()
                    .py(px(6.0))
                    .child(text(item.title.clone()).text_size(px(crate::ui::FS_FIELD)))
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
                    .rounded(px(crate::ui::FIELD_RADIUS))
                    .border(px(1.0))
                    .border_color(move || theme().input)
                    .focus(|s| s.border_color(crate::ui::accent()))
                    .cursor_pointer()
                    .bg(crate::ui::field_bg())
                    .hover(|s| s.bg(move || crate::ui::hover_bg()))
                    .overflow_hidden()
                    .child(text(label).text_size(px(crate::ui::FS_FIELD)).text_color(move || theme().foreground))
                    .child(
                        text("▾")
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .into_element()
    })
}

/// 表单「选择文件」行：新增 = 按钮 + 已选文件名；编辑 = 只读回显。
fn file_row(ctx: Ctx) -> impl IntoElement {
    view().flex_row().items_center().gap_3().child(dynamic(move || {
        if ctx.form_edit.get() > 0 {
            vec![text(ctx.f_hint.get())
                .text_size(px(12.5))
                .text_color(move || theme().muted_foreground)
                .into_element()]
        } else {
            let picked = ctx.f_file.get();
            let name = Path::new(&picked)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            vec![
                ui::ghost_button(
                    if name.is_empty() {
                        "选择文件"
                    } else {
                        "重新选择文件"
                    },
                    move || {
                        let ctx = ctx;
                        let answer = pick_paths(OpenDialog::files().title("选择文件"));
                        spawn(async move {
                            if let Ok(Some(files)) = answer.await {
                                if let Some(f) = files.into_iter().next() {
                                    ctx.f_file.set(f);
                                    ctx.f_err.set(String::new());
                                }
                            }
                        });
                    },
                )
                .into_element(),
                text(name)
                    .text_size(px(12.5))
                    .text_color(move || theme().muted_foreground)
                    .into_element(),
            ]
        }
    }))
}

/// 表单弹窗（旧 `DocumentFormDialog`：`.dialog-container` 520、`.dialog-header`「新增/编辑文档信息」、
/// 体 = `.form-error` + 6 个 `.form-group`，页脚 取消 / primary-btn 保存）。外壳 = `ui::dialog_shell`。
fn form_dialog(ctx: Ctx) -> AnyElement {
    when(ctx.form_open, move || {
        crate::ui::dialog_shell(
            move || {
                if ctx.form_edit.get() > 0 {
                    "编辑文档信息"
                } else {
                    "新增文档信息"
                }
            },
            520.0,
            move || ctx.form_open.set(false),
            view()
                .gap(px(12.0))
                .child(crate::ui::form_error(move || ctx.f_err.get()))
                .child(ui::form_row(
                    "文档名称 *",
                    // 旧表单体是 `<form onSubmit>`：单行框回车 = 点「保存」
                    text_box("请输入文档名称，必填", ctx.f_name, 460.0)
                        .on_submit(move |_: &str| submit_form(ctx)),
                ))
                .child(ui::form_row(
                    "文档类型",
                    enum_select(ctx.f_type, &type_items(), 200.0, "文档类型", 30.0),
                ))
                .child(ui::form_row(
                    "版 本 号",
                    text_box("请输入版本号", ctx.f_version, 460.0)
                        .on_submit(move |_: &str| submit_form(ctx)),
                ))
                .child(ui::form_row(
                    "关 键 词",
                    text_box("请输入关键词（用逗号分隔）", ctx.f_keywords, 460.0)
                        .on_submit(move |_: &str| submit_form(ctx)),
                ))
                .child(ui::form_row("文档描述", text_area("请输入文档描述", ctx.f_desc, 460.0)))
                .child(ui::form_row("选择文件", file_row(ctx))),
            crate::ui::footer_pair(
                "取消",
                "保存",
                crate::ui::Kind::Primary,
                || false,
                move || ctx.form_open.set(false),
                move || submit_form(ctx),
            ),
        )
    })
    .into_element()
}

/// 表格主体（dynamic：随数据版本/筛选/勾选重绘）。
fn table_body(ctx: Ctx) -> AnyElement {
    dynamic(move || {
        state::touch();
        let choice = ctx.project_choice.get();
        let kw = ctx.keyword.get().trim().to_lowercase();
        let ft = ctx.filter_type.get();
        let sel = ctx.selected.get();
        let rows: Vec<DocRow> = load_rows(choice)
            .into_iter()
            .filter(|r| doc_matches(&r.doc, &kw, &ft))
            .collect();
        let count = rows.len();
        let all_ids: Vec<i64> = rows.iter().map(|r| r.doc.id).collect();
        let all_on = !all_ids.is_empty() && all_ids.iter().all(|id| sel.contains(id));
        let mut out: Vec<AnyElement> = vec![
            // 表头
            ui::head_row(
                view()
                    .flex_row()
                    .items_center()
                    .child(ctx.dcols.flexed(
                        0,
                        ctx.dcols.head_box(
                            0,
                            check_box(all_on, {
                                let s = ctx.selected;
                                let ids = all_ids.clone();
                                move || s.set(if all_on { Vec::new() } else { ids.clone() })
                            })
                            .into_element(),
                            crate::ui::Head::default(),
                        ),
                    ))
                    .child(head_cell(ctx, 1, "文档名称"))
                    .child(head_cell(ctx, 2, "类型"))
                    .child(head_cell(ctx, 3, "版本"))
                    .child(head_cell(ctx, 4, "关键词"))
                    .child(head_cell(ctx, 5, "上传时间"))
                    .child(head_cell(ctx, 6, "描述"))
                    .child(head_cell(ctx, 7, "文档附件")),
            )
            .into_element(),
        ];
        if rows.is_empty() {
            out.push(
                ui::empty_row("暂无文档记录").into_element(),
            );
        }
        for row in rows {
            let d = row.doc.clone();
            let id = d.id;
            let checked = sel.contains(&id);
            let sel_sig = ctx.selected;
            out.push(
                view()
                    .flex_row()
                    .items_center()
                    // 批次 I · 用户定档：四档蓝阶梯 + 整行点选（点行=单选切换；勾选框/全选留多选）。
                    .cursor_pointer()
                    .bg(move || {
                        if checked {
                            crate::ui::accent().opacity(0.14)
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    })
                    .on_press(move || {
                        let cur = sel_sig.get_untracked();
                        let only = cur.len() == 1 && cur[0] == id;
                        sel_sig.set(if only { Vec::new() } else { vec![id] });
                    })
                    .active(|s| s.opacity(crate::ui::PRESS_OPACITY))
                    .hover(|s| {
                        s.bg(move || {
                            if checked {
                                crate::ui::accent().opacity(0.2)
                            } else {
                                crate::ui::accent().opacity(0.08)
                            }
                        })
                    })
                    .child(
                        ctx.dcols
                            .flexed(
                                0,
                                ctx.dcols.cell_box(
                                    check_box(checked, move || toggle_id(sel_sig, id)).into_element(),
                                    crate::ui::Td::left(),
                                ),
                            )
                            .into_element(),
                    )
                    .child(cell(ctx, 1, d.name.clone()))
                    .child(cell(ctx, 2, d.doc_type.clone()))
                    .child(cell(ctx, 3, d.version.clone().unwrap_or_default()))
                    .child(cell(ctx, 4, d.keywords.clone().unwrap_or_default()))
                    .child(cell(
                        ctx,
                        5,
                        d.upload_time
                            .as_deref()
                            .map(trunc_minute)
                            .unwrap_or_default(),
                    ))
                    .child(cell(ctx, 6, d.description.clone().unwrap_or_default()))
                    // 末列：旧 `.voucher-cell{text-align:center}` → 容器格居中
                    .child(
                        ctx.dcols
                            .flexed(
                                7,
                                ctx.dcols.cell_box(
                                    attach_cell(&row, ctx).into_element(),
                                    crate::ui::Td::center(),
                                ),
                            )
                            .into_element(),
                    )
                    .into_element(),
            );
        }
        out.push(
            text(format!("共 {count} 条"))
                .text_size(px(12.0))
                .text_color(move || ui::ink_secondary())
                .px_2()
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
        selected: signal(Vec::new()),
        dcols: crate::ui::Cols::new(&DOC_COLS, DOC_FILL),
        att_open: signal(false),
        att_xy: signal((0.0, 0.0)),
        att_id: signal(0_i64),
        form_open: signal(false),
        form_edit: signal(0_i64),
        f_name: signal(String::new()),
        f_type: signal(DOCUMENT_TYPES[0].to_string()),
        f_version: signal(String::new()),
        f_keywords: signal(String::new()),
        f_desc: signal(String::new()),
        f_file: signal(PathBuf::new()),
        f_hint: signal(String::new()),
        f_err: signal(String::new()),
    };

    // 项目下拉条目：随数据版本刷新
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
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_2()
        // 顶部工具行：项目下拉 + 标题 + 增删改导出刷新
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text("项目文档 -")
                        .text_size(px(13.5))
                        .text_color(move || theme().muted_foreground),
                )
                .child(project_select(ctx))
                .child(
                    text("文档管理")
                        .text_size(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(view().flex_1())
                .child(ui::btn_str(
                    "添加文档",
                    ui::Kind::Primary,
                    {
                        let c = ctx;
                        move || c.project_choice.get() == 0
                    },
                    move || open_add(ctx),
                ))
                .child(ui::btn_str(
                    "编辑文档",
                    ui::Kind::Normal,
                    {
                        let c = ctx;
                        move || c.project_choice.get() == 0 || c.selected.get().len() != 1
                    },
                    move || open_edit(ctx),
                ))
                .child(ui::btn_str(
                    "删除文档",
                    ui::Kind::Danger,
                    {
                        let c = ctx;
                        move || c.project_choice.get() == 0 || c.selected.get().is_empty()
                    },
                    move || delete_selected(ctx),
                )),
        )
        // 筛选行
        .child(
            crate::ui::filter_bar()
                .child(
                    text("关键词:")
                        .text_size(px(13.0))
                        .text_color(move || crate::ui::ink_secondary()),
                )
                .child(text_box("按名称/描述/关键词搜索", ctx.keyword, 220.0).h(px(crate::ui::FILTER_FIELD_H)))
                .child(
                    text("类型:")
                        .text_size(px(13.0))
                        .text_color(move || crate::ui::ink_secondary()),
                )
                .child(enum_select(
                    ctx.filter_type,
                    &type_items(),
                    140.0,
                    "文档类型筛选",
                    crate::ui::FILTER_FIELD_H,
                ))
                .child(ui::btn_str("重置筛选", ui::Kind::Filter, || false, move || {
                    reset_ctx.keyword.set(String::new());
                    reset_ctx.filter_type.set(ALL_TYPE.to_string());
                }))
                .child(view().flex_1())
                // 旧 `.filter-actions{margin-left:auto;gap:8px}`
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .flex_shrink_0()
                        .child(ui::btn_str("导出信息", ui::Kind::Filter, || false, move || export_excel(ctx)))
                        .child(ui::btn_str("导出附件", ui::Kind::Filter, || false, move || export_attachments(ctx))),
                ),
        )
        // 表格（旧 `.table-frame`：1px --border + radius 8 + 无底色；滚动在里面的 scroll()）
        .child(
            ui::table_frame(false).child(scroll().flex_1().min_h(px(0.0)).child(table_body(ctx))),
        )
        // 列宽拖动：`on_mouse_move` / `on_press_up` 必须挂**页面根**（挂子树会因重渲染丢链）
        .on_mouse_move({
            let c = ctx.dcols;
            move |e: &MouseEvent| c.move_to(e.page_position.x.0)
        })
        .on_press_up({
            let c = ctx.dcols;
            move |_: &PressEvent| c.end_drag()
        })
        // 附件动作窗（批次 I：收起时不占 gap 槽，同经费页处理）
        .child(
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .child(att_menu_layer(ctx))
                .into_element(),
        )
        // 新增/编辑表单窗
        .child(form_dialog(ctx))
}
