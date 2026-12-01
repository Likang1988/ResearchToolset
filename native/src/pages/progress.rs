//! 项目进度：甘特图（原生简化版，取代旧页 jQueryGantt iframe）。
//!
//! 结构：工具栏（项目下拉 + 任务操作 + 整单保存/导出）→ 左任务表 + 右时间轴 canvas。
//! 数据：`services::project::list_projects` 出项目；`gantt::load_gantt_data` 出任务；
//! 新增/编辑/删除只改本页工作副本 [`Draft`]，「保存」调 `gantt::save_gantt_data`
//! （整单事务：删除 + upsert + 依赖全量重建 + 父任务进度重算，返回临时 id→持久 id 映射），
//! 「清空全部任务」调 `gantt::clear_project_gantt`（alert_dialog 二次确认）。
//! 导出调 `gantt::export_gantt_file`（core 按扩展名分派 xlsx / json / csv / txt；
//! JSON 通道即 core 内 `serde_json::to_string_pretty`，本壳不另引 serde_json 依赖）。
//!
//! 取舍（原生简化）：
//! - **不做拖拽排期**：旧页靠 jQueryGantt 自绘拖拽；canvas 侧要自写手势
//!   （`on_responder_move` 拖动 → 反算日期 → 实时重绘 + 脏标记；命中判定可用
//!   `Painter::is_point_in_path`），本轮按需求用表单改开始日期/工期代替。TODO(drag)
//! - 折叠（collapsed）、资源/角色、进度按工时（progressByWorklog）不暴露；
//!   `has_child` 由「下一行层级更深」推导（旧页由前端树给出）。
//! - 依赖只支持 FS（core 表里 type 亦恒为 FS）。
//! - 无脏守卫：切项目 / 重载 / 清空会直接丢弃未保存的工作副本。TODO(dirty-guard)
//! - 无导入 JSON、无行上下移：`order` = 表内顺序 = 保存时的数组下标。TODO(reorder)

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use chrono::{Datelike, Local, NaiveDate, Utc};
use nsh_base::{alert_dialog, button, dialog, input, theme};
use nsh_core::canvas::{CanvasTextAlign, CanvasTextBaseline};
use nsh_core::file_dialog::{FileFilter, SaveDialog};
use nsh_core::prelude::*;
use research_toolset_core::services::gantt::{self, GanttProjectData, GanttTaskDto};
use research_toolset_core::services::project;

use crate::{state, ui};

// ───────────────────────────── 常量（行高统一 = 表与画布对齐的基准） ─────────────────────────────

/// 任务行高：左表每行与画布每行同值。
const ROW_H: f32 = 30.0;
/// 时间轴刻度带高度（左表表头同高，故行对齐）。
const AXIS_H: f32 = 30.0;
/// 左侧任务表总宽。
const LEFT_W: f32 = 452.0;
/// 条形高。
const BAR_H: f32 = 14.0;
/// 画布左右留白。
const PAD_X: f32 = 10.0;
/// 每级分组缩进（左表名称列）。
const INDENT: f32 = 14.0;
const DAY_MS: i64 = 86_400_000;
/// 刻度标签最小水平间距（太密则隔个显示）。
const LABEL_MIN_PX: f32 = 58.0;

// ───────────────────────────── 时间工具（DTO 用毫秒时间戳，表单用 YYYY-MM-DD） ─────────────────────────────

fn date_to_ms(s: &str) -> Option<i64> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d")
        .ok()?
        .and_hms_opt(0, 0, 0)
        .map(|dt| dt.and_utc().timestamp_millis())
}

fn ymd_ms(y: i32, m: u32, d: u32) -> Option<i64> {
    NaiveDate::from_ymd_opt(y, m, d)?
        .and_hms_opt(0, 0, 0)
        .map(|dt| dt.and_utc().timestamp_millis())
}

fn date_of(ms: i64) -> NaiveDate {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| d.date_naive())
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(1970, 1, 1).unwrap())
}

fn ms_to_date(ms: i64) -> String {
    let d = date_of(ms);
    format!("{}-{:02}-{:02}", d.year(), d.month(), d.day())
}

fn today_ms() -> i64 {
    let d = Utc::now().naive_utc().date();
    ymd_ms(d.year(), d.month(), d.day()).unwrap_or(0)
}

fn stamp() -> String {
    Local::now().format("%Y%m%d_%H%M%S").to_string()
}

// ───────────────────────────── 工作副本 ─────────────────────────────

/// 页面本地状态。非响应式（用 `rev` 信号驱动重绘），因为 `GanttTaskDto` 没有
/// `PartialEq`，进不了 `signal()`/`each()`。
#[derive(Default)]
struct Store {
    /// 已加载数据的项目 id。
    loaded: Option<i64>,
    /// 行顺序：左表与画布共用这一份顺序。
    tasks: Vec<GanttTaskDto>,
    /// 待删除的持久 gantt_id（保存时进 `deletedTaskIds`；tmp_ 任务直接移出）。
    deleted: Vec<String>,
    /// 选中行（存 id，避免删除后索引漂移）。
    selected: Option<String>,
    /// 有未保存修改。
    dirty: bool,
    /// 临时 id 计数。
    tmp: i64,
}

/// 整单保存要交给 core 的载荷：补齐 `has_child`（下一行层级更深即为父）。
fn payload_of(s: &Store) -> GanttProjectData {
    let tasks = s
        .tasks
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut t = t.clone();
            t.has_child = s.tasks.get(i + 1).is_some_and(|n| n.level > t.level);
            t
        })
        .collect();
    GanttProjectData {
        tasks,
        selected_row: 0,
        deleted_task_ids: s.deleted.clone(),
        resources: vec![],
        roles: vec![],
        can_write: true,
        can_delete: true,
        can_write_on_parent: true,
        can_add: true,
    }
}

#[derive(Clone, Default)]
struct Draft(Rc<RefCell<Store>>);

impl Draft {
    fn new() -> Self {
        Self::default()
    }

    fn rows(&self) -> Vec<GanttTaskDto> {
        self.0.borrow().tasks.clone()
    }

    fn selected_id(&self) -> Option<String> {
        self.0.borrow().selected.clone()
    }

    fn loaded_project(&self) -> Option<i64> {
        self.0.borrow().loaded
    }

    fn is_dirty(&self) -> bool {
        self.0.borrow().dirty
    }

    /// 未保存改动数（删除 + 变更）。
    fn pending(&self) -> usize {
        let s = self.0.borrow();
        s.deleted.len()
    }

    fn next_tmp_id(&self) -> String {
        let mut s = self.0.borrow_mut();
        s.tmp += 1;
        format!("tmp_{}", s.tmp)
    }

    /// 用数据库数据重置工作副本（保留仍存在的选中行）。
    fn reset(&self, loaded: Option<i64>, tasks: Vec<GanttTaskDto>) {
        let mut s = self.0.borrow_mut();
        let keep = s.selected.clone();
        let selected = keep
            .filter(|id| tasks.iter().any(|t| &t.id == id))
            .or_else(|| tasks.first().map(|t| t.id.clone()));
        s.loaded = loaded;
        s.tasks = tasks;
        s.selected = selected;
        s.deleted.clear();
        s.dirty = false;
    }

    fn select(&self, id: Option<String>) {
        self.0.borrow_mut().selected = id;
    }

    fn upsert(&self, task: GanttTaskDto) {
        let mut s = self.0.borrow_mut();
        s.dirty = true;
        match s.tasks.iter().position(|t| t.id == task.id) {
            Some(pos) => s.tasks[pos] = task,
            None => s.tasks.push(task),
        }
    }

    /// 从工作副本移除选中行；持久 id 记入待删。
    fn remove_selected(&self) -> bool {
        let mut s = self.0.borrow_mut();
        let Some(id) = s.selected.clone() else {
            return false;
        };
        s.tasks.retain(|t| t.id != id);
        for t in s.tasks.iter_mut() {
            if t.depends.is_empty() {
                continue;
            }
            t.depends = split_depends(&t.depends)
                .into_iter()
                .filter(|p| *p != id.as_str())
                .collect::<Vec<_>>()
                .join(",");
        }
        if !id.starts_with("tmp_") && !s.deleted.contains(&id) {
            s.deleted.push(id);
        }
        s.selected = s.tasks.first().map(|t| t.id.clone());
        s.dirty = true;
        true
    }

    fn payload(&self) -> GanttProjectData {
        payload_of(&self.0.borrow())
    }

    /// 保存后把 core 返回的临时 id→持久 id 映射写回副本（含依赖串里的前驱）。
    fn apply_id_map(&self, map: &HashMap<String, String>) {
        let mut s = self.0.borrow_mut();
        for t in s.tasks.iter_mut() {
            if let Some(new) = map.get(&t.id) {
                t.id = new.clone();
            }
        }
        for t in s.tasks.iter_mut() {
            if t.depends.is_empty() {
                continue;
            }
            let parts: Vec<String> = split_depends(&t.depends)
                .into_iter()
                .map(|p| map.get(p).cloned().unwrap_or_else(|| p.to_string()))
                .collect();
            t.depends = parts.join(",");
        }
        let renamed = s
            .selected
            .as_ref()
            .and_then(|id| map.get(id))
            .cloned();
        if let Some(new) = renamed {
            s.selected = Some(new);
        }
    }
}

fn split_depends(s: &str) -> Vec<&str> {
    s.split(',').map(|p| p.trim()).filter(|p| !p.is_empty()).collect()
}

fn bump(rev: Signal<u64>) {
    rev.update(|v| *v += 1);
}

// ───────────────────────────── 表单状态 ─────────────────────────────

#[derive(Clone)]
struct Form {
    open: Signal<bool>,
    /// 被编辑任务的 id；`None` = 新增。
    editing: Signal<Option<String>>,
    name: Signal<String>,
    code: Signal<String>,
    start: Signal<String>,
    duration: Signal<String>,
    progress: Signal<String>,
    level: Signal<String>,
    status: Signal<String>,
    responsible: Signal<String>,
    description: Signal<String>,
    milestone: Signal<bool>,
    /// 勾选的前驱 gantt_id。
    depends: Signal<Vec<String>>,
    /// 依赖多选候选：(id, 名称)，已排除自身。
    candidates: Signal<Vec<(String, String)>>,
    error: Signal<Option<SharedString>>,
}

impl Form {
    fn new() -> Self {
        Form {
            open: signal(false),
            editing: signal(Option::<String>::None),
            name: signal(String::new()),
            code: signal(String::new()),
            start: signal(String::new()),
            duration: signal("10".into()),
            progress: signal("0".into()),
            level: signal("0".into()),
            status: signal("STATUS_ACTIVE".into()),
            responsible: signal(String::new()),
            description: signal(String::new()),
            milestone: signal(false),
            depends: signal(Vec::new()),
            candidates: signal(Vec::new()),
            error: signal(Option::<SharedString>::None),
        }
    }

    /// 打开表单；`task = None` 为新增。
    fn open_for(&self, task: Option<&GanttTaskDto>, rows: &[GanttTaskDto]) {
        self.error.set(None);
        let me_id = task.map(|t| t.id.clone());
        let cands: Vec<(String, String)> = rows
            .iter()
            .filter(|t| Some(&t.id) != me_id.as_ref())
            .map(|t| (t.id.clone(), t.name.clone()))
            .collect();
        self.candidates.set(cands);
        match task {
            Some(t) => {
                self.editing.set(Some(t.id.clone()));
                self.name.set(t.name.clone());
                self.code.set(t.code.clone().unwrap_or_default());
                self.start
                    .set(t.start.map(ms_to_date).unwrap_or_else(|| ms_to_date(today_ms())));
                let milestone = t.start_is_milestone || t.end_is_milestone;
                self.milestone.set(milestone);
                self.duration
                    .set(t.duration.unwrap_or(0).max(0).to_string());
                self.progress.set(format!("{}", t.progress));
                self.level.set(t.level.to_string());
                self.status
                    .set(t.status.clone().unwrap_or_else(|| "STATUS_ACTIVE".into()));
                self.responsible
                    .set(t.responsible.clone().unwrap_or_default());
                self.description
                    .set(t.description.clone().unwrap_or_default());
                self.depends
                    .set(split_depends(&t.depends).into_iter().map(str::to_string).collect());
            }
            None => {
                let level = rows
                    .last()
                    .map(|t| t.level.min(5))
                    .unwrap_or(0);
                self.editing.set(None);
                self.name.set(String::new());
                self.code.set(String::new());
                self.start.set(ms_to_date(today_ms()));
                self.milestone.set(false);
                self.duration.set("10".into());
                self.progress.set("0".into());
                self.level.set(level.to_string());
                self.status.set("STATUS_ACTIVE".into());
                self.responsible.set(String::new());
                self.description.set(String::new());
                self.depends.set(Vec::new());
            }
        }
        self.open.set(true);
    }

    /// 校验并落进工作副本；返回错误消息（`None` = 已提交）。
    fn commit(&self, draft: &Draft) -> Option<String> {
        let name = self.name.get().trim().to_string();
        if name.is_empty() {
            return Some("任务名称不能为空".into());
        }
        let Some(start) = date_to_ms(&self.start.get()) else {
            return Some("开始日期格式应为 YYYY-MM-DD".into());
        };
        let milestone = self.milestone.get();
        let duration = if milestone {
            0
        } else {
            self.duration
                .get()
                .trim()
                .parse::<i64>()
                .unwrap_or(1)
                .clamp(0, 3650)
        };
        let progress = self
            .progress
            .get()
            .trim()
            .parse::<f64>()
            .unwrap_or(0.0)
            .clamp(0.0, 100.0);
        let level = self
            .level
            .get()
            .trim()
            .parse::<i64>()
            .unwrap_or(0)
            .clamp(0, 6);
        let code = {
            let c = self.code.get().trim().to_string();
            (!c.is_empty()).then_some(c)
        };
        let status = {
            let c = self.status.get().trim().to_string();
            (!c.is_empty()).then_some(c)
        };
        let responsible = {
            let c = self.responsible.get().trim().to_string();
            (!c.is_empty()).then_some(c)
        };
        let description = {
            let c = self.description.get().trim().to_string();
            (!c.is_empty()).then_some(c)
        };
        let depends = self.depends.get().join(",");
        let id = self
            .editing
            .get()
            .unwrap_or_else(|| draft.next_tmp_id());
        let end = start + if milestone { 0 } else { duration * DAY_MS };
        draft.upsert(GanttTaskDto {
            id,
            name,
            progress,
            progress_by_worklog: false,
            relevance: 0,
            ty: String::new(),
            type_id: String::new(),
            description,
            code,
            level,
            status,
            depends,
            can_write: true,
            start: Some(start),
            duration: Some(duration),
            end: Some(end),
            start_is_milestone: milestone,
            end_is_milestone: milestone,
            collapsed: false,
            assigs: vec![],
            has_child: false,
            responsible,
        });
        None
    }
}

// ───────────────────────────── 时间轴绘制（nsh_core canvas / Painter） ─────────────────────────────

/// 时间范围 = 任务 min(start) ~ max(end)，两端各留 ~6% 余量；无数据时给今日前后。
fn time_range(tasks: &[GanttTaskDto]) -> (i64, i64) {
    let mut lo: Option<i64> = None;
    let mut hi: Option<i64> = None;
    for t in tasks {
        if let Some(s) = t.start {
            lo = Some(lo.map_or(s, |v| v.min(s)));
        }
        let e = t
            .end
            .or_else(|| t.start.map(|s| s + t.duration.unwrap_or(1).max(0) * DAY_MS));
        if let Some(e) = e {
            hi = Some(hi.map_or(e, |v| v.max(e)));
        }
    }
    let (a, b) = match (lo, hi) {
        (Some(a), Some(b)) if b > a => (a, b),
        (Some(a), Some(_)) => (a - 7 * DAY_MS, a + 7 * DAY_MS),
        _ => {
            let n = today_ms();
            (n - 14 * DAY_MS, n + 46 * DAY_MS)
        }
    };
    let span = (b - a).max(DAY_MS);
    (a - span / 16, b + span / 16)
}

/// 刻度：>150 天按月，>40 天按周（周一），否则按天。项 = (毫秒, 标签, 是否主刻度)。
fn make_ticks(lo: i64, hi: i64) -> Vec<(i64, String, bool)> {
    let days = (hi - lo) / DAY_MS;
    let mut out: Vec<(i64, String, bool)> = Vec::new();
    if days > 150 {
        let d = date_of(lo);
        let (mut y, mut m) = if d.day() > 1 {
            (d.year(), d.month() + 1)
        } else {
            (d.year(), d.month())
        };
        let mut guard = 0;
        while guard < 240 {
            guard += 1;
            let Some(ms) = ymd_ms(y, m, 1) else { break };
            if ms > hi {
                break;
            }
            out.push((ms, format!("{y}-{m:02}"), true));
            m += 1;
            if m > 12 {
                m = 1;
                y += 1;
            }
        }
    } else {
        let weekly = days > 40;
        let mut ms = lo.div_euclid(DAY_MS) * DAY_MS;
        let mut guard = 0;
        while guard < 400 {
            guard += 1;
            if ms > hi {
                break;
            }
            let d = date_of(ms);
            let is_start = !weekly || d.weekday().num_days_from_monday() == 0;
            if is_start {
                out.push((ms, format!("{:02}-{:02}", d.month(), d.day()), !weekly));
            }
            ms += DAY_MS;
        }
    }
    out
}

/// 画一帧时间轴：底色/网格/刻度 + 行带 + 条形（分组条、普通条+进度、里程碑菱形）
/// + 依赖折线 + 今日线。坐标 = 画布左上角，点为单位。
fn paint_timeline(w: f32, h: f32, tasks: &[GanttTaskDto], selected: Option<&str>) -> Painter {
    let th = theme();
    let c_bg = color(th.card);
    let c_axis_bg = color(th.muted.opacity(0.35));
    let c_grid = color(th.border);
    let c_grid_minor = color(th.border.opacity(0.45));
    let c_text = color(th.muted_foreground);
    let c_fg = color(th.foreground);
    let c_sel = color(th.accent.opacity(0.7));
    let c_zebra = color(th.muted.opacity(0.22));
    let c_bar = color(th.muted);
    let c_prog = color(th.primary);
    let c_group = color(th.muted_foreground.opacity(0.8));
    let c_ms = color(th.chart_3);
    let c_dep = color(th.muted_foreground.opacity(0.5));
    let c_today = color(th.destructive.opacity(0.85));

    let (lo, hi) = time_range(tasks);
    let usable = (w - PAD_X * 2.0).max(24.0);
    let span = (hi - lo).max(1) as f32;
    let x_of = |ms: i64| PAD_X + (ms - lo) as f32 / span * usable;

    let mut p = Painter::new().fill_color(c_bg).fill_rect(0.0, 0.0, w, h);
    // 刻度带底
    p = p.fill_color(c_axis_bg).fill_rect(0.0, 0.0, w, AXIS_H);

    // 竖网格 + 标签（按最小间距隔个显示，防重叠）
    let ticks = make_ticks(lo, hi);
    let px_per_tick = if ticks.len() > 1 {
        usable / (ticks.len() - 1) as f32
    } else {
        LABEL_MIN_PX
    };
    let label_every = (LABEL_MIN_PX / px_per_tick.max(1.0)).ceil() as usize;
    let label_every = label_every.max(1);
    p = p.line_width(1.0);
    for (i, (ms, label, major)) in ticks.iter().enumerate() {
        let x = x_of(*ms).round();
        p = p
            .stroke_color(if *major { c_grid } else { c_grid_minor })
            .begin_path()
            .move_to(x, AXIS_H)
            .line_to(x, h)
            .stroke();
        if i % label_every == 0 {
            p = p
                .fill_color(c_text)
                .font("11px sans-serif")
                .text_align(CanvasTextAlign::Center)
                .text_baseline(CanvasTextBaseline::Middle)
                .fill_text(label, x, AXIS_H * 0.5);
        }
    }
    // 刻度带下沿
    p = p
        .stroke_color(c_grid)
        .line_width(1.0)
        .begin_path()
        .move_to(0.0, AXIS_H)
        .line_to(w, AXIS_H)
        .stroke();

    if tasks.is_empty() {
        p = p
            .fill_color(c_text)
            .font("13px sans-serif")
            .text_align(CanvasTextAlign::Center)
            .text_baseline(CanvasTextBaseline::Middle)
            .fill_text("暂无任务：点右上「新增任务」开始排期", w * 0.5, AXIS_H + 28.0);
        return p;
    }

    // 行（与左表同一顺序、同一 ROW_H）
    for (i, t) in tasks.iter().enumerate() {
        let y0 = AXIS_H + i as f32 * ROW_H;
        let cy = y0 + ROW_H * 0.5;
        let is_sel = selected.is_some_and(|s| s == t.id.as_str());
        if is_sel {
            p = p.fill_color(c_sel).fill_rect(0.0, y0, w, ROW_H);
        } else if i % 2 == 1 {
            p = p.fill_color(c_zebra).fill_rect(0.0, y0, w, ROW_H);
        }
        p = p
            .stroke_color(c_grid_minor)
            .line_width(1.0)
            .begin_path()
            .move_to(0.0, y0 + ROW_H)
            .line_to(w, y0 + ROW_H)
            .stroke();

        let Some(start) = t.start else { continue };
        let end = t
            .end
            .unwrap_or(start + t.duration.unwrap_or(1).max(0) * DAY_MS);
        let milestone = t.start_is_milestone || t.end_is_milestone;
        if milestone {
            // 里程碑：菱形（endIsMilestone 落在结束日，否则开始日）
            let at = if t.end_is_milestone { end } else { start };
            let x = x_of(at);
            let r = 6.5_f32;
            p = p
                .begin_path()
                .move_to(x, cy - r)
                .line_to(x + r, cy)
                .line_to(x, cy + r)
                .line_to(x - r, cy)
                .close_path()
                .fill_color(c_ms)
                .fill()
                .stroke_color(c_fg.opacity(0.6))
                .line_width(1.0)
                .stroke();
        } else if t.has_child {
            // 分组/父任务：细实条
            let x0 = x_of(start).max(PAD_X);
            let x1 = x_of(end).min(w - PAD_X);
            p = p
                .fill_color(c_group)
                .fill_rect(x0, cy - 3.0, (x1 - x0).max(2.0), 6.0);
        } else {
            let x0 = x_of(start);
            let x1 = x_of(end);
            let bw = (x1 - x0).max(2.0);
            let y = cy - BAR_H * 0.5;
            p = p.fill_color(c_bar).fill_rect(x0, y, bw, BAR_H);
            let prog = (t.progress.clamp(0.0, 100.0) as f32 / 100.0) * bw;
            if prog > 0.5 {
                p = p.fill_color(c_prog).fill_rect(x0, y, prog, BAR_H);
            }
            if bw > 30.0 {
                p = p
                    .fill_color(c_text)
                    .font("10px sans-serif")
                    .text_align(CanvasTextAlign::Left)
                    .text_baseline(CanvasTextBaseline::Middle)
                    .fill_text(&format!("{}%", t.progress as i32), x1 + 4.0, cy);
            }
        }
    }

    // 依赖折线（FS：前驱结束 → 后继开始），画在条之上
    let by_id: HashMap<&str, (usize, &GanttTaskDto)> = tasks
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), (i, t)))
        .collect();
    p = p.line_width(1.0).stroke_color(c_dep);
    for (i, t) in tasks.iter().enumerate() {
        if t.depends.is_empty() {
            continue;
        }
        let Some(to_start) = t.start else { continue };
        let ty = AXIS_H + i as f32 * ROW_H + ROW_H * 0.5;
        for pred in split_depends(&t.depends) {
            let Some(&(pi, pt)) = by_id.get(pred) else {
                continue;
            };
            let Some(from_ms) = pt.end.or(pt.start) else {
                continue;
            };
            let fx = x_of(from_ms);
            let fy = AXIS_H + pi as f32 * ROW_H + ROW_H * 0.5;
            let tx = x_of(to_start);
            let mid = fx + 9.0;
            p = p
                .begin_path()
                .move_to(fx, fy)
                .line_to(mid, fy)
                .line_to(mid, ty)
                .line_to(tx - 4.0, ty)
                .stroke()
                .fill_color(c_dep)
                .begin_path()
                .move_to(tx, ty)
                .line_to(tx - 5.0, ty - 3.0)
                .line_to(tx - 5.0, ty + 3.0)
                .close_path()
                .fill();
        }
    }

    // 今日线
    let today = today_ms();
    if today > lo && today < hi {
        let x = x_of(today);
        p = p
            .stroke_color(c_today)
            .line_width(1.0)
            .line_dash(&[Points(4.0), Points(3.0)])
            .begin_path()
            .move_to(x, 0.0)
            .line_to(x, h)
            .stroke()
            .line_dash(&[]);
    }
    p
}

// ───────────────────────────── 左任务表 ─────────────────────────────

/// 单元格：固定宽、不收缩、超宽裁掉。
fn cell_text(value: String, width: f32, pad_left: f32) -> View {
    view()
        .w(px(width))
        .flex_shrink(0.0)
        .overflow_hidden()
        .pl(px(pad_left))
        .pr(px(4.0))
        .items_center()
        .child(
            text(value)
                .text_size(px(12.5))
                .text_color(move || theme().foreground),
        )
}

fn header_row() -> impl IntoElement {
    // 名称列宽 = LEFT_W − 其余五列之和（308），与行内单元格同宽保证列对齐
    let cols = [
        ("任务名称", LEFT_W - 308.0, 8.0),
        ("开始", 82.0, 4.0),
        ("工期", 44.0, 4.0),
        ("进度%", 48.0, 4.0),
        ("里程碑", 42.0, 4.0),
        ("依赖", 92.0, 4.0),
    ];
    view()
        .flex_row()
        .items_center()
        .h(px(AXIS_H))
        .flex_shrink(0.0)
        .bg(move || theme().muted)
        .border_b(px(1.0))
        .border_color(move || theme().border)
        .child(cols.map(|(t, w, pl)| {
            view()
                .w(px(w))
                .flex_shrink(0.0)
                .pl(px(pl))
                .overflow_hidden()
                .child(
                    text(t)
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground),
                )
                .into_element()
        }))
}

/// 任务表（含表头）。整块用 `dynamic` 重建：数据在 `Draft`（无 PartialEq），
/// 行顺序与画布完全一致，行高同为 ROW_H。
fn task_table(draft: Draft, rev: Signal<u64>) -> AnyElement {
    dynamic(move || {
        let _ = rev.get();
        let rows = draft.rows();
        let sel = draft.selected_id();
        let names: HashMap<&str, &str> =
            rows.iter().map(|t| (t.id.as_str(), t.name.as_str())).collect();
        let mut out: Vec<AnyElement> = Vec::with_capacity(rows.len() + 1);
        out.push(header_row().into_element());
        for t in rows.iter() {
            let is_sel = sel.as_deref() == Some(t.id.as_str());
            let depends: String = split_depends(&t.depends)
                .into_iter()
                .map(|p| names.get(p).copied().unwrap_or(p))
                .collect::<Vec<_>>()
                .join("、");
            let milestone = if t.start_is_milestone || t.end_is_milestone {
                "◆"
            } else {
                ""
            };
            let indent = t.level.max(0) as f32 * INDENT;
            let dur = if t.start_is_milestone || t.end_is_milestone {
                "—".to_string()
            } else {
                t.duration.unwrap_or(0).to_string()
            };
            let d = draft.clone();
            let id = t.id.clone();
            out.push(
                view()
                    .flex_row()
                    .items_center()
                    .h(px(ROW_H))
                    .flex_shrink(0.0)
                    .bg(if is_sel {
                        theme().accent
                    } else {
                        theme().card
                    })
                    .border_b(px(1.0))
                    .border_color(move || theme().border)
                    .hover(|s| s.bg(move || theme().accent))
                    .on_press(move || {
                        d.select(Some(id.clone()));
                        bump(rev);
                    })
                    .child(
                        view()
                            .w(px(LEFT_W - 308.0))
                            .flex_shrink(0.0)
                            .overflow_hidden()
                            .items_center()
                            .pl(px(8.0 + indent))
                            .pr(px(4.0))
                            .child(
                                text(t.name.clone())
                                    .text_size(px(12.5))
                                    .font_weight(if t.has_child {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(move || theme().foreground),
                            ),
                    )
                    .child(cell_text(
                        t.start.map(ms_to_date).unwrap_or_else(|| "—".into()),
                        82.0,
                        4.0,
                    ))
                    .child(cell_text(dur, 44.0, 4.0))
                    .child(cell_text(format!("{}%", t.progress as i32), 48.0, 4.0))
                    .child(cell_text(milestone.to_string(), 42.0, 4.0))
                    .child(cell_text(depends, 92.0, 4.0))
                    .into_element(),
            );
        }
        out
    })
}

// ───────────────────────────── 时间轴（canvas 元素） ─────────────────────────────

/// 时间轴：`dynamic` 外层负责按行数改画布高（`.h()` 用具体值更稳），
/// `canvas(move || ..)` 内层负责重绘；`on_layout` 回读宽度（整数化避免抖动回环）。
fn timeline(draft: Draft, rev: Signal<u64>, cw: Signal<f32>) -> AnyElement {
    dynamic(move || {
        let _ = rev.get();
        let rows = draft.rows();
        let sel = draft.selected_id();
        let h = AXIS_H + ROW_H * rows.len().max(1) as f32;
        let w = cw.get().max(120.0);
        canvas(move || paint_timeline(w, h, &rows, sel.as_deref()))
            .flex_1()
            .min_w(px(0.0))
            .h(px(h))
            .on_layout(move |frame: &Bounds<Points>| cw.set(frame.size.width.0.round()))
            .into_element()
    })
}

// ───────────────────────────── 依赖多选（任务名点击切换） ─────────────────────────────

fn dep_picker(form: Form) -> AnyElement {
    dynamic(move || {
        let cands = form.candidates.get();
        let body = if cands.is_empty() {
            view()
                .px_2()
                .py_2()
                .child(
                    text("（暂无其它任务可依赖）")
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground),
                )
                .into_element()
        } else {
            view()
                .flex_col()
                .child(cands.iter().cloned().map(|(id, label)| {
                    let f = form.clone();
                    let on = {
                        let f2 = form.clone();
                        let id2 = id.clone();
                        move || f2.depends.get().iter().any(|d| d == &id2)
                    };
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .rounded(px(4.0))
                        .hover(|s| s.bg(move || theme().accent))
                        .on_press(move || {
                            let cur = f.depends.get();
                            let next: Vec<String> = if cur.iter().any(|d| d == &id) {
                                cur.into_iter().filter(|d| d != &id).collect()
                            } else {
                                cur.into_iter().chain(std::iter::once(id.clone())).collect()
                            };
                            f.depends.set(next);
                        })
                        .child(
                            view()
                                .w(px(14.0))
                                .h(px(14.0))
                                .flex_shrink(0.0)
                                .rounded(px(3.0))
                                .border(px(1.5))
                                .border_color(move || theme().border)
                                .bg(move || {
                                    if on() {
                                        theme().primary
                                    } else {
                                        theme().input
                                    }
                                }),
                        )
                        .child(
                            text(label)
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(12.5))
                                .text_color(move || theme().foreground),
                        )
                        .into_element()
                }))
                .into_element()
        };
        view()
            .flex_col()
            .max_h(px(140.0))
            .rounded(px(4.0))
            .border(px(1.0))
            .border_color(move || theme().border)
            .bg(move || theme().background)
            .py_1()
            .child(scroll().flex_1().min_h(px(0.0)).child(body))
    })
}

/// 表单里的一行文本输入。
fn field(value: Signal<String>, placeholder: &'static str) -> impl IntoElement {
    input()
        .value(value)
        .placeholder(placeholder)
        .on_change(move |t: &str| value.set(t.to_string()))
        .text_size(px(13.0))
        .px_2()
        .h(px(30.0))
        .bg(move || theme().input)
        .text_color(move || theme().foreground)
        .border(px(1.0))
        .border_color(move || theme().border)
        .rounded(px(4.0))
}

fn checkbox_row(label: &'static str, on: Signal<bool>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(30.0))
        .on_press(move || on.update(|v| *v = !*v))
        .child(
            view()
                .w(px(16.0))
                .h(px(16.0))
                .flex_shrink(0.0)
                .rounded(px(3.0))
                .border(px(1.5))
                .border_color(move || theme().border)
                .bg(move || {
                    if on.get() {
                        theme().primary
                    } else {
                        theme().input
                    }
                }),
        )
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
}

/// 新增/编辑任务的 Modal 表单（`nsh_base::dialog`，本壳自绘背板与卡片）。
fn task_dialog(form: Form, draft: Draft, rev: Signal<u64>, status: Signal<SharedString>) -> If {
    when(form.open, move || {
        let f = form.clone();
        // nsh_base::dialog：原生弹层层（覆盖一切，含标题栏）；样式给到 popup 本身，
        // 背板与卡片是自己塞的子 view。Escape / 点背板 → on_cancel 撤下。
        dialog()
            .label("任务表单")
            .on_cancel({
                let f2 = form.clone();
                move || f2.open.set(false)
            })
            .flex_1()
            .items_center()
            .justify_center()
            .child(
                // 背板：点它关
                view()
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x00000066))
                    .on_press({
                        let f2 = form.clone();
                        move || f2.open.set(false)
                    }),
            )
            .child(
                view()
                    .w(px(660.0))
                    .max_h(px(560.0))
                    .gap_3()
                    .p_5()
                    .rounded(px(10.0))
                    .bg(move || theme().card)
                    .text_color(move || theme().card_foreground)
                    .border(px(1.0))
                    .border_color(move || theme().border)
                    .child(
                        text(move || {
                            if f.editing.get().is_some() {
                                "编辑任务"
                            } else {
                                "新增任务"
                            }
                        })
                        .text_size(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        view()
                            .flex_row()
                            .gap_4()
                            .min_h(px(0.0))
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .gap_2()
                                    .child(ui::form_row("名称 *", field(f.name, "任务名称")))
                                    .child(ui::form_row("开始日期 *", field(f.start, "YYYY-MM-DD")))
                                    .child(ui::form_row("工期(天)", field(f.duration, "10")))
                                    .child(ui::form_row("进度%", field(f.progress, "0")))
                                    .child(checkbox_row("里程碑", f.milestone)),
                            )
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .gap_2()
                                    .child(ui::form_row("层级(分组缩进)", field(f.level, "0")))
                                    .child(ui::form_row("编号", field(f.code, "T1")))
                                    .child(ui::form_row("状态", field(f.status, "STATUS_ACTIVE")))
                                    .child(ui::form_row("负责人", field(f.responsible, "")))
                                    .child(ui::form_row("描述", field(f.description, ""))),
                            ),
                    )
                    .child(ui::form_row("依赖任务（点击勾选前驱）", dep_picker(f.clone())))
                    .child(dynamic(move || match f.error.get() {
                        Some(msg) => vec![text(msg)
                            .text_size(px(12.5))
                            .text_color(move || theme().destructive)
                            .into_element()],
                        None => vec![],
                    }))
                    .child(
                        view()
                            .flex_row()
                            .gap_2()
                            .justify_end()
                            .child(ui::ghost_button("取消", {
                                let f2 = form.clone();
                                move || f2.open.set(false)
                            }))
                            .child(ui::primary_button("确定", {
                                let d = draft.clone();
                                move || match f.commit(&d) {
                                    Some(msg) => f.error.set(Some(msg.into())),
                                    None => {
                                        f.open.set(false);
                                        bump(rev);
                                        status.set("已修改，未保存：记得点「保存」".into());
                                    }
                                }
                            })),
                    ),
            )
    })
}

// ───────────────────────────── 项目下拉（自绘，不用 base select） ─────────────────────────────

fn project_picker(
    projects: Memo<Vec<(i64, String)>>,
    pid: Signal<Option<i64>>,
    open: Signal<bool>,
) -> impl IntoElement {
    let label = {
        let p = projects;
        move || -> String {
            let list = p.get();
            match pid.get().and_then(|id| list.iter().find(|(i, _)| *i == id)) {
                Some((_, name)) => name.clone(),
                None => "（暂无项目）".to_string(),
            }
        }
    };
    view()
        .relative()
        .w(px(280.0))
        .flex_shrink(0.0)
        .child(
            button()
                .h(px(32.0))
                .px_3()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .rounded(px(6.0))
                .bg(move || theme().secondary)
                .border(px(1.0))
                .border_color(move || theme().border)
                .active(|s| s.opacity(0.85))
                .on_press(move || open.update(|v| *v = !*v))
                .child(
                    text(label.clone())
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.5)),
                )
                .child(
                    text("▾")
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(when(open, move || {
            let list = projects.get();
            let cur = pid.get();
            view()
                .absolute()
                .top(px(36.0))
                .left(px(0.0))
                .z_index(30)
                .w(px(280.0))
                .max_h(px(320.0))
                .rounded(px(8.0))
                .overflow_hidden()
                .bg(move || theme().card)
                .border(px(1.0))
                .border_color(move || theme().border)
                .child(scroll().flex_1().min_h(px(0.0)).child(
                    view().flex_col().child(list.iter().map(|(id, name)| {
                        let p = pid;
                        let o = open;
                        let id = *id;
                        let name = name.clone();
                        let chosen = cur == Some(id);
                        button()
                            .h(px(34.0))
                            .px_3()
                            .flex_row()
                            .items_center()
                            .w_full()
                            .bg(if chosen {
                                theme().sidebar_accent
                            } else {
                                theme().card
                            })
                            .hover(|s| s.bg(move || theme().accent))
                            .active(|s| s.opacity(0.85))
                            .on_press(move || {
                                p.set(Some(id));
                                o.set(false);
                            })
                            .child(
                                text(name)
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .text_size(px(13.5))
                                    .text_color(move || theme().foreground),
                            )
                    })),
                ))
        }))
}

// ───────────────────────────── 页面 ─────────────────────────────

#[component]
pub fn Page() -> impl IntoElement {
    let draft = Draft::new();
    let rev = signal(0_u64);
    let cw = signal(0_f32);
    let status = signal(SharedString::from("就绪"));
    let pid = signal(state::take_pending_project());
    let proj_open = signal(false);
    let form = Form::new();

    // 项目列表：computed + state::touch() 订阅「数据已变」
    let projects: Memo<Vec<(i64, String)>> = computed(move || {
        state::touch();
        state::db()
            .with(|c| {
                project::list_projects(c)
                    .map(|v| v.into_iter().map(|p| (p.id, p.name)).collect::<Vec<_>>())
                    .map_err(|e| e.to_string())
            })
            .unwrap_or_default()
    });

    // 载入某项目的甘特数据（整单 load → 工作副本）
    let load: Rc<dyn Fn(i64)> = {
        let draft = draft.clone();
        let status = status;
        Rc::new(move |id: i64| {
            let loaded = state::db().with(move |c| {
                gantt::load_gantt_data(c, id)
                    .map(|d| d.tasks)
                    .map_err(|e| e.to_string())
            });
            match loaded {
                Ok(tasks) => {
                    draft.reset(Some(id), tasks);
                    bump(rev);
                    status.set("就绪".into());
                }
                Err(e) => state::report_error(format!("加载甘特数据失败: {e}")),
            }
        })
    };

    // 挂载即选第一个项目并加载；切换项目也走这里（effect 读 pid/projects）
    {
        let draft = draft.clone();
        let load = load.clone();
        effect(move || {
            let list = projects.get();
            let want = pid
                .get()
                .filter(|id| list.iter().any(|(i, _)| i == id))
                .or_else(|| list.first().map(|(i, _)| *i));
            if let Some(id) = want {
                if pid.get() != Some(id) {
                    pid.set(Some(id));
                }
                if draft.loaded_project() != Some(id) {
                    load(id);
                }
            }
        });
    }

    // 整单保存：save_gantt_data 返回临时 id→持久 id 映射
    let save = {
        let draft = draft.clone();
        let load = load.clone();
        let status = status;
        Rc::new(move |id: i64| {
            if !draft.is_dirty() {
                status.set("没有未保存的修改".into());
                return;
            }
            let data = draft.payload();
            let res = state::db().with_mut(move |c| {
                gantt::save_gantt_data(c, id, &data)
                    .map_err(|e| e.to_string())
            });
            match res {
                Ok(map) => {
                    draft.apply_id_map(&map);
                    state::refresh();
                    load(id);
                    status.set(format!("保存成功（新增 {} 条）", map.len()).into());
                }
                Err(e) => state::report_error(format!("保存甘特数据失败: {e}")),
            }
        })
    };

    // 导出：pick_save_path → core 的 export_gantt_file（按扩展名 xlsx/json/csv/txt）
    let export = {
        let draft = draft.clone();
        let status = status;
        Rc::new(move |id: i64, json_only: bool| {
            let name = projects
                .get()
                .into_iter()
                .find(|(i, _)| *i == id)
                .map(|(_, n)| n)
                .unwrap_or_else(|| format!("项目{id}"));
            let ext = if json_only { "json" } else { "xlsx" };
            let file_name = format!("项目_{name}_甘特图_{}.{ext}", stamp());
            let dialog = SaveDialog::new()
                .file_name(file_name)
                .title("导出甘特图")
                .filter(FileFilter::new(
                    if json_only { "JSON 文件" } else { "Excel 文件" },
                    [ext],
                ));
            let dialog = if json_only {
                dialog
            } else {
                dialog
                    .filter(FileFilter::new("JSON 文件", ["json"]))
                    .filter(FileFilter::new("CSV 文件", ["csv"]))
                    .filter(FileFilter::new("文本文档", ["txt"]))
            };
            let d = draft.clone();
            let st = status;
            let _task = spawn(async move {
                match pick_save_path(dialog).await {
                    Ok(Some(path)) => {
                        let data = d.payload();
                        match gantt::export_gantt_file(&path, &data) {
                            Ok(()) => st.set(format!("已导出 {}", path.display()).into()),
                            Err(e) => state::report_error(format!("导出失败: {e}")),
                        }
                    }
                    Ok(None) => st.set("导出已取消".into()),
                    Err(e) => state::report_error(format!("导出对话框失败: {e}")),
                }
            });
        })
    };

    // 清空该项目全部甘特数据（危险：alert_dialog 确认 → clear_project_gantt）
    let clear_all = {
        let load = load.clone();
        let status = status;
        Rc::new(move |id: i64| {
            let answer = alert_dialog()
                .title("清空该项目的甘特数据")
                .description("将删除该项目下全部任务与依赖，且不可撤销。确定继续？")
                .cancel("cancel", "取消")
                .destructive("clear", "确认清空")
                .show();
            let load = load.clone();
            let st = status;
            let _task = spawn(async move {
                let ok = answer
                    .await
                    .ok()
                    .and_then(|r| r.action)
                    .is_some_and(|a| a == "clear");
                if !ok {
                    st.set("已取消清空".into());
                    return;
                }
                match state::db().with(move |c| {
                    gantt::clear_project_gantt(c, id).map_err(|e| e.to_string())
                }) {
                    Ok(()) => {
                        state::refresh();
                        // load 内部 reset 工作副本并 bump(rev) 重绘
                        load(id);
                        st.set("已清空该项目甘特数据".into());
                    }
                    Err(e) => state::report_error(format!("清空失败: {e}")),
                }
            });
        })
    };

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
                    text("项目进度")
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(project_picker(projects, pid, proj_open))
                .child(
                    text({
                        let d = draft.clone();
                        move || {
                            let _ = rev.get();
                            let n = d.rows().len();
                            let dirty = if d.is_dirty() { " · 未保存" } else { "" };
                            let del = d.pending();
                            let del_txt = if del > 0 {
                                format!(" · 待删 {del}")
                            } else {
                                String::new()
                            };
                            format!("任务 {n} 条{dirty}{del_txt}")
                        }
                    })
                    .text_size(px(12.5))
                    .text_color(move || theme().muted_foreground),
                )
                .child(view().flex_1())
                .child(ui::primary_button("新增任务", {
                    let f = form.clone();
                    let d = draft.clone();
                    move || {
                        let rows = d.rows();
                        f.open_for(None, &rows);
                    }
                }))
                .child(ui::ghost_button("编辑选中", {
                    let f = form.clone();
                    let d = draft.clone();
                    move || {
                        let sel = d.selected_id();
                        let rows = d.rows();
                        match sel.and_then(|id| rows.iter().find(|t| t.id == id).cloned()) {
                            Some(t) => f.open_for(Some(&t), &rows),
                            None => status.set("未选中任务".into()),
                        }
                    }
                }))
                .child(ui::ghost_button("删除选中", {
                    let d = draft.clone();
                    let st = status;
                    move || {
                        if d.remove_selected() {
                            bump(rev);
                            st.set("已删除，未保存".into());
                        } else {
                            st.set("未选中任务".into());
                        }
                    }
                }))
                .child(ui::primary_button("保存", {
                    let s = save.clone();
                    move || match pid.get() {
                        Some(id) => s(id),
                        None => status.set("未选择项目".into()),
                    }
                })),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text(move || status.get().to_string())
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground),
                )
                .child(ui::ghost_button("放弃修改", {
                    let d = draft.clone();
                    let l = load.clone();
                    let st = status;
                    move || match d.loaded_project() {
                        Some(id) => {
                            l(id);
                            st.set("已放弃未保存修改".into());
                        }
                        None => st.set("尚未加载项目".into()),
                    }
                }))
                .child(ui::ghost_button("重载", {
                    let l = load.clone();
                    move || {
                        if let Some(id) = pid.get() {
                            l(id);
                        }
                    }
                }))
                .child(ui::ghost_button("导出甘特图", {
                    let e = export.clone();
                    move || {
                        if let Some(id) = pid.get() {
                            e(id, false);
                        }
                    }
                }))
                .child(ui::ghost_button("导出 JSON", {
                    let e = export.clone();
                    move || {
                        if let Some(id) = pid.get() {
                            e(id, true);
                        }
                    }
                }))
                .child(ui::danger_button("清空全部任务", {
                    let c = clear_all.clone();
                    move || {
                        if let Some(id) = pid.get() {
                            c(id);
                        }
                    }
                })),
        )
        .child(
            view()
                .flex_1()
                .min_h(px(0.0))
                .overflow_hidden()
                .rounded(px(8.0))
                .border(px(1.0))
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .child(scroll().flex_1().min_h(px(0.0)).child(
                    view()
                        .flex_row()
                        .items_start()
                        .child(
                            view()
                                .w(px(LEFT_W))
                                .flex_shrink(0.0)
                                .flex_col()
                                .border_r(px(1.0))
                                .border_color(move || theme().border)
                                .child(task_table(draft.clone(), rev)),
                        )
                        .child(timeline(draft.clone(), rev, cw)),
                )),
        )
        .child(task_dialog(form.clone(), draft.clone(), rev, status))
}
