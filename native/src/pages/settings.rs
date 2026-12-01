//! 设置：外观主题 / 数据库查看与切换 / 系统维护 / 软件简介 / 使用帮助 / 操作日志。
//!
//! 功能规格源自旧页 `src/pages/SettingsPage.tsx`；命令语义对齐
//! `src-tauri/src/lib.rs`（db_path / open_database / reset_database /
//! rebuild_expense_stats / query_action_logs / action_log_facets /
//! prune_action_logs）。数据直调 core（无 IPC），写库后 `state::refresh()`。

use std::fs;
use std::path::PathBuf;

use nsh_base::{alert_dialog, button, input, select, theme, SelectItem};
use nsh_core::file_dialog::{FileFilter, OpenDialog};
use nsh_core::prelude::*;

use research_toolset_core::logging::{self, LogQuery};
use research_toolset_core::models::Actionlog;
use research_toolset_core::services::expense;

use crate::state;

/// 筛选下拉里代表「不过滤」的哨兵值。
const ALL: &str = "\u{0}all";
/// 操作日志展示上限。
const LOG_LIMIT: i64 = 100;

// ─────────────────────────────────────────────────────────────────────────────
// 展示用轻量日志行（Actionlog 无 PartialEq，无法直接喂给 each）
// ─────────────────────────────────────────────────────────────────────────────
#[derive(Clone, PartialEq, Default)]
struct LogRow {
    id: i64,
    time: SharedString,
    type_: SharedString,
    action: SharedString,
    desc: SharedString,
    related: SharedString,
    old: SharedString,
    new: SharedString,
}

impl LogRow {
    fn from_log(l: &Actionlog) -> Self {
        LogRow {
            id: l.id,
            time: l.timestamp.clone().unwrap_or_default().into(),
            type_: l.r#type.clone().into(),
            action: l.action.clone().into(),
            desc: l.description.clone().into(),
            related: l.related_info.clone().unwrap_or_default().into(),
            old: l.old_data.clone().unwrap_or_default().into(),
            new: l.new_data.clone().unwrap_or_default().into(),
        }
    }
}

fn trunc(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        let mut out: String = chars[..max].iter().collect();
        out.push('…');
        out
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 主题：NSH 支持运行时强切浅/深色（set_color_scheme + Appearance）。
// 启动时自动套用持久化偏好需要 lib.rs 钩子（共享文件，非本页职责），故本页在
// 挂载时读档并即时套用；未经设置页前，外观默认为「跟随系统」。
// ─────────────────────────────────────────────────────────────────────────────
fn theme_file() -> PathBuf {
    state::db()
        .default_path()
        .parent()
        .map(|d| d.join("nsh_theme.txt"))
        .unwrap_or_else(|| PathBuf::from("nsh_theme.txt"))
}

fn load_theme() -> Appearance {
    match fs::read_to_string(theme_file())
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
    let name = match mode {
        Appearance::Light => "light",
        Appearance::Dark => "dark",
        Appearance::System => "system",
    };
    let file = theme_file();
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(&file, name);
}

// ─────────────────────────────────────────────────────────────────────────────
// 动作（独立函数，捕获 Copy Signal，避免复用非 Clone 闭包）
// ─────────────────────────────────────────────────────────────────────────────
fn do_switch(db_busy: Signal<bool>, db_error: Signal<Option<SharedString>>) {
    spawn(async move {
        db_busy.set(true);
        db_error.set(None);
        let picked = pick_paths(
            OpenDialog::files()
                .multiple(false)
                .title("选择数据库文件")
                .filter(FileFilter::new("数据库文件", ["db", "sqlite", "sqlite3"]))
                .button_label("选择"),
        )
        .await;
        match picked {
            Ok(Some(paths)) if !paths.is_empty() => match state::db().switch(&paths[0]) {
                Ok(()) => state::refresh(),
                Err(e) => db_error.set(Some(e.into())),
            },
            Ok(_) => {} // 用户取消
            Err(e) => db_error.set(Some(e.into())),
        }
        db_busy.set(false);
    });
}

fn do_restore(db_busy: Signal<bool>, db_error: Signal<Option<SharedString>>) {
    db_busy.set(true);
    db_error.set(None);
    match state::db().restore_default() {
        Ok(()) => state::refresh(),
        Err(e) => db_error.set(Some(e.into())),
    }
    db_busy.set(false);
}

fn do_rebuild(rebuild_busy: Signal<bool>, rebuild_msg: Signal<Option<SharedString>>) {
    spawn(async move {
        let ans = alert_dialog()
            .title("确认重建支出统计")
            .description("将按支出记录重算全部项目的预算支出统计列，业务数据不受影响。确定继续？")
            .cancel("cancel", "取消")
            .action("rebuild", "重建")
            .show()
            .await;
        if !ans.is_ok_and(|r| r.action.as_deref() == Some("rebuild")) {
            return;
        }
        rebuild_busy.set(true);
        rebuild_msg.set(None);
        match state::db().with(|c| expense::rebuild_spent_amounts(c).map_err(|e| format!("{e}"))) {
            Ok((items, budgets)) => {
                rebuild_msg.set(Some(
                    format!("重建完成：已重算 budget_items {items} 行、budgets {budgets} 行。").into(),
                ));
                state::refresh();
            }
            Err(e) => {
                rebuild_msg.set(Some(format!("重建失败：{e}").into()));
                state::report_error(e);
            }
        }
        rebuild_busy.set(false);
    });
}

fn do_prune(prune_busy: Signal<bool>, prune_msg: Signal<Option<SharedString>>) {
    spawn(async move {
        let ans = alert_dialog()
            .title("清理操作日志")
            .description("将删除早于保留期（最近 180 天）的日志，清理行为本身会记入日志。确定继续？")
            .cancel("cancel", "取消")
            .destructive("prune", "确认清理")
            .show()
            .await;
        if !ans.is_ok_and(|r| r.action.as_deref() == Some("prune")) {
            return;
        }
        prune_busy.set(true);
        prune_msg.set(None);
        match state::db().with(|c| logging::prune_actionlogs(c, 180).map_err(|e| format!("{e}"))) {
            Ok(n) => {
                prune_msg.set(Some(format!("已清理 {n} 条旧日志").into()));
                state::refresh();
            }
            Err(e) => prune_msg.set(Some(e.into())),
        }
        prune_busy.set(false);
    });
}

fn do_query(kw_draft: Signal<SharedString>, kw: Signal<SharedString>) {
    kw.set(kw_draft.get());
}

fn do_reset(
    type_sel: Signal<Option<SharedString>>,
    action_sel: Signal<Option<SharedString>>,
    kw_draft: Signal<SharedString>,
    kw: Signal<SharedString>,
) {
    type_sel.set(None);
    action_sel.set(None);
    kw_draft.set("".into());
    kw.set("".into());
}

// ─────────────────────────────────────────────────────────────────────────────
// 通用积木（写在本页，不改共享 ui.rs）
// ─────────────────────────────────────────────────────────────────────────────

/// 可展开分区卡片：点击标题栏展开/收起。`body` 仅在展开时渲染。
fn expand_card<E: IntoElements + 'static>(
    title: &'static str,
    default_open: bool,
    body: impl Fn() -> E + 'static,
) -> impl IntoElement {
    let open = signal(default_open);
    view()
        .flex_col()
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .overflow_hidden()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(16.0))
                .py(px(12.0))
                .hover(|s| s.bg(move || theme().accent))
                .on_press(move || open.update(|v| *v = !*v))
                .child(
                    text(title)
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().card_foreground),
                )
                .child(
                    text(move || {
                        if open.get() {
                            "▴".to_string()
                        } else {
                            "▾".to_string()
                        }
                    })
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(when(move || open.get(), move || body()))
}

/// 帮助小节：标题 + 一段正文。
fn help_section(title: &'static str, body: &'static str) -> impl IntoElement {
    view()
        .flex_col()
        .px(px(16.0))
        .py(px(6.0))
        .gap_1()
        .child(
            text(title)
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().card_foreground),
        )
        .child(
            text(body)
                .text_size(px(13.0))
                .text_color(move || theme().muted_foreground)
                .flex_1(),
        )
}

/// 分区正文容器：给一点内边距与纵向间距。
fn card_body<E: IntoElement>(body: E) -> impl IntoElement {
    view()
        .flex_col()
        .px(px(16.0))
        .pb(px(16.0))
        .gap_2()
        .child(body)
}

/// 主题三态切换按钮（当前项高亮）。
fn theme_button(
    label: &'static str,
    selected: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .px(px(16.0))
        .py(px(8.0))
        .rounded(move || theme().radius)
        .border(px(1.0))
        .border_color(move || theme().border)
        .bg(move || if selected { theme().primary } else { theme().background })
        .active(|s| s.opacity(0.85))
        .on_press(move || on_press())
        .child(
            text(label)
                .text_size(px(13.5))
                .text_color(move || {
                    if selected {
                        theme().primary_foreground
                    } else {
                        theme().foreground
                    }
                }),
        )
}

/// 次级按钮（本页私有）。
fn ghost_like(
    label: &'static str,
    disabled: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .px(px(14.0))
        .py(px(8.0))
        .rounded(move || theme().radius)
        .bg(move || theme().secondary)
        .border(px(1.0))
        .border_color(move || theme().border)
        .active(move |s| if disabled { s.opacity(0.5) } else { s.opacity(0.8) })
        .on_press(move || {
            if !disabled {
                on_press();
            }
        })
        .child(
            text(label)
                .text_size(px(13.5))
                .text_color(move || theme().secondary_foreground),
        )
}

/// 日志筛选下拉（SelectItem + 「全部」项）。
fn facet_select(
    sel: Signal<Option<SharedString>>,
    all_title: &'static str,
    options: Signal<Vec<SharedString>>,
) -> impl IntoElement {
    let title = move || {
        let chosen = sel.get();
        let opts = options.get();
        chosen
            .as_deref()
            .filter(|v| *v != ALL)
            .and_then(|v| opts.iter().find(|o| o.as_str() == v).cloned())
            .unwrap_or_else(|| all_title.to_string().into())
    };
    select()
        .items(move || {
            let mut items = vec![SelectItem::new(ALL, all_title)];
            for o in options.get() {
                items.push(SelectItem::new(o.clone(), o));
            }
            items
        })
        .value(move || sel.get())
        .on_change(move |next: &Option<SharedString>| sel.set(next.clone()))
        .placeholder(all_title)
        .offset(px(4.0))
        .popup_style(|s| {
            s.p_1()
                .rounded_lg()
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().popover)
                .text_color(move || theme().popover_foreground)
        })
        .item_class("rounded-md px-2 py-1.5 text-sm focus:bg-accent selected:font-medium")
        .trigger(
            view()
                .h_9()
                .w(px(140.0))
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(10.0))
                .rounded_md()
                .border(px(1.0))
                .border_color(move || theme().border)
                .bg(move || theme().background)
                .hover(|s| s.bg(move || theme().accent))
                .child(
                    text(title.clone())
                        .text_size(px(13.0))
                        .text_color(move || theme().foreground),
                )
                .child(
                    text("▾")
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
}

fn filter_label(label: &'static str) -> impl IntoElement {
    text(label)
        .text_size(px(13.0))
        .text_color(move || theme().muted_foreground)
}

fn log_cell(value: String, width: f32) -> impl IntoElement {
    text(value)
        .text_size(px(12.5))
        .text_color(move || theme().foreground)
        .w(px(width))
}

fn log_head_cell(value: &'static str, width: f32) -> impl IntoElement {
    text(value)
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || theme().muted_foreground)
        .w(px(width))
}

/// 展开行里的 JSON 明细块。
fn detail_block(label: &'static str, value: String) -> impl IntoElement {
    view().flex_col().gap_1().child(
        text(label)
            .text_size(px(11.5))
            .text_color(move || theme().muted_foreground),
    )
    .child(
        text(if value.is_empty() { "—".to_string() } else { value })
            .text_size(px(12.0))
            .text_color(move || theme().foreground)
            .flex_1()
            .min_w(px(0.0)),
    )
}

/// 末尾留白，避免最后一张卡片贴住视口底部。
fn spacer_footer() -> impl IntoElement {
    view().h(px(24.0))
}

// ─────────────────────────────────────────────────────────────────────────────
// 页面
// ─────────────────────────────────────────────────────────────────────────────

#[component]
pub fn Page() -> impl IntoElement {
    // 主题（挂载时读取持久化偏好并即时套用）
    let theme_mode = signal(load_theme());
    set_color_scheme(theme_mode.get());

    // 数据库
    let db_busy = signal(false);
    let db_error = signal::<Option<SharedString>>(None);
    let db_path = computed(move || {
        state::touch();
        state::db().path().display().to_string()
    });

    // 系统维护
    let rebuild_busy = signal(false);
    let rebuild_msg = signal::<Option<SharedString>>(None);

    // 操作日志：筛选 + 结果
    let type_sel = signal::<Option<SharedString>>(None);
    let action_sel = signal::<Option<SharedString>>(None);
    let kw_draft = signal::<SharedString>("".into());
    let kw = signal::<SharedString>("".into());
    let expanded = signal::<Option<i64>>(None);
    let logs = signal::<Vec<LogRow>>(Vec::new());
    let total = signal(0_i64);
    let log_error = signal::<Option<SharedString>>(None);
    let type_opts = signal::<Vec<SharedString>>(Vec::new());
    let action_opts = signal::<Vec<SharedString>>(Vec::new());
    let prune_busy = signal(false);
    let prune_msg = signal::<Option<SharedString>>(None);

    // 筛选项：随数据版本刷新
    effect(move || {
        let _ = state::touch();
        if let Ok((t, a)) =
            state::db().with(|c| logging::actionlog_facets(c).map_err(|e| e.to_string()))
        {
            type_opts.set(t.into_iter().map(SharedString::from).collect());
            action_opts.set(a.into_iter().map(SharedString::from).collect());
        }
    });

    // 日志查询：版本、类型/动作、已提交关键词变化时重查
    effect(move || {
        let _ = state::touch();
        let lt = type_sel
            .get()
            .and_then(|s| if s.as_str() == ALL { None } else { Some(s.to_string()) });
        let ac = action_sel
            .get()
            .and_then(|s| if s.as_str() == ALL { None } else { Some(s.to_string()) });
        let q = LogQuery {
            log_type: lt,
            action: ac,
            keyword: Some(kw.get().to_string()),
            start: None,
            end: None,
        };
        match state::db().with(|c| logging::query_actionlogs(c, &q, LOG_LIMIT, 0).map_err(|e| e.to_string())) {
            Ok((rows, tot)) => {
                logs.set(rows.iter().map(LogRow::from_log).collect());
                total.set(tot);
                log_error.set(None);
            }
            Err(e) => {
                logs.set(Vec::new());
                total.set(0);
                log_error.set(Some(e.into()));
            }
        }
    });

    // ── 分区卡片流 ────────────────────────────────────────────────────────────
    let appearance_card = expand_card("外观主题", true, move || {
        let mode = theme_mode.get();
        card_body(
            view()
                .flex_col()
                .gap_2()
                .child(
                    text("选择「跟随系统」时，随操作系统深浅色实时切换；「浅色」「深色」在本程序内强制指定外观，选择后立即生效并记住。")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .mt(px(4.0))
                        .child(theme_button("浅色", mode == Appearance::Light, {
                            let tm = theme_mode;
                            move || {
                                tm.set(Appearance::Light);
                                set_color_scheme(Appearance::Light);
                                save_theme(Appearance::Light);
                            }
                        }))
                        .child(theme_button("深色", mode == Appearance::Dark, {
                            let tm = theme_mode;
                            move || {
                                tm.set(Appearance::Dark);
                                set_color_scheme(Appearance::Dark);
                                save_theme(Appearance::Dark);
                            }
                        }))
                        .child(theme_button("跟随系统", mode == Appearance::System, {
                            let tm = theme_mode;
                            move || {
                                tm.set(Appearance::System);
                                set_color_scheme(Appearance::System);
                                save_theme(Appearance::System);
                            }
                        })),
                ),
        )
    });

    let database_card = expand_card("数据库", true, move || {
        let busy = db_busy.get();
        card_body(
            view()
                .flex_col()
                .gap_2()
                .child(
                    view()
                        .flex_col()
                        .gap_1()
                        .child(
                            text("当前数据库：")
                                .text_size(px(13.0))
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || db_path.get())
                                .text_size(px(13.0))
                                .text_color(move || theme().muted_foreground)
                                .flex_1()
                                .min_w(px(0.0)),
                        ),
                )
                .child(
                    text("提示：新数据库会自动补建缺失的表并执行迁移；切换成功后所有页面将从新库重新拉取数据。")
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground),
                )
                .child(when(move || db_error.get().is_some(), move || {
                    view()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(move || theme().radius)
                        .bg(move || theme().destructive)
                        .child(
                            text(move || db_error.get().unwrap_or_default().to_string())
                                .text_size(px(13.0))
                                .text_color(hsla(1.0, 1.0, 1.0, 1.0)),
                        )
                }))
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .mt(px(4.0))
                        .child(ghost_like(
                            if busy { "切换中…" } else { "选择其他数据库文件…" },
                            busy,
                            move || do_switch(db_busy, db_error),
                        ))
                        .child(ghost_like("恢复默认数据库", busy, move || {
                            do_restore(db_busy, db_error)
                        })),
                ),
        )
    });

    let maint_card = expand_card("系统维护", true, move || {
        card_body(
            view()
                .flex_col()
                .gap_2()
                .child(
                    text("预算树中各科目显示的「支出额」来自预算表统计列，个别历史操作可能使其与支出记录不一致。此处按支出记录全量重算所有统计列：操作幂等、不改任何业务数据，可放心执行。")
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    view().flex_row().items_center().gap_3().mt(px(4.0)).child(
                        ghost_like(
                            if rebuild_busy.get() { "正在重建…" } else { "重建支出统计" },
                            rebuild_busy.get(),
                            move || do_rebuild(rebuild_busy, rebuild_msg),
                        ),
                    )
                    .child(when(move || rebuild_msg.get().is_some(), move || {
                        view().flex_1().min_w(px(0.0)).child(
                            text(move || rebuild_msg.get().unwrap_or_default().to_string())
                                .text_size(px(13.0))
                                .text_color(move || theme().muted_foreground),
                        )
                    })),
                ),
        )
    });

    let intro_card = expand_card("软件简介", false, move || {
        view()
            .flex_col()
            .child(help_section(
                "科研工具集 - ResearchToolset",
                "基于 Rust + Tauri 的跨平台科研工具软件（Native Shell 重构版）",
            ))
            .child(help_section("项目简介", "目前软件的功能主要为科研经费管理，旨在帮助科研人员高效管理和追踪项目资金使用情况。\n\n后续将不断丰富功能模块，目标是形成一个功能多样的工具集。\n\n项目源于本人日常科研工作需要，利用VSCode+Cline+DeepSeek进行开发，项目代码还比较混乱，可能有很多重复代码和未知bug，未必适用于所有科研工作者，请谨慎使用。"))
            .child(help_section("主要功能", "- 经费追踪\n  用于项目实施阶段的经费执行情况追踪的工具\n\n  - 项目管理\n    - 添加、编辑、删除项目信息\n    - 支持多种项目类别（国家自然科学基金、国家重点研发计划等）\n    - 项目基本信息维护（项目编号、起止时间、总经费等）\n\n  - 预算管理\n    - 总预算管理\n    - 添加、编辑、删除年度预算信息\n    - 直观显示总预算及年度预算的预算额、支出额、结余额、执行率\n    - 总预算及年度预算执行情况统计，按类别、时间分布统计饼图\n\n  - 支出管理\n    - 添加、编辑、删除支出记录\n    - 支持批量导入支出信息\n    - 支持导入支出凭证\n    - 支出记录排序、筛选、导出\n\n- 预算编制\n  - 用于课题申请阶段的预算编制工具，功能开发中\n\n- 小工具\n  - 间接经费计算器\n\n- 更多功能待添加……"))
            .child(help_section("系统要求", "- 跨平台（Windows / macOS / Linux）"))
            .child(help_section("依赖项", "- Rust + Native Shell (nsh)\n- SQLite (rusqlite)"))
            .child(help_section("注意事项", "- 建议定期备份数据库文件\n- 批量导入数据时请使用系统提供的模板"))
            .child(help_section(
                "许可证",
                "ResearchToolset使用 GPLv3 许可证进行授权。\n\n版权所有 © 2025 by Likang1988.",
            ))
    });

    let help_card = expand_card("使用帮助", false, move || {
        view()
            .flex_col()
            .child(help_section("系统介绍", "科研项目经费管理系统是一个帮助科研人员高效管理项目经费的工具。\n系统提供项目管理、经费追踪等功能，让您轻松掌控项目资金使用情况。"))
            .child(help_section("功能指南", "1. 项目管理：\n   - 添加新项目：点击'添加项目'按钮，填写项目信息\n   - 编辑项目：选择项目后点击'编辑项目'按钮\n   - 删除项目：选择项目后点击'删除项目'按钮\n\n2. 经费管理：\n   - 点击项目列表中的'经费管理'按钮\n   - 可以添加、编辑、删除经费记录\n   - 支持批量导入支出记录"))
            .child(help_section("常见问题", "Q: 如何批量导入支出记录？\nA: 在经费管理页面点击'批量导入'按钮，选择Excel文件即可。\n\nQ: 如何查看项目支出明细？\nA: 在经费管理页面可以查看所有支出记录。\n\nQ: 如何导出经费报表？\nA: 目前正在开发导出功能，敬请期待。"))
    });

    let logs_card = expand_card("操作日志", false, move || {
        card_body(
            view()
                .flex_col()
                .gap_3()
                // 表单
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(filter_label("类型:"))
                        .child(facet_select(type_sel, "全部类型", type_opts))
                        .child(filter_label("动作:"))
                        .child(facet_select(action_sel, "全部动作", action_opts))
                        .child(filter_label("关键词:"))
                        .child(
                            input()
                                .value(move || kw_draft.get().to_string())
                                .placeholder("描述 / 相关信息")
                                .on_change(move |s: &str| kw_draft.set(s.to_string().into()))
                                .on_submit(move |_s: &str| do_query(kw_draft, kw))
                                .w(px(160.0)),
                        )
                        .child(ghost_like("查询", false, move || do_query(kw_draft, kw)))
                        .child(ghost_like("重置", false, move || {
                            do_reset(type_sel, action_sel, kw_draft, kw)
                        })),
                )
                // 清理结果
                .child(when(move || prune_msg.get().is_some(), move || {
                    view()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(move || theme().radius)
                        .bg(move || theme().muted)
                        .child(
                            text(move || prune_msg.get().unwrap_or_default().to_string())
                                .text_size(px(13.0))
                                .text_color(move || theme().muted_foreground),
                        )
                }))
                // 查询错误
                .child(when(move || log_error.get().is_some(), move || {
                    view()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(move || theme().radius)
                        .bg(move || theme().destructive)
                        .child(
                            text(move || log_error.get().unwrap_or_default().to_string())
                                .text_size(px(13.0))
                                .text_color(hsla(1.0, 1.0, 1.0, 1.0)),
                        )
                }))
                // 计数
                .child(
                    text(move || {
                        if log_error.get().is_some() {
                            String::new()
                        } else {
                            let t = total.get();
                            if t == 0 {
                                "没有符合条件的操作日志".to_string()
                            } else {
                                format!("共 {t} 条（最多显示 {LOG_LIMIT} 条）")
                            }
                        }
                    })
                    .text_size(px(12.5))
                    .text_color(move || theme().muted_foreground),
                )
                // 表头
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .pb(px(4.0))
                        .border_b(px(1.0))
                        .border_color(move || theme().border)
                        .child(log_head_cell("时间", 150.0))
                        .child(log_head_cell("类型", 64.0))
                        .child(log_head_cell("动作", 64.0))
                        .child(
                            text("描述")
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().muted_foreground)
                                .flex_1()
                                .min_w(px(120.0)),
                        )
                        .child(log_head_cell("详情", 220.0)),
                )
                // 数据行
                .child(each(
                    move || logs.get(),
                    |r: &LogRow| r.id,
                    move |row: ReadSignal<LogRow>, _idx: ReadSignal<usize>| {
                        let r = row.get();
                        let detail = if !r.new.is_empty() {
                            r.new.clone()
                        } else {
                            r.old.clone()
                        };
                        let rid = r.id;
                        view().flex_col().gap_1().child(
                            view()
                                .flex_row()
                                .gap_2()
                                .w_full()
                                .on_press(move || {
                                    expanded.update(|cur| {
                                        *cur = if *cur == Some(rid) { None } else { Some(rid) };
                                    });
                                })
                                .child(log_cell(r.time.to_string(), 150.0))
                                .child(log_cell(r.type_.to_string(), 64.0))
                                .child(log_cell(r.action.to_string(), 64.0))
                                .child(
                                    text(trunc(&r.desc, 40))
                                        .text_size(px(12.5))
                                        .text_color(move || theme().foreground)
                                        .flex_1()
                                        .min_w(px(120.0)),
                                )
                                .child(log_cell(trunc(&detail, 30), 220.0)),
                        )
                        .child(when(move || expanded.get() == Some(rid), move || {
                            let r2 = row.get();
                            view()
                                .flex_col()
                                .gap_1()
                                .pl(px(12.0))
                                .child(detail_block("旧数据 (old_data)", r2.old.to_string()))
                                .child(detail_block("新数据 (new_data)", r2.new.to_string()))
                                .child(when(move || !row.get().related.is_empty(), move || {
                                    text(format!("相关信息: {}", row.get().related))
                                        .text_size(px(12.0))
                                        .text_color(move || theme().muted_foreground)
                                        .flex_1()
                                        .min_w(px(0.0))
                                }))
                        }))
                    },
                ))
                // 清理按钮
                .child(
                    view().flex_row().justify_end().mt(px(4.0)).child(ghost_like(
                        if prune_busy.get() {
                            "清理中…"
                        } else {
                            "清理旧日志(180天前)"
                        },
                        prune_busy.get(),
                        move || do_prune(prune_busy, prune_msg),
                    )),
                ),
        )
    });

    // ── 组合：overflow scroll 容器 ──────────────────────────────────────────────
    scroll()
        .flex_1()
        .px(px(20.0))
        .py(px(16.0))
        .child(
            view()
                .flex_col()
                .gap_3()
                .w_full()
                .min_w(px(0.0))
                .child(appearance_card)
                .child(database_card)
                .child(maint_card)
                .child(intro_card)
                .child(help_card)
                .child(logs_card)
                .child(spacer_footer()),
        )
}
