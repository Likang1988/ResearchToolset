//! 项目进度：甘特图（旧页 `ProjectProgressPage.tsx` + jQueryGantt 皮肤的原生复刻）。
//!
//! 结构：外层工具栏（`选择项目：` + 状态提示 + 右组 新建/编辑/删除任务）→
//! 甘特卡片（按钮栏 + 左任务表 + splitter + 右时间轴 canvas）。
//! 数据：`project::list_projects` 出项目；`gantt::load_gantt_data` 出任务；
//! 一切改动只作用在本页工作副本 [`Draft`]，「保存」调 `gantt::save_gantt_data`
//! （整单事务，返回临时 id→持久 id 映射），「导入」先 `gantt::clear_project_gantt`
//! 再 `save_gantt_data`（与旧页同序），「导出」调 `gantt::export_gantt_file`
//! （core 按扩展名分派 xlsx / json / csv / txt）。
//!
//! 逐字对齐的旧页要点（清单见 `.dsh-tmp/progress-checklist.md`）：
//! - 按钮栏 18 枚 + 分隔线（撤销 重做｜在上方插入 在下方插入｜升级 降级｜上移 下移｜
//!   全部展开 全部折叠｜缩小 放大｜右侧最大化 平均显示 左侧最大化｜导入 导出｜保存），
//!   `title` 文案照抄；有选中任务才启用「编辑任务/删除任务」。
//! - 表 13 列（35/25/75/300/17/80/17/80/60/60/50/80/500），行高 30，格线 #eee，
//!   表头 #eee 底 + 2px #bbb 下边；行内单元格即输入框（focus 变粗），行号旁 `e` 开表单。
//! - 时间轴：两行表头各 20px（周/季度/半年…随缩放级别）、周末列淡橙底、周界 2px 点线、
//!   条形 rx2 用状态色填充、父任务顶部 3px 黑条、进度深色覆盖 + 百分比文字、
//!   里程碑菱形压两端、任务名标签在条右 20px（#999 12px）、今天线 #e06671 虚线、
//!   依赖线 rgba(47,151,198,1) 2.5px 圆角折线 + 箭头。
//! - 条形可拖动改开始、左右 5px 可拖改工期（有依赖的任务不可整体拖动，与旧页一致）。
//! - 缩放 8 级（3d 1w 2w 1M 1Q 2Q 1y 2y，比例 600px/级），按任务跨度自选初值。
//!
//! 与旧页的已知差异（受 NSH 组件能力限制，逐条记在文末 NOTES 或此处）：
//! - teamwork 图标字体不可得：12 枚按钮用等价 Unicode 字形，导入/导出/保存与
//!   splitter 三枚按 feather/几何形状自绘（canvas），悬停 `title` 文案逐字照抄。
//! - 左表/右图各有一条常显横向滚动条（旧 `.splitBox1/.splitBox2 { overflow-x: scroll }`），
//!   用 view 手绘原生皮（17px、两端 17px 箭头、`#c1c1c1` 拖块按视口/内容比例），可拖可点；
//!   另外 Shift+滚轮仍可平移表格（旧页没有，多出来的便利）。`cols_tpl()` 按面板宽现算末列，
//!   最多少到 120px。
//! - 条形 rx=2 未做：本后端 `Painter::round_rect` 不落笔（fill_rect / line_to 正常），
//!   2px 圆角在 20px 条高上不可见；体表画布也不用 `Painter::translate`，改把 y 基准减一个表头高。
//! - 内联单元格的编辑不进撤销栈（撤销只覆盖结构性操作、表单保存、拖动、导入/清空）。
//! - 资源/角色/基线/关键路径/打印不实现（旧页同样没有暴露资源页签，基线为关闭状态）。
//! - 缩放级别不写 localStorage（旧页 `getStoredZoomLevel`），每次载入按跨度自选。
//! - 深色主题下甘特用主题色派生的等价配色（旧页 gantt-dark.css 未随附可提取的完整令牌）。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use chrono::{Datelike, Local, NaiveDate, Utc, Weekday};
use nsh_base::{alert_dialog, button, dialog, input, select, theme, SelectItem, SelectValue};
use nsh_core::canvas::{CanvasTextAlign, CanvasTextBaseline};
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use research_toolset_core::services::gantt::{self, GanttProjectData, GanttTaskDto};
use research_toolset_core::services::project;

use crate::{state, ui};

// ───────────────────────────── 几何常量（与旧页 CSS 同值） ─────────────────────────────

/// 任务行高（旧 `.taskEditRow{height:30px}`，master.rowHeight=30）。
const ROW_H: f32 = 30.0;
/// 时间轴两行表头高（旧 `.ganttHead1/.ganttHead2{height:20px}`）。
const HEAD_ROW_H: f32 = 20.0;
const AXIS_H: f32 = HEAD_ROW_H * 2.0;
/// 条形高（旧 `taskHeight=20`，`taskVertOffset=(30-20)/2=5`）。
const BAR_H: f32 = 20.0;
const BAR_Y: f32 = (ROW_H - BAR_H) / 2.0;
/// 条形左右改工期热区（旧 `resizeZoneWidth=5`）。
const ZONE: f32 = 5.0;
/// 每级层级缩进（旧 `padding-left: level*10+18`）。
const LEVEL_PX: f32 = 10.0;
const NAME_PAD: f32 = 18.0;
const DAY_MS: i64 = 86_400_000;

/// 13 列宽度（`35 25 75 300 17 80 17 80 60 60 50 80 1fr`；末列 500px 上限，窄时压缩）。
const COLS: &str = "35px 25px 75px 300px 17px 80px 17px 80px 60px 60px 50px 80px minmax(0px,500px)";
/// 13 列的固定部分之和（描述列取 500px 时的总宽）。
const TABLE_W: f32 = 1379.0;
/// splitter 三档（旧 resize(.1)/resize(50)/resize(100)，单位 %）。
const SPLIT_MIN: f32 = 0.1;
const SPLIT_DEFAULT: f32 = 60.0;
const HANDLE_W: f32 = 5.0;
/// 滚动条箭头一格 = Chrome 的 40px。
const SCROLL_ARROW: f32 = 40.0;

/// 状态（旧 CHANGE_STATUS 六项，顺序即菜单顺序）。
const STATUSES: [(&str, &str, u32); 6] = [
    ("STATUS_ACTIVE", "进行中", 0x3BBF_67),
    ("STATUS_WAITING", "等待中", 0xF791_36),
    ("STATUS_SUSPENDED", "已暂停", 0xF9C1_54),
    ("STATUS_DONE", "已完成", 0x6EBE_F4),
    ("STATUS_FAILED", "已失败", 0x763A_96),
    ("STATUS_UNDEFINED", "未定义", 0xDEDEDF),
];

fn status_name(s: Option<&str>) -> &'static str {
    STATUSES
        .iter()
        .find(|(k, _, _)| Some(*k) == s)
        .map(|(_, n, _)| *n)
        .unwrap_or("未定义")
}

fn status_color(s: Option<&str>) -> u32 {
    STATUSES
        .iter()
        .find(|(k, _, _)| Some(*k) == s)
        .map(|(_, _, c)| *c)
        .unwrap_or(0xDEDEDF)
}

/// 缩放级别（旧 `zoomLevels`；`scaleX = 600 / 该级毫秒`，M=30d、Q=91d、y=365d）。
#[derive(Clone, Copy)]
struct Zoom {
    key: &'static str,
    days: f64,
}

const ZOOMS: [Zoom; 8] = [
    Zoom { key: "3d", days: 3.0 },
    Zoom { key: "1w", days: 7.0 },
    Zoom { key: "2w", days: 14.0 },
    Zoom { key: "1M", days: 30.0 },
    Zoom { key: "1Q", days: 91.0 },
    Zoom { key: "2Q", days: 182.0 },
    Zoom { key: "1y", days: 365.0 },
    Zoom { key: "2y", days: 730.0 },
];

/// 按任务跨度挑最贴合的一级（旧 `setBestFittingZoom`）。
fn best_zoom(span_days: f64) -> usize {
    let mut best = 0usize;
    let mut min = f64::MAX;
    for (i, z) in ZOOMS.iter().enumerate() {
        let d = (span_days - z.days).abs();
        if d <= min {
            min = d;
            best = i;
        } else {
            break;
        }
    }
    best
}

// ───────────────────────────── 时间工具 ─────────────────────────────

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

/// 周一起点（旧 `Date.firstDayOfWeek = 1`，`setFirstDayOfThisWeek`）。
fn monday_of(d: NaiveDate) -> NaiveDate {
    let off = match d.weekday() {
        Weekday::Mon => 0,
        Weekday::Tue => 1,
        Weekday::Wed => 2,
        Weekday::Thu => 3,
        Weekday::Fri => 4,
        Weekday::Sat => 5,
        Weekday::Sun => 6,
    };
    d - chrono::Duration::days(off)
}

/// 中文周名（旧 i18n `Date.dayNames`）。
const DAY_NAMES: [&str; 7] = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];

fn day_name(d: NaiveDate) -> &'static str {
    DAY_NAMES[d.weekday().num_days_from_sunday() as usize]
}

/// ISO 周号（旧 date.js `format("w")` 的近似：周一起算）。
fn week_no(d: NaiveDate) -> u32 {
    let jan4 = NaiveDate::from_ymd_opt(d.year(), 1, 4).unwrap();
    let w1 = monday_of(jan4);
    let cur = monday_of(d);
    ((cur - w1).num_days() / 7 + 1) as u32
}

fn month_end(y: i32, m: u32) -> NaiveDate {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1).unwrap() - chrono::Duration::days(1)
}

// ───────────────────────────── 工作副本 ─────────────────────────────

/// 一次可撤销操作前的整体快照（只存任务与待删，与旧 undo 栈等价）。
#[derive(Clone)]
struct Snapshot {
    tasks: Vec<GanttTaskDto>,
    deleted: Vec<String>,
}

/// 条形拖动方式（旧 dragExtedSVG：整体移动 / 左边缘改开始 / 右边缘改工期）。
#[derive(Clone, Copy, PartialEq)]
enum DragMode {
    Move,
    Left,
    Right,
}

/// 拖动/改工期过程中（按下到抬起之间）。
#[derive(Clone)]
struct Drag {
    id: String,
    mode: DragMode,
    /// 按下时的开始（毫秒）。
    start0: i64,
    dur0: i64,
    /// 按下时指针的横坐标（内容坐标）。
    x0: f32,
    /// 抬起前是否真的移动过（没移动过 = 一次点选）。
    moved: bool,
}

/// 内联可编辑字段。
#[derive(Clone, Copy, PartialEq)]
enum F {
    Code,
    Name,
    Start,
    End,
    Dur,
    Prog,
    Dep,
    Resp,
    Desc,
}

/// 页面本地状态。非响应式（`rev` 驱动结构性重建、`tick` 驱动画布重绘）：
/// `GanttTaskDto` 没有 `PartialEq`，进不了 `signal()`/`each()`。
#[derive(Default)]
struct Store {
    loaded: Option<i64>,
    tasks: Vec<GanttTaskDto>,
    deleted: Vec<String>,
    selected: Option<String>,
    dirty: bool,
    tmp: i64,
    /// 折叠的父任务 id。
    collapsed: HashSet<String>,
    zoom: usize,
    /// 左面板占比（%）。
    left: f32,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    drag: Option<Drag>,
}

/// 整单保存载荷：`has_child` 由「下一行层级更深」推导，`collapsed` 落回 DTO。
fn payload_of(s: &Store) -> GanttProjectData {
    let tasks = s
        .tasks
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut t = t.clone();
            t.has_child = s.tasks.get(i + 1).is_some_and(|n| n.level > t.level);
            t.collapsed = s.collapsed.contains(&t.id);
            t
        })
        .collect();
    GanttProjectData {
        tasks,
        selected_row: s
            .selected
            .as_ref()
            .and_then(|id| s.tasks.iter().position(|t| &t.id == id))
            .map(|i| i as i64)
            .unwrap_or(0),
        deleted_task_ids: s.deleted.clone(),
        resources: vec![],
        roles: vec![],
        can_write: true,
        can_delete: true,
        can_write_on_parent: true,
        can_add: true,
    }
}

/// 按层级序列重排任务编码（`1`、`1.2`…；结构性操作后调用，与旧页一致）。
fn renumber(tasks: &mut [GanttTaskDto]) {
    let mut stack: Vec<(i64, String)> = Vec::new();
    let mut seq: Vec<i64> = Vec::new();
    for t in tasks.iter_mut() {
        let lvl = t.level.max(0);
        while let Some((l, _)) = stack.last().cloned() {
            if l >= lvl {
                stack.pop();
            } else {
                break;
            }
        }
        let parent = stack.last().map(|(_, c)| c.clone());
        let idx = if stack.len() == lvl as usize {
            let depth = seq.len().max(lvl as usize + 1);
            seq.resize(depth, 0);
            seq[lvl as usize] += 1;
            seq[lvl as usize]
        } else {
            seq.truncate(lvl as usize + 1);
            let _ = seq.pop();
            seq.resize(lvl as usize + 1, 0);
            seq[lvl as usize] = 1;
            1
        };
        let code = match parent {
            Some(p) => format!("{p}.{idx}"),
            None => idx.to_string(),
        };
        stack.push((lvl, code.clone()));
        t.code = Some(code);
    }
}

#[derive(Clone, Default)]
struct Draft(Rc<RefCell<Store>>);

impl Draft {
    fn new(left: f32) -> Self {
        let d = Self::default();
        d.0.borrow_mut().left = left;
        d
    }

    fn rows(&self) -> Vec<GanttTaskDto> {
        self.0.borrow().tasks.clone()
    }

    fn selected_id(&self) -> Option<String> {
        self.0.borrow().selected.clone()
    }

    /// 选中任务是否可编辑/可删除（旧 `gantt_action_state`：有选中即启用）。
    fn has_selection(&self) -> bool {
        let s = self.0.borrow();
        s.selected.is_some()
    }

    fn loaded_project(&self) -> Option<i64> {
        self.0.borrow().loaded
    }

    fn is_dirty(&self) -> bool {
        self.0.borrow().dirty
    }

    fn pending(&self) -> usize {
        self.0.borrow().deleted.len()
    }

    fn zoom(&self) -> usize {
        self.0.borrow().zoom
    }

    fn set_zoom(&self, i: usize) {
        self.0.borrow_mut().zoom = i.min(ZOOMS.len() - 1);
    }

    fn left(&self) -> f32 {
        self.0.borrow().left
    }

    fn set_left(&self, pct: f32) {
        self.0.borrow_mut().left = pct.clamp(0.0, 100.0);
    }

    fn is_collapsed(&self, id: &str) -> bool {
        self.0.borrow().collapsed.contains(id)
    }

    fn can_undo(&self) -> bool {
        !self.0.borrow().undo.is_empty()
    }

    fn can_redo(&self) -> bool {
        !self.0.borrow().redo.is_empty()
    }

    fn next_tmp_id(&self) -> String {
        let mut s = self.0.borrow_mut();
        s.tmp += 1;
        format!("tmp_{}", s.tmp)
    }

    /// 用数据库数据重置工作副本（清撤销栈与单元格信号缓存）。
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
        s.undo.clear();
        s.redo.clear();
        s.collapsed.clear();
        s.drag = None;
        let span = span_days(&s.tasks);
        s.zoom = best_zoom(span);
    }

    fn select(&self, id: Option<String>) {
        self.0.borrow_mut().selected = id;
    }

    fn snapshot(&self) {
        let mut s = self.0.borrow_mut();
        let snap = Snapshot {
            tasks: s.tasks.clone(),
            deleted: s.deleted.clone(),
        };
        s.undo.push(snap);
        if s.undo.len() > 80 {
            s.undo.remove(0);
        }
        s.redo.clear();
    }

    /// 当前状态快照（撤销/重做交换用）。
    fn take_cur(&self) -> Snapshot {
        let s = self.0.borrow();
        Snapshot {
            tasks: s.tasks.clone(),
            deleted: s.deleted.clone(),
        }
    }

    fn restore(&self, snap: Snapshot) {
        let s = &mut *self.0.borrow_mut();
        s.tasks = snap.tasks;
        s.deleted = snap.deleted;
        if let Some(id) = &s.selected {
            if !s.tasks.iter().any(|t| &t.id == id) {
                s.selected = None;
            }
        }
        s.dirty = true;
    }

    fn undo(&self) -> bool {
        let snap = {
            let s = self.0.borrow();
            s.undo.last().cloned()
        };
        let Some(snap) = snap else { return false };
        let cur = self.take_cur();
        {
            let s = &mut *self.0.borrow_mut();
            s.undo.pop();
            s.redo.push(cur);
        }
        self.restore(snap);
        true
    }

    fn redo(&self) -> bool {
        let snap = {
            let s = self.0.borrow();
            s.redo.last().cloned()
        };
        let Some(snap) = snap else { return false };
        let cur = self.take_cur();
        {
            let s = &mut *self.0.borrow_mut();
            s.redo.pop();
            s.undo.push(cur);
        }
        self.restore(snap);
        true
    }

    fn payload(&self) -> GanttProjectData {
        payload_of(&self.0.borrow())
    }

    /// 保存后把临时 id 换成持久 id（id、依赖引用、折叠集、选中、撤销栈一起换）。
    fn apply_id_map(&self, map: &HashMap<String, String>) {
        let swap = |id: &mut String| {
            if let Some(new) = map.get(id) {
                *id = new.clone();
            }
        };
        let mut s = self.0.borrow_mut();
        for t in s.tasks.iter_mut() {
            swap(&mut t.id);
            if !t.depends.is_empty() {
                t.depends = split_depends(&t.depends)
                    .into_iter()
                    .map(|d| map.get(d).cloned().unwrap_or_else(|| d.to_string()))
                    .collect::<Vec<_>>()
                    .join(",");
            }
        }
        for i in 0..2 {
            let stack = if i == 0 { &mut s.undo } else { &mut s.redo };
            for snap in stack.iter_mut() {
                for t in snap.tasks.iter_mut() {
                    swap(&mut t.id);
                }
            }
        }
        if let Some(id) = s.selected.clone() {
            if let Some(new) = map.get(&id) {
                s.selected = Some(new.clone());
            }
        }
        s.collapsed = s
            .collapsed
            .iter()
            .map(|id| map.get(id).cloned().unwrap_or_else(|| id.clone()))
            .collect();
        s.dirty = false;
    }

    /// 新增任务（`above` = 在选中行上方插入，否则落在其子树之后）；返回新行 id。
    fn insert_near(&self, above: bool) -> String {
        self.snapshot();
        let mut s = self.0.borrow_mut();
        s.dirty = true;
        s.tmp += 1;
        let id = format!("tmp_{}", s.tmp);
        let anchor = s
            .selected
            .as_ref()
            .and_then(|sel| s.tasks.iter().position(|t| &t.id == sel));
        let ai = anchor.unwrap_or(s.tasks.len());
        let level = anchor.map(|i| s.tasks[i].level.max(0)).unwrap_or(0);
        let start = anchor
            .and_then(|i| s.tasks[i].start)
            .unwrap_or_else(today_ms);
        let dur = anchor
            .and_then(|i| s.tasks[i].duration)
            .unwrap_or(1)
            .max(0);
        let task = GanttTaskDto {
            id: id.clone(),
            name: "新任务".into(),
            progress: 0.0,
            progress_by_worklog: false,
            relevance: 0,
            ty: String::new(),
            type_id: String::new(),
            description: None,
            code: None,
            level,
            status: Some("STATUS_UNDEFINED".into()),
            depends: String::new(),
            can_write: true,
            start: Some(start),
            duration: Some(dur),
            end: Some(start + dur * DAY_MS),
            start_is_milestone: false,
            end_is_milestone: false,
            collapsed: false,
            assigs: vec![],
            has_child: false,
            responsible: None,
        };
        let mut at = if anchor.is_none() || above {
            ai
        } else {
            let mut i = ai + 1;
            while i < s.tasks.len() && s.tasks[i].level > level {
                i += 1;
            }
            i
        };
        at = at.min(s.tasks.len());
        s.tasks.insert(at, task);
        renumber(&mut s.tasks);
        s.selected = Some(id.clone());
        id
    }

    /// 表单保存：就地改一行，或追加一行（新增任务）。
    fn upsert(&self, task: GanttTaskDto, is_new: bool) {
        if is_new {
            self.snapshot();
        }
        let mut s = self.0.borrow_mut();
        s.dirty = true;
        match s.tasks.iter().position(|t| t.id == task.id) {
            Some(pos) => s.tasks[pos] = task.clone(),
            None => s.tasks.push(task.clone()),
        }
    }

    /// 删除选中行（持久 id 记入待删；连带整棵子树）。
    fn remove_selected(&self) -> bool {
        let mut s = self.0.borrow_mut();
        let Some(id) = s.selected.clone() else {
            return false;
        };
        let snap = Snapshot {
            tasks: s.tasks.clone(),
            deleted: s.deleted.clone(),
        };
        s.undo.push(snap);
        s.redo.clear();
        let at = match s.tasks.iter().position(|t| t.id == id) {
            Some(i) => i,
            None => return false,
        };
        let lvl = s.tasks[at].level.max(0);
        let mut n = 1;
        while at + n < s.tasks.len() && s.tasks[at + n].level > lvl {
            n += 1;
        }
        let gone: Vec<String> = s.tasks[at..at + n].iter().map(|t| t.id.clone()).collect();
        for g in &gone {
            if !g.starts_with("tmp_") {
                s.deleted.push(g.clone());
            }
            s.collapsed.remove(g);
        }
        s.tasks.drain(at..at + n);
        for t in s.tasks.iter_mut() {
            if t.depends.is_empty() {
                continue;
            }
            t.depends = split_depends(&t.depends)
                .into_iter()
                .filter(|p| !gone.iter().any(|g| g == p))
                .collect::<Vec<_>>()
                .join(",");
        }
        s.selected = s.tasks.get(at.min(s.tasks.len().saturating_sub(1))).map(|t| t.id.clone());
        renumber(&mut s.tasks);
        s.dirty = true;
        true
    }

    /// 行内单元格提交；返回是否有几何变化（需要重画时间轴）。
    fn commit(&self, id: &str, f: F, raw: &str) -> bool {
        let mut s = self.0.borrow_mut();
        s.dirty = true;
        let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        let mut geom = false;
        match f {
            F::Code => t.code = Some(raw.to_string()),
            F::Name => t.name = raw.to_string(),
            F::Dur => {
                let d = raw.trim().parse::<i64>().unwrap_or(0).max(0);
                t.duration = Some(d);
                if let Some(st) = t.start {
                    t.end = Some(st + d * DAY_MS);
                }
                geom = true;
            }
            F::Start => {
                if let Some(ms) = date_to_ms(raw) {
                    t.start = Some(ms);
                    if let Some(d) = t.duration {
                        t.end = Some(ms + d * DAY_MS);
                    }
                    geom = true;
                }
            }
            F::End => {
                if let Some(ms) = date_to_ms(raw) {
                    t.end = Some(ms);
                    if let Some(st) = t.start {
                        t.duration = Some(((ms - st) / DAY_MS).max(0));
                    }
                    geom = true;
                }
            }
            F::Prog => {
                if let Ok(v) = raw.trim().replace('%', "").parse::<f64>() {
                    t.progress = v.max(0.0);
                }
            }
            F::Dep => t.depends = raw.to_string(),
            F::Resp => t.responsible = Some(raw.to_string()),
            F::Desc => t.description = Some(raw.to_string()),
        }
        geom
    }

    /// 里程碑勾选（旧 `startIsMilestone`/`endIsMilestone`：勾上即工期归零）。
    fn set_milestone(&self, id: &str, start_edge: bool, on: bool) {
        {
            let mut s = self.0.borrow_mut();
            s.dirty = true;
            let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) else {
                return;
            };
            if start_edge {
                t.start_is_milestone = on;
            } else {
                t.end_is_milestone = on;
            }
            if on {
                t.duration = Some(0);
                t.end = Some(t.start.unwrap_or(0));
            }
        }
    }

    fn set_status(&self, id: &str, status: &str) {
        let mut s = self.0.borrow_mut();
        s.dirty = true;
        if let Some(t) = s.tasks.iter_mut().find(|t| t.id == id) {
            t.status = Some(status.to_string());
        }
    }

    fn toggle_collapse(&self, id: &str) {
        let mut s = self.0.borrow_mut();
        if !s.collapsed.remove(id) {
            s.collapsed.insert(id.to_string());
        }
        s.dirty = true;
    }

    fn expand_all(&self) {
        self.0.borrow_mut().collapsed.clear();
    }

    fn collapse_all(&self) {
        let ids: Vec<String> = self.0.borrow().tasks.clone().into_iter().map(|t| t.id).collect();
        let s = &mut *self.0.borrow_mut();
        s.collapsed = ids.into_iter().collect();
    }

    /// 拖动开始：命中判定由调用方给出。整体移动仅在没有依赖时允许（与旧页一致）。
    fn begin_drag(&self, id: &str, mode: DragMode, x0: f32) -> bool {
        let mut s = self.0.borrow_mut();
        let Some(t) = s.tasks.iter().find(|t| t.id == id).cloned() else {
            return false;
        };
        if mode == DragMode::Move && !t.depends.is_empty() {
            return false;
        }
        s.drag = Some(Drag {
            id: id.to_string(),
            mode,
            start0: t.start.unwrap_or(0),
            dur0: t.duration.unwrap_or(0).max(0),
            x0,
            moved: false,
        });
        true
    }

    /// 拖动中：按当前指针内容坐标改几何（不进撤销栈，抬起时补一次快照）。
    fn drag_to(&self, x: f32, fx: f32) -> bool {
        let Some(d) = self.0.borrow().drag.clone() else {
            return false;
        };
        let days = (((x - d.x0) / fx) / DAY_MS as f32).round() as i64;
        if days == 0 {
            return false;
        }
        {
            let mut s = self.0.borrow_mut();
            let Some(t) = s.tasks.iter_mut().find(|t| t.id == d.id) else {
                return false;
            };
            match d.mode {
                DragMode::Move => {
                    t.start = Some(d.start0 + days * DAY_MS);
                    t.end = Some(d.start0 + days * DAY_MS + d.dur0 * DAY_MS);
                }
                DragMode::Right => {
                    let dur = (d.dur0 + days).max(0);
                    t.duration = Some(dur);
                    t.end = Some(d.start0 + dur * DAY_MS);
                }
                DragMode::Left => {
                    let shift = days.min(d.dur0);
                    t.start = Some(d.start0 + shift * DAY_MS);
                    let dur = (d.dur0 - shift).max(0);
                    t.duration = Some(dur);
                    t.end = Some(d.start0 + d.dur0 * DAY_MS);
                }
            }
            let s = &mut *s;
            if let Some(dd) = s.drag.as_mut() {
                dd.moved = true;
            }
            s.dirty = true;
        }
        self.sync_row(&d.id);
        true
    }

    /// 拖动结束：补一次撤销快照（快照取拖动前），并回答「是否发生过移动」。
    fn end_drag(&self, before: Option<Snapshot>) -> bool {
        let moved = self.0.borrow().drag.as_ref().is_some_and(|d| d.moved);
        {
            let s = &mut *self.0.borrow_mut();
            s.drag = None;
            if moved {
                if let Some(b) = before {
                    s.undo.push(b);
                    s.redo.clear();
                }
            }
        }
        moved
    }

    fn dragging(&self) -> bool {
        self.0.borrow().drag.is_some()
    }

    fn snapshot_now(&self) -> Snapshot {
        let s = self.0.borrow();
        Snapshot {
            tasks: s.tasks.clone(),
            deleted: s.deleted.clone(),
        }
    }

    /// 升降级（旧 outdent/indent）：整棵子树一起移，降级需前一行层级足够。
    fn change_level(&self, delta: i64) -> bool {
        let s0 = self.0.borrow();
        let at = match s0
            .selected
            .as_ref()
            .and_then(|id| s0.tasks.iter().position(|t| &t.id == id))
        {
            Some(i) => i,
            None => return false,
        };
        let lvl = s0.tasks[at].level.max(0);
        let next = lvl + delta;
        if next < 0 {
            return false;
        }
        if delta > 0 {
            match at.checked_sub(1).map(|i| s0.tasks[i].level.max(0)) {
                Some(pl) if pl + 1 >= next => {}
                _ => return false,
            }
        }
        let mut n = 1usize;
        while at + n < s0.tasks.len() && s0.tasks[at + n].level > lvl {
            n += 1;
        }
        drop(s0);
        self.snapshot();
        let s = &mut *self.0.borrow_mut();
        s.dirty = true;
        for t in s.tasks[at..at + n].iter_mut() {
            t.level = (t.level.max(0) + delta).max(0);
        }
        renumber(&mut s.tasks);
        true
    }

    /// 上移/下移：与同层级的上一个/下一个兄弟（连子树）整块交换。
    fn move_updown(&self, up: bool) -> bool {
        let s0 = self.0.borrow();
        let Some(at) = s0
            .selected
            .as_ref()
            .and_then(|id| s0.tasks.iter().position(|t| &t.id == id))
        else {
            return false;
        };
        let lvl = s0.tasks[at].level.max(0);
        let sub_end = |i: usize| {
            let mut k = i + 1;
            while k < s0.tasks.len() && s0.tasks[k].level > s0.tasks[i].level.max(0) {
                k += 1;
            }
            k
        };
        let end = sub_end(at);
        let (from, mid, to) = if up {
            if at == 0 {
                return false;
            }
            let mut p = at - 1;
            while p > 0 && s0.tasks[p].level > lvl {
                p -= 1;
            }
            if s0.tasks[p].level != lvl {
                return false;
            }
            (p, at, end)
        } else {
            if end >= s0.tasks.len() || s0.tasks[end].level != lvl {
                return false;
            }
            (at, end, sub_end(end))
        };
        drop(s0);
        self.snapshot();
        let s = &mut *self.0.borrow_mut();
        s.dirty = true;
        s.tasks[from..to].rotate_left(mid - from);
        renumber(&mut s.tasks);
        true
    }

    /// 拖动/改期后同步某行三个日期格（无信号缓存：值由 `field_str` 现取）。
    fn sync_row(&self, _id: &str) {}

    /// 单元格当前文本（内联输入的值来源：直读工作副本，不建信号）。
    fn field_str(&self, id: &str, f: F) -> String {
        let s = self.0.borrow();
        let Some(t) = s.tasks.iter().find(|t| t.id == id) else {
            return String::new();
        };
        match f {
            F::Code => t.code.clone().unwrap_or_default(),
            F::Name => t.name.clone(),
            F::Start => t.start.map(ms_to_date).unwrap_or_default(),
            F::End => t.end.map(ms_to_date).unwrap_or_default(),
            F::Dur => t.duration.unwrap_or(0).to_string(),
            F::Prog => t.progress.to_string(),
            F::Dep => t.depends.clone(),
            F::Resp => t.responsible.clone().unwrap_or_default(),
            F::Desc => t.description.clone().unwrap_or_default(),
        }
    }

    /// 里程碑勾选当前值。
    fn milestone_on(&self, id: &str, start_edge: bool) -> bool {
        let s = self.0.borrow();
        s.tasks
            .iter()
            .find(|t| t.id == id)
            .map(|t| if start_edge { t.start_is_milestone } else { t.end_is_milestone })
            .unwrap_or(false)
    }
}

fn split_depends(s: &str) -> Vec<&str> {
    s.split([',', ';', ' ', '，', '；'])
        .map(|x| x.trim())
        .filter(|x| !x.is_empty())
        .collect()
}

/// 任务跨度（天）：min start → max end。
fn span_days(tasks: &[GanttTaskDto]) -> f64 {
    let mut lo = i64::MAX;
    let mut hi = i64::MIN;
    for t in tasks {
        if let Some(s) = t.start {
            lo = lo.min(s);
        }
        if let Some(e) = t.end {
            hi = hi.max(e);
        }
    }
    if hi <= lo {
        return ZOOMS[1].days;
    }
    ((hi - lo) as f64 / DAY_MS as f64).max(1.0)
}

/// 折叠后的可见行（父行 `collapsed` 时隐藏其整棵子树）。
fn visible_rows(s: &Store) -> Vec<GanttTaskDto> {
    let mut out: Vec<GanttTaskDto> = Vec::with_capacity(s.tasks.len());
    let mut skip_until: Option<i64> = None;
    for t in s.tasks.iter() {
        if let Some(lvl) = skip_until {
            if t.level > lvl {
                continue;
            }
            skip_until = None;
        }
        let is_parent = s
            .tasks
            .iter()
            .position(|x| x.id == t.id)
            .is_some_and(|i| s.tasks.get(i + 1).is_some_and(|n| n.level > t.level));
        if is_parent && s.collapsed.contains(&t.id) {
            skip_until = Some(t.level);
        }
        out.push(t.clone());
    }
    out
}

// ───────────────────────────── 皮肤小件（表格用 CSS grid 行；理由见 fund.rs 页首） ─────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum Al {
    L,
    C,
    R,
}

/// 13 列模板：末列（描述）吃剩下的宽度，最多少到 120px。
fn cols_tpl(panel: f32) -> String {
    let desc = (panel - 879.0).clamp(120.0, 500.0);
    format!("35px 25px 75px 300px 17px 80px 17px 80px 60px 60px 50px 80px {}px", desc as i32)
}

fn bump(s: Signal<u64>) {
    s.update(|v| *v += 1);
}

fn grid_row(cells: Vec<AnyElement>, template: &str, height: f32) -> View {
    view()
        .grid()
        .grid_template_columns(SharedString::from(template.to_string()))
        .items_center()
        .gap_0()
        .w_full()
        .h(px(height))
        .flex_shrink(0.0)
        .child(cells)
}

/// 一个表格单元格：对齐 + 内衬 + 1px 右分隔线（旧 `.gdfCell` padding 4/2、border-right #eee）。
fn cell(inner: Vec<AnyElement>, al: Al, pad: f32, last: bool) -> View {
    let mut v = view()
        .flex_row()
        .items_center()
        .gap_0()
        .overflow_hidden()
        .px(px(pad));
    v = match al {
        Al::L => v.justify_start(),
        Al::C => v.justify_center(),
        Al::R => v.justify_end(),
    };
    v.border_r(px(if last { 0.0 } else { 1.0 }))
        .border_color(rgb(0xEEEEEE).to_hsla())
        .child(inner)
}

/// 表头一格（旧 `.gdfColHeader`：#eee 底、右 1px #bbb、居中、加粗 14px）。
fn head_cell(label: &'static str, tip: Option<&'static str>, al: Al, last: bool) -> View {
    let t = text(if label.is_empty() {
        " ".to_string()
    } else if label == "^" {
        "▲".to_string()
    } else {
        label.to_string()
    })
    .text_size(px(if label == "^" { 7.0 } else { 14.0 }))
    .font_weight(FontWeight::BOLD)
    .text_color(rgb(0x333333).to_hsla());
    let box_ = cell(vec![if label == "^" {
        crate::ui::tip(t).into_element()
    } else {
        t.into_element()
    }], al, 2.0, last);
    let box_ = if let Some(tip) = tip {
        box_.tooltip(crate::ui::tip(text(tip.to_string()).text_size(px(12.0))))
    } else {
        box_
    };
    box_
        .h_full()
        .bg(rgb(0xEEEEEE).to_hsla())
        .border_r(px(if last { 0.0 } else { 1.0 }))
        .border_color(rgb(0xBBBBBB).to_hsla())
}

/// 行内输入（旧 `.taskEditRow input`：无边框、透明底、14px）。
/// 值不建信号：`dynamic` 重绘后其宿主即失效，改为现取工作副本 + 由 `tick` 触发刷新。
fn cell_input(
    id: String,
    draft: Draft,
    f: F,
    tick: Signal<u64>,
    ph: &'static str,
) -> AnyElement {
    let read = draft.clone();
    let rid = id.clone();
    input()
        .value(move || {
            let _ = tick.get();
            read.field_str(&rid, f)
        })
        .placeholder(ph)
        .on_change(move |t: &str| {
            let s = t.to_string();
            if draft.commit(&id, f, &s) {
                bump(tick);
            }
        })
        .text_size(px(14.0))
        .h(px(22.0))
        .w_full()
        .px_1()
        .bg(transparent_black())
        .text_color(move || theme().foreground)
        .border(px(0.0))
        .rounded(px(0.0))
        .into_element()
}

/// 15px 方形勾选（旧 `input[type=checkbox]` 缩放 .7）。
fn ms_box(on: impl Fn() -> bool + Clone + 'static, tick: Signal<u64>, toggle: impl Fn() + 'static) -> View {
    let read = on.clone();
    view()
        .w(px(11.0))
        .h(px(11.0))
        .flex_shrink(0.0)
        .rounded(px(2.0))
        .border(px(1.0))
        .border_color(rgb(0x767676).to_hsla())
        .bg(move || {
            let _ = tick.get();
            if read() {
                rgb(0x3BBF67).to_hsla()
            } else {
                transparent_white()
            }
        })
        .on_press(move || toggle())
}

/// 状态圆点（旧 `.taskStatus`：15px 圆，色随状态）。
fn status_dot(status: impl Fn() -> String + Clone + 'static, tick: Signal<u64>) -> View {
    let read = status.clone();
    let hex = move || {
        let _ = tick.get();
        status_color(Some(read().as_str()))
    };
    view()
        .w(px(15.0))
        .h(px(15.0))
        .flex_shrink(0.0)
        .rounded(px(7.5))
        .bg(move || rgb(hex()).to_hsla())
        .border(px(1.0))
        .border_color(move || {
            if status() == "STATUS_UNDEFINED" {
                rgb(0xCCCCCC).to_hsla()
            } else {
                transparent_black()
            }
        })
}

// ───────────────────────────── 配色（旧 gantt.css 的亮色令牌；深色用主题等价色） ─────────────────────────────

#[derive(Clone, Copy)]
struct Pal {
    bg: Hsla,
    line: Hsla,
    head_bg: Hsla,
    head_line: Hsla,
    head_text: Hsla,
    holy_head: Hsla,
    holy_body: Hsla,
    week_end: Hsla,
    today: Hsla,
    dep: Hsla,
    select: Hsla,
    label: Hsla,
    undef_stroke: Hsla,
    prog: Hsla,
    dark: bool,
}

fn palette() -> Pal {
    let th = theme();
    let dark = color(th.background).l < 0.5;
    if dark {
        Pal {
            bg: color(th.card),
            line: color(th.border),
            head_bg: color(th.muted),
            head_line: color(th.border),
            head_text: color(th.muted_foreground),
            holy_head: color(th.muted).opacity(0.9),
            holy_body: color(th.muted).opacity(0.35),
            week_end: color(th.border),
            today: rgb(0xE06671).to_hsla(),
            dep: rgb(0x2F97C6).to_hsla(),
            select: color(th.accent),
            label: color(th.muted_foreground),
            undef_stroke: color(th.border),
            prog: rgba(0x00000066).to_hsla(),
            dark,
        }
    } else {
        Pal {
            bg: white(),
            line: rgb(0xEEEEEE).to_hsla(),
            head_bg: rgb(0xEEEEEE).to_hsla(),
            head_line: rgb(0xBBBBBB).to_hsla(),
            head_text: rgb(0x333333).to_hsla(),
            holy_head: rgba(0xECC3B066).to_hsla(),
            holy_body: rgba(0xFFF5E682).to_hsla(),
            week_end: rgb(0xDDDDDD).to_hsla(),
            today: rgb(0xE06671).to_hsla(),
            dep: rgb(0x2F97C6).to_hsla(),
            select: rgb(0xEAF8FF).to_hsla(),
            label: rgb(0x999999).to_hsla(),
            undef_stroke: rgb(0xCCCCCC).to_hsla(),
            prog: rgba(0x00000066).to_hsla(),
            dark,
        }
    }
}

// ───────────────────────────── 时间轴网格 ─────────────────────────────

/// 网格：内容起止（毫秒）、比例（points/毫秒）、水平平移。
#[derive(Clone, Copy)]
struct Grid {
    lo: i64,
    hi: i64,
    fx: f32,
    pan: f32,
}

impl Grid {
    fn x_of(&self, ms: i64) -> f32 {
        (ms - self.lo) as f32 * self.fx - self.pan
    }

    /// 屏幕 x → 内容 x。
    fn content_x(&self, x: f32) -> f32 {
        x + self.pan
    }

    /// 内容 x → 毫秒。
    fn ms_at(&self, cx: f32) -> i64 {
        self.lo + (cx / self.fx) as i64
    }

    fn width(&self) -> f32 {
        (self.hi - self.lo) as f32 * self.fx
    }
}

/// 按缩放级别对齐网格起止（旧 `adjustDates`）。
fn grid_bounds(rows: &[GanttTaskDto], zi: usize) -> (i64, i64) {
    let (mut lo, mut hi) = (i64::MAX, i64::MIN);
    for t in rows {
        if let Some(s) = t.start {
            lo = lo.min(s);
        }
        if let Some(e) = t.end {
            hi = hi.max(e);
        }
    }
    if hi <= lo {
        let t = today_ms();
        return (t - 14 * DAY_MS, t + 14 * DAY_MS);
    }
    let z = ZOOMS[zi.min(ZOOMS.len() - 1)];
    let dlo = date_of(lo);
    let dhi = date_of(hi);
    let (a, b) = match z.key {
        "3d" => (monday_of(dlo), monday_of(dhi) + chrono::Duration::days(6)),
        "1w" | "2w" => (
            monday_of(dlo) - chrono::Duration::days(7),
            monday_of(dhi) + chrono::Duration::days(13),
        ),
        "1M" => (
            NaiveDate::from_ymd_opt(dlo.year(), dlo.month(), 1).unwrap(),
            month_end(dhi.year(), dhi.month()),
        ),
        "1Q" | "2Q" => {
            let q = (dlo.month0() / 3) * 3 + 1;
            let q2 = (dhi.month0() / 3) * 3 + 1;
            (
                NaiveDate::from_ymd_opt(dlo.year(), q, 1).unwrap(),
                month_end(dhi.year(), q2 + 2),
            )
        }
        _ => (
            NaiveDate::from_ymd_opt(dlo.year(), 1, 1).unwrap(),
            NaiveDate::from_ymd_opt(dhi.year(), 12, 31).unwrap(),
        ),
    };
    let lo_ms = a.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis();
    let hi_ms = b
        .succ_opt()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|dt| dt.and_utc().timestamp_millis())
        .unwrap_or(hi);
    (lo_ms, hi_ms.max(hi_ms))
}

fn make_grid(rows: &[GanttTaskDto], zi: usize, pan: f32) -> Grid {
    let (lo, hi) = grid_bounds(rows, zi);
    let days = ZOOMS[zi.min(ZOOMS.len() - 1)].days.max(1.0);
    let fx = (600.0 / (days * DAY_MS as f64)) as f32;
    Grid { lo, hi, fx, pan }
}

/// 两行表头单元（x 为内容坐标）。
#[derive(Clone)]
struct HC {
    x0: f32,
    x1: f32,
    label: String,
    holy: bool,
}

fn head_cells(g: &Grid, zi: usize) -> (Vec<HC>, Vec<HC>) {
    let z = ZOOMS[zi.min(ZOOMS.len() - 1)];
    let dlo = date_of(g.lo);
    let dhi = date_of(g.hi);
    let x = |d: NaiveDate| -> f32 {
        g.x_of(d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis())
    };
    let mut r1: Vec<HC> = Vec::new();
    let mut r2: Vec<HC> = Vec::new();
    let wk = |s: NaiveDate| -> String {
        let e = s + chrono::Duration::days(6);
        format!(
            "{}年{}月{}日 - {}月{}日 (第{}周)",
            s.year(),
            s.month(),
            s.day(),
            e.month(),
            e.day(),
            week_no(s)
        )
    };
    match z.key {
        "3d" | "1w" | "2w" => {
            let mut d = monday_of(dlo);
            while d <= dhi {
                let e = d + chrono::Duration::days(6);
                r1.push(HC {
                    x0: x(d),
                    x1: x(e + chrono::Duration::days(1)),
                    label: wk(d),
                    holy: false,
                });
                let mut k = d;
                while k <= e {
                    let lbl = match z.key {
                        "3d" => format!("{} {}日", day_name(k), k.day()),
                        "1w" => format!("{} ({}日)", day_name(k), k.day()),
                        _ => day_name(k).to_string(),
                    };
                    r2.push(HC {
                        x0: x(k),
                        x1: x(k + chrono::Duration::days(1)),
                        label: lbl,
                        holy: matches!(k.weekday(), Weekday::Sat | Weekday::Sun),
                    });
                    k += chrono::Duration::days(1);
                }
                d += chrono::Duration::days(7);
            }
        }
        "1M" => {
            let mut d = NaiveDate::from_ymd_opt(dlo.year(), dlo.month(), 1).unwrap();
            while d <= dhi {
                let me = month_end(d.year(), d.month());
                r1.push(HC {
                    x0: x(d),
                    x1: x(me + chrono::Duration::days(1)),
                    label: format!("{}年{}月", d.year(), d.month()),
                    holy: false,
                });
                let mut k = d;
                while k <= me {
                    r2.push(HC {
                        x0: x(k),
                        x1: x(k + chrono::Duration::days(1)),
                        label: format!("{}日", k.day()),
                        holy: matches!(k.weekday(), Weekday::Sat | Weekday::Sun),
                    });
                    k += chrono::Duration::days(1);
                }
                d = if d.month() == 12 {
                    NaiveDate::from_ymd_opt(d.year() + 1, 1, 1).unwrap()
                } else {
                    NaiveDate::from_ymd_opt(d.year(), d.month() + 1, 1).unwrap()
                };
            }
        }
        "1Q" | "2Q" | "1y" | "2y" => {
            let step: u32 = match z.key {
                "2y" => 12,
                "1y" => 6,
                "2Q" => 6,
                _ => 3,
            };
            let big = z.key == "1y" || z.key == "2y";
            let mut d = if big {
                NaiveDate::from_ymd_opt(dlo.year(), 1, 1).unwrap()
            } else {
                NaiveDate::from_ymd_opt(dlo.year(), (dlo.month0() / 3) * 3 + 1, 1).unwrap()
            };
            while d <= dhi {
                let end = add_months(d, step) - chrono::Duration::days(1);
                let label1 = if z.key == "2y" {
                    format!("{}年", d.year())
                } else if z.key == "1y" {
                    let half = if d.month() <= 6 { "上半年" } else { "下半年" };
                    format!("{}年 {}", d.year(), half)
                } else {
                    format!("{}年 第{}季度", d.year(), d.month0() / 3 + 1)
                };
                r1.push(HC {
                    x0: x(d),
                    x1: x(end + chrono::Duration::days(1)),
                    label: label1,
                    holy: false,
                });
                if z.key == "2y" {
                    for h in 0..2u32 {
                        let hs = add_months(d, h * 6);
                        let he = add_months(d, h * 6 + 6) - chrono::Duration::days(1);
                        r2.push(HC {
                            x0: x(hs),
                            x1: x(he + chrono::Duration::days(1)),
                            label: if h == 0 { "上半年".to_string() } else { "下半年".to_string() },
                            holy: false,
                        });
                    }
                } else {
                    for m in 0..step {
                        let md = add_months(d, m);
                        if md > end {
                            break;
                        }
                        let me = month_end(md.year(), md.month());
                        r2.push(HC {
                            x0: x(md),
                            x1: x(me + chrono::Duration::days(1)),
                            label: if big {
                                // 旧 date.js 的 MMMM 未中文化 → 英文月名
                                format!("{}月", md.month0() + 1)
                            } else {
                                format!("{}月", md.month())
                            },
                            holy: false,
                        });
                    }
                }
                d = add_months(d, step);
            }
        }
        _ => {}
    }
    (r1, r2)
}


fn add_months(d: NaiveDate, n: u32) -> NaiveDate {
    let total = d.year() * 12 + d.month0() as i32 + n as i32;
    NaiveDate::from_ymd_opt(total.div_euclid(12), (total.rem_euclid(12) as u32) + 1, 1).unwrap()
}

// ───────────────────────────── 时间轴绘制 ─────────────────────────────

/// 绘制范围（表头带与体表带分开画，实现旧页的表头吸顶）。
#[derive(Clone, Copy, PartialEq)]
enum PaintMode {
    All,
    Head,
    Body,
}

fn paint_gantt(
    g: &Grid,
    zi: usize,
    rows: &[GanttTaskDto],
    sel: Option<&str>,
    pal: &Pal,
    mode: PaintMode,
    fill_h: f32,
) -> Painter {
    let _ = &sel;
    let vw = g.width().max(1.0);
    let h = if mode == PaintMode::Body {
        (ROW_H * rows.len().max(1) as f32).max(fill_h)
    } else {
        AXIS_H + ROW_H * rows.len().max(1) as f32
    };
    let mut p = Painter::new().fill_color(pal.bg).fill_rect(0.0, 0.0, vw, h);
    if mode != PaintMode::Body {
    let (r1, r2) = head_cells(g, zi);
    p = p.fill_color(pal.head_bg).fill_rect(0.0, 0.0, vw, AXIS_H);
    for c in r1.iter() {
        if c.holy {
            p = p.fill_color(pal.holy_head).fill_rect(c.x0, 0.0, c.x1 - c.x0, HEAD_ROW_H);
        }
        p = p.stroke_color(pal.head_line).line_width(px(1.0));
        p = p.begin_path().move_to(c.x0, 0.0).line_to(c.x0, HEAD_ROW_H).stroke();
        p = p
            .fill_color(pal.head_text)
            .font("14px sans-serif")
            .text_align(CanvasTextAlign::Center)
            .text_baseline(CanvasTextBaseline::Middle)
            .fill_text_max_width(&c.label, (c.x0 + c.x1) / 2.0, HEAD_ROW_H / 2.0, px((c.x1 - c.x0 - 6.0).max(1.0)));
    }
    for c in r2.iter() {
        if c.holy {
            p = p
                .fill_color(pal.holy_head)
                .fill_rect(c.x0, HEAD_ROW_H, c.x1 - c.x0, HEAD_ROW_H);
        }
        p = p.stroke_color(pal.head_line).line_width(px(1.0));
        p = p
            .begin_path()
            .move_to(c.x0, HEAD_ROW_H)
            .line_to(c.x0, AXIS_H)
            .stroke();
        p = p
            .fill_color(pal.head_text)
            .font("10px sans-serif")
            .text_align(CanvasTextAlign::Center)
            .text_baseline(CanvasTextBaseline::Middle)
            .fill_text_max_width(
                &c.label,
                (c.x0 + c.x1) / 2.0,
                HEAD_ROW_H * 1.5,
                px((c.x1 - c.x0 - 4.0).max(1.0)),
            );
    }
    p = p.fill_color(pal.head_line).fill_rect(0.0, AXIS_H - 2.0, vw, 2.0);

    }
    if mode != PaintMode::Head {
        // 体表画布在表头带之下：局部 y=0 即内容 y=AXIS_H（不用 transform，D2D 后端下平移后内容不落地）
        let dy = -AXIS_H;
        let ay = AXIS_H + dy;

    // 周末列淡底 + 周界点线（仅日粒度级别有意义）
    let day_level = matches!(ZOOMS[zi].key, "3d" | "1w" | "2w" | "1M");
    if day_level {
        let mut d = date_of(g.lo);
        while d <= date_of(g.hi) {
            let x0 = g.x_of(
                d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp_millis(),
            );
            let x1 = g.x_of(
                (d + chrono::Duration::days(1))
                    .and_hms_opt(0, 0, 0)
                    .unwrap()
                    .and_utc()
                    .timestamp_millis(),
            );
            if x1 > 0.0 && x0 < vw {
                if matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
                    p = p
                        .fill_color(pal.holy_body)
                        .fill_rect(x0, ay, x1 - x0, h - ay);
                }
                if d.weekday() == Weekday::Sat {
                    // 旧 `.ganttTable td.end`：2px 点线 #ddd
                    let mut y = ay;
                    p = p.fill_color(pal.week_end);
                    while y < h {
                        p = p.fill_rect(x1 - 2.0, y, 2.0, 3.0);
                        y += 6.0;
                    }
                }
            }
            d += chrono::Duration::days(1);
        }
    }

    // 行分隔线 + 选中行底
    let mut idx = 0usize;
    for t in rows {
        let y0 = ay + idx as f32 * ROW_H;
        if sel == Some(t.id.as_str()) {
            p = p.fill_color(pal.select).fill_rect(0.0, y0, vw, ROW_H);
        }
        p = p.fill_color(pal.line).fill_rect(0.0, y0 + ROW_H - 1.0, vw, 1.0);
        idx += 1;
    }
    // 空行行线：旧页行线铺满整个体表区
    let mut fy = ay + idx as f32 * ROW_H + ROW_H - 1.0;
    while fy < h {
        p = p.fill_color(pal.line).fill_rect(0.0, fy, vw, 1.0);
        fy += ROW_H;
    }

    // 依赖线（先画，压在条下）
    let rect_of = |t: &GanttTaskDto, i: usize| -> Option<(f32, f32, f32, f32)> {
        let s = t.start?;
        let e = t.end.unwrap_or(s);
        let x0 = g.x_of(s);
        let w = ((e - s) as f32 * g.fx).max(1.0);
        Some((x0, ay + i as f32 * ROW_H + BAR_Y, w, BAR_H))
    };
    for (i, t) in rows.iter().enumerate() {
        if t.depends.is_empty() {
            continue;
        }
        for dep in split_depends(&t.depends) {
            let Some(j) = rows.iter().position(|r| r.id == dep) else {
                continue;
            };
            let (Some(from), Some(to)) = (rect_of(t, i), rect_of(&rows[j], j)) else {
                continue;
            };
            // 前驱 = dep（rows[j]）→ 后继 = t（rows[i]）：FS 依赖
            let (from, to) = if j < i { (to, from) } else { (from, to) };
            let (fs, fsy, fw) = (from.0, from.1 + from.3 / 2.0, from.2);
            let (ts, tsy) = (to.0, to.1 + to.3 / 2.0);
            let fx2 = fs + fw;
            let r = 5.0f32;
            let mx = fx2 + ((ts - fx2) / 2.0 - r).max(0.0);
            let up = tsy > fsy;
            let fup = if up { 1.0 } else { -1.0 };
            p = p
                .stroke_color(pal.dep)
                .line_width(px(2.5))
                .begin_path()
                .move_to(fx2, fsy)
                .line_to(mx, fsy)
                .line_to(mx + (r * if ts > mx { 1.0 } else { -1.0 }), fsy + fup * r)
                .line_to(mx + (r * if ts > mx { 1.0 } else { -1.0 }), tsy - fup * r)
                .line_to(ts - 4.0, tsy)
                .stroke();
            // 箭头（旧为 link.png，这里用同色小三角）
            p = p
                .fill_color(pal.dep)
                .begin_path()
                .move_to(ts, tsy)
                .line_to(ts - 6.0, tsy - 4.0)
                .line_to(ts - 6.0, tsy + 4.0)
                .close_path()
                .fill();
        }
    }

    // 条形
    let mut idx = 0usize;
    for t in rows {
        let y = ay + idx as f32 * ROW_H + BAR_Y;
        if let (Some(s), Some(x0)) = (t.start, t.start.map(|s| g.x_of(s))) {
            let e = t.end.unwrap_or(s);
            let w = ((e - s) as f32 * g.fx).max(1.0);
            let st = t.status.as_deref().unwrap_or("STATUS_UNDEFINED");
            let hex = status_color(Some(st));
            let base = rgb(hex).to_hsla();
            // 条体（旧 rx=2：本后端不支持 RoundRect 路径，2px 圆角在 20px 条高上不可见，直接矩形）
            p = p
                .fill_color(base)
                .fill_rect(x0, y, w.max(3.0), BAR_H);
            if st == "STATUS_UNDEFINED" {
                p = p
                    .stroke_color(pal.undef_stroke)
                    .line_width(px(1.0))
                    .stroke_rect(bounds(
                        point(px(x0 + 0.5), px(y + 0.5)),
                        size(px(w.max(3.0) - 1.0), px(BAR_H - 1.0)),
                    ));
            }
            // 父任务：顶部 3px 黑条（旧 isParent()；has_child 由下一行层级更深推得）
            let is_parent = rows
                .get(idx + 1)
                .is_some_and(|n| n.level > t.level)
                || t.has_child;
            if is_parent {
                p = p
                    .fill_color(black())
                    .fill_rect(x0, y, w.max(3.0), 3.0);
            }
            // 进度覆盖 + 百分比
            if t.progress > 0.0 {
                let pw = (w * (t.progress.min(100.0) as f32 / 100.0)).max(1.0);
                p = p
                    .fill_color(pal.prog)
                    .fill_rect(x0, y + BAR_H * 0.2, pw, BAR_H * 0.6);
                if w > 50.0 {
                    let inside = t.progress > 90.0;
                    let tx = if inside { x0 + w - 40.0 } else { x0 + pw + 5.0 };
                    let label = if t.progress > 100.0 {
                        format!("!!! {}%", t.progress)
                    } else {
                        format!("{}%", t.progress)
                    };
                    let col = if matches!(st, "STATUS_ACTIVE" | "STATUS_DONE" | "STATUS_FAILED") {
                        white()
                    } else {
                        rgb(0x888888).to_hsla()
                    };
                    p = p
                        .fill_color(col)
                        .font(if t.progress > 100.0 {
                            "bold 10px sans-serif"
                        } else {
                            "10px sans-serif"
                        })
                        .text_align(if inside {
                            CanvasTextAlign::Right
                        } else {
                            CanvasTextAlign::Left
                        })
                        .text_baseline(CanvasTextBaseline::Middle)
                        .fill_text(&label, tx, y + BAR_H / 2.0);
                }
            }
            // 里程碑（旧 18px milestone.png：白菱形 + 灰边 + 中心红方）
            for (ms, cx) in [
                (t.start_is_milestone, x0),
                (t.end_is_milestone, x0 + w),
            ] {
                if !ms {
                    continue;
                }
                let cy = y + BAR_H / 2.0;
                p = p
                    .fill_color(white())
                    .stroke_color(rgb(0x888888).to_hsla())
                    .line_width(px(1.0))
                    .begin_path()
                    .move_to(cx, cy - 9.0)
                    .line_to(cx + 9.0, cy)
                    .line_to(cx, cy + 9.0)
                    .line_to(cx - 9.0, cy)
                    .close_path()
                    .fill()
                    .stroke();
                p = p
                    .fill_color(rgb(0xB8432F).to_hsla())
                    .fill_rect(cx - 3.0, cy - 3.0, 6.0, 6.0);
            }
            // 任务名标签（条右 20px，#999 12px）
            p = p
                .fill_color(pal.label)
                .font("12px sans-serif")
                .text_align(CanvasTextAlign::Left)
                .text_baseline(CanvasTextBaseline::Middle)
                .fill_text_max_width(
                    &t.name,
                    x0 + w + 20.0,
                    y + BAR_H / 2.0,
                    px((vw - x0 - w - 24.0).max(10.0)),
                );
        }
        idx += 1;
    }

    // 今天线（旧 `.ganttTodaySVG`：2px #e06671 虚线 2,2）
    let tx = g.x_of(today_ms());
    if tx > 0.0 && tx < vw {
        let mut y = ay;
        p = p.fill_color(pal.today);
        while y < h {
            p = p.fill_rect(tx - 1.0, y, 2.0, 3.0);
            y += 5.0;
        }
    }
    }
    p
}

/// 命中测试：返回 (任务 id, 拖动方式)。
fn hit_bar(
    g: &Grid,
    rows: &[GanttTaskDto],
    x: f32,
    y: f32,
) -> Option<(String, DragMode)> {
    if y < AXIS_H {
        return None;
    }
    let i = ((y - AXIS_H) / ROW_H).floor() as usize;
    let t = rows.get(i)?;
    let s = t.start?;
    let e = t.end.unwrap_or(s);
    let x0 = g.x_of(s);
    let w = ((e - s) as f32 * g.fx).max(1.0);
    let y0 = AXIS_H + i as f32 * ROW_H;
    if y < y0 || y > y0 + ROW_H {
        return None;
    }
    if x < x0 - ZONE || x > x0 + w + ZONE {
        return None;
    }
    let mode = if x - x0 <= ZONE {
        DragMode::Left
    } else if x0 + w - x <= ZONE {
        DragMode::Right
    } else {
        DragMode::Move
    };
    Some((t.id.clone(), mode))
}

// ───────────────────────────── 任务表单（旧 TASKSEDIT 完整编辑器 openFullEditor） ─────────────────────────────

#[derive(Clone)]
struct Form {
    open: Signal<bool>,
    /// 被编辑任务 id；`is_new` 时新增。
    editing: Signal<String>,
    is_new: Signal<bool>,
    code: Signal<String>,
    name: Signal<String>,
    start: Signal<String>,
    end: Signal<String>,
    dur: Signal<String>,
    status: Signal<String>,
    prog: Signal<String>,
    resp: Signal<String>,
    desc: Signal<String>,
    sm: Signal<bool>,
    em: Signal<bool>,
    error: Signal<Option<SharedString>>,
}

impl Form {
    fn new() -> Self {
        Form {
            open: signal(false),
            editing: signal(String::new()),
            is_new: signal(true),
            code: signal(String::new()),
            name: signal(String::new()),
            start: signal(String::new()),
            end: signal(String::new()),
            dur: signal("1".to_string()),
            status: signal("STATUS_ACTIVE".to_string()),
            prog: signal("0".to_string()),
            resp: signal(String::new()),
            desc: signal(String::new()),
            sm: signal(false),
            em: signal(false),
            error: signal(Option::<SharedString>::None),
        }
    }

    /// 打开表单（`task = None` = 新增，沿用旧页默认值）。
    fn open_for(&self, task: Option<&GanttTaskDto>) {
        self.error.set(None);
        match task {
            Some(t) => {
                self.editing.set(t.id.clone());
                self.is_new.set(false);
                self.code.set(t.code.clone().unwrap_or_default());
                self.name.set(t.name.clone());
                self.start.set(t.start.map(ms_to_date).unwrap_or_default());
                self.end.set(t.end.map(ms_to_date).unwrap_or_default());
                self.dur.set(t.duration.unwrap_or(0).max(0).to_string());
                self.status
                    .set(t.status.clone().unwrap_or_else(|| "STATUS_ACTIVE".into()));
                self.prog.set(format!("{}", t.progress));
                self.resp.set(t.responsible.clone().unwrap_or_default());
                self.desc.set(t.description.clone().unwrap_or_default());
                self.sm.set(t.start_is_milestone);
                self.em.set(t.end_is_milestone);
            }
            None => {
                self.editing.set(String::new());
                self.is_new.set(true);
                self.code.set(String::new());
                self.name.set(String::new());
                let today = ms_to_date(today_ms());
                self.start.set(today.clone());
                self.end.set(ms_to_date(today_ms() + DAY_MS));
                self.dur.set("1".to_string());
                self.status.set("STATUS_ACTIVE".to_string());
                self.prog.set("0".to_string());
                self.resp.set(String::new());
                self.desc.set(String::new());
                self.sm.set(false);
                self.em.set(false);
            }
        }
        self.open.set(true);
    }

    /// 校验并写入工作副本；返回错误消息（`None` = 已提交）。
    fn save(&self, draft: &Draft) -> Option<SharedString> {
        if self.name.get().trim().is_empty() {
            return Some("字段错误：任务名称必填".into());
        }
        let start = date_to_ms(&self.start.get()).unwrap_or_else(today_ms);
        let dur = self
            .dur
            .get()
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|d| *d >= 0)
            .unwrap_or(1);
        let end = date_to_ms(&self.end.get())
            .filter(|e| *e >= start)
            .unwrap_or(start + dur * DAY_MS);
        let dur = ((end - start) / DAY_MS).max(0);
        let prog = self
            .prog
            .get()
            .trim()
            .replace('%', "")
            .parse::<f64>()
            .unwrap_or(0.0)
            .max(0.0);
        let id = if self.is_new.get() {
            draft.next_tmp_id()
        } else {
            self.editing.get()
        };
        let level = if self.is_new.get() {
            0
        } else {
            draft
                .rows()
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.level)
                .unwrap_or(0)
        };
        let task = GanttTaskDto {
            id: id.clone(),
            name: self.name.get().trim().to_string(),
            progress: prog,
            progress_by_worklog: false,
            relevance: 0,
            ty: String::new(),
            type_id: String::new(),
            description: Some(self.desc.get()),
            code: {
                let c = self.code.get();
                if c.is_empty() {
                    None
                } else {
                    Some(c)
                }
            },
            level,
            status: Some(self.status.get()),
            depends: draft
                .rows()
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.depends.clone())
                .unwrap_or_default(),
            can_write: true,
            start: Some(start),
            duration: Some(dur),
            end: Some(end),
            start_is_milestone: self.sm.get(),
            end_is_milestone: self.em.get(),
            collapsed: false,
            assigs: vec![],
            has_child: false,
            responsible: Some(self.resp.get()),
        };
        let is_new = self.is_new.get();
        draft.upsert(task, is_new);
        None
    }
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

fn form_row(label: &'static str, inner: impl IntoElement) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            text(label)
                .w(px(86.0))
                .flex_shrink(0.0),
        )
        .child(view().flex_1().min_w(px(0.0)).child(inner))
}

fn task_dialog(form: Form, draft: Draft, rev: Signal<u64>, tick: Signal<u64>, status: Signal<SharedString>) -> If {
    when(form.open, move || {
        let f = form.clone();
        let d = draft.clone();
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
                    .w(px(600.0))
                    .max_h(px(560.0))
                    .gap_3()
                    .p_5()
                    .rounded(px(10.0))
                    .bg(move || theme().card)
                    .text_color(move || theme().card_foreground)
                    .border(px(1.0))
                    .border_color(move || theme().border)
                    .child(
                        text(move || if form.is_new.get() { "新增任务" } else { "编辑任务" })
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(form_row("任务编码", field(f.code.clone(), "")))
                    .child(form_row("任务名称 *", field(f.name.clone(), "任务名称")))
                    .child(form_row(
                        "开始日期",
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .child(crate::ui::date_field(
                                        {
                                            let s = f.start.clone();
                                            move || s.get()
                                        },
                                        {
                                            let s = f.start.clone();
                                            move |v| s.set(v)
                                        },
                                        "YYYY-MM-DD",
                                        30.0,
                                        -1.0,
                                        || {},
                                    )),
                            )
                            .child(checkbox_row("里程碑", f.sm.clone())),
                    ))
                    .child(form_row(
                        "结束日期",
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .child(crate::ui::date_field(
                                        {
                                            let s = f.end.clone();
                                            move || s.get()
                                        },
                                        {
                                            let s = f.end.clone();
                                            move |v| s.set(v)
                                        },
                                        "YYYY-MM-DD",
                                        30.0,
                                        -1.0,
                                        || {},
                                    )),
                            )
                            .child(checkbox_row("里程碑", f.em.clone())),
                    ))
                    .child(form_row("工期(天)", field(f.dur.clone(), "")))
                    .child(form_row(
                        "状态",
                        select_status(f.status.clone()),
                    ))
                    .child(form_row("进度(%)", field(f.prog.clone(), "")))
                    .child(form_row("负责人", field(f.resp.clone(), "")))
                    .child(form_row("描述", field(f.desc.clone(), "")))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(view().flex_1().min_w(px(0.0)).child(
                                dynamic(move || {
                                    let err = form.error.get();
                                    match err {
                                        Some(e) => text(e.to_string())
                                            .text_size(px(12.5))
                                            .text_color(rgb(0xD13438).to_hsla())
                                            .into_element(),
                                        None => view().into_element(),
                                    }
                                })
                            ))
                            .child(ui::ghost_button("取消", {
                                let f2 = form.clone();
                                move || f2.open.set(false)
                            }))
                            .child(ui::primary_button("保存", {
                                let f2 = form.clone();
                                let d2 = draft.clone();
                                move || match f2.save(&d2) {
                                    Some(e) => f2.error.set(Some(e)),
                                    None => {
                                        f2.open.set(false);
                                        bump(rev);
                                        bump(tick);
                                        status.set("".into());
                                    }
                                }
                            })),
                    ),
            )
    })
}

/// 表单里的状态下拉（旧 CHANGE_STATUS 六项）。
fn select_status(status: Signal<String>) -> AnyElement {
    let items = move || {
        STATUSES
            .iter()
            .map(|(k, n, _)| SelectItem::new(*k, *n))
            .collect::<Vec<_>>()
    };
    select().popup_class(crate::ui::POPUP_CLASS)
        .items(items)
        .value(move || SelectValue::Controlled(Some(SharedString::from(status.get()))))
        .trigger(sel_trigger(
            move || status_name(Some(status.get().as_str())).to_string(),
            None,
            30.0,
        ))
        .h(px(30.0))
        .w_full()
        .on_change(move |v: &Option<SharedString>| {
            if let Some(v) = v {
                status.set(v.to_string());
            }
        })
        .into_element()
}

/// 自选绘制的下拉触发器（NSH select 默认触发器不画文字）。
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
        Some(w) => v.w(px(w)),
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

// ───────────────────────────── 按钮栏（旧 GANTBUTTONS） ─────────────────────────────

fn gbtn(
    glyph: &'static str,
    title: &'static str,
    enabled: bool,
    on: Rc<dyn Fn()>,
) -> AnyElement {
    view()
        .w(px(30.0))
        .h(px(36.0))
        .flex_row()
        .items_center()
        .justify_center()
        .flex_shrink(0.0)
        .opacity(if enabled { 1.0 } else { 0.35 })
        .hover(|s| s.bg(rgb(0x00000014).to_hsla()))
        .tooltip(crate::ui::tip(text(title.to_string()).text_size(px(12.0))))
        .when(enabled, |v| v.on_press(move || on()))
        .child(
            text(glyph)
                .text_size(px(16.0))
                .text_color(rgb(0x000000).to_hsla()),
        )
        .into_element()
}

fn gbtn_sep_raw() -> View {
    view()
        .w(px(1.0))
        .h(px(22.0))
        .flex_shrink(0.0)
        .mx(px(10.0))
        .bg(rgb(0xDADADA).to_hsla())
}

/// 分隔线（旧 `.ganttButtonSeparator`：1px #dadada + 左右 10px）。
fn gbtn_sep() -> AnyElement {
    gbtn_sep_raw().into_element()
}

/// 17px 描边图标按钮（旧页用 feather SVG：导入 ↓、导出 ↑、保存 磁盘）。
fn gbtn_svg(title: &'static str, kind: u8, on: Rc<dyn Fn()>) -> AnyElement {
    view()
        .w(px(30.0))
        .h(px(36.0))
        .flex_row()
        .items_center()
        .justify_center()
        .flex_shrink(0.0)
        .hover(|s| s.bg(rgb(0x00000014).to_hsla()))
        .tooltip(crate::ui::tip(text(title.to_string()).text_size(px(12.0))))
        .on_press(move || on())
        .child(
            canvas(move || paint_glyph(kind))
                .w(px(17.0))
                .h(px(17.0))
                .into_element(),
        )
        .into_element()
}

/// 按钮栏（旧 `GANTBUTTONS`：18 枚 + 分隔线，顺序与 `title` 逐字照抄）。
fn button_bar(
    draft: Draft,
    rev: Signal<u64>,
    tick: Signal<u64>,
    act: Rc<dyn Fn(Act)>,
    save: Rc<dyn Fn()>,
    exp: Rc<dyn Fn()>,
    imp: Rc<dyn Fn()>,
) -> AnyElement {
    dynamic(move || {
        let _ = rev.get();
        let _ = tick.get();
        let d = draft.clone();
        let r = rev;
        let t = tick;
        let pick = {
            let a = act.clone();
            move |x: Act| -> Rc<dyn Fn()> {
                let a = a.clone();
                Rc::new(move || a(x))
            }
        };
        let split_to = {
            let d = d.clone();
            move |pct: f32| -> Rc<dyn Fn()> {
                let d2 = d.clone();
                Rc::new(move || {
                    d2.set_left(pct);
                    bump(r);
                    bump(t);
                })
            }
        };
        view()
            .flex_row()
            .items_center()
            .h(px(45.0))
            .flex_shrink(0.0)
            .pl(px(10.0))
            .border_b(px(1.0))
            .border_color(rgb(0x959595).to_hsla())
            .child(gbtn("\u{21B6}", "撤销", d.can_undo(), pick(Act::Undo)))
            .child(gbtn("\u{21B7}", "重做", d.can_redo(), pick(Act::Redo)))
            .child(gbtn_sep())
            .child(gbtn("\u{2912}", "在上方插入", true, pick(Act::InsertAbove)))
            .child(gbtn("\u{2913}", "在下方插入", true, pick(Act::InsertBelow)))
            .child(gbtn_sep())
            .child(gbtn("\u{21E4}", "升级", true, pick(Act::Outdent)))
            .child(gbtn("\u{21E5}", "降级", true, pick(Act::Indent)))
            .child(gbtn_sep())
            .child(gbtn("\u{2191}", "上移", true, pick(Act::Up)))
            .child(gbtn("\u{2193}", "下移", true, pick(Act::Down)))
            .child(gbtn_sep())
            .child(gbtn("\u{229E}", "全部展开", true, pick(Act::ExpandAll)))
            .child(gbtn("\u{229F}", "全部折叠", true, pick(Act::CollapseAll)))
            .child(gbtn_sep())
            .child(gbtn("\u{2212}", "缩小", true, pick(Act::ZoomOut)))
            .child(gbtn("\u{FF0B}", "放大", true, pick(Act::ZoomIn)))
            .child(gbtn_sep())
            .child(gbtn_split("右侧最大化", 0, split_to(0.1)))
            .child(gbtn_split("平均显示", 1, split_to(50.0)))
            .child(gbtn_split("左侧最大化", 2, split_to(100.0)))
            .child(gbtn_sep())
            .child(gbtn_svg("导入甘特图数据（JSON）", 0, imp.clone()))
            .child(gbtn_svg("导出甘特图数据（XLSX / JSON / CSV / TXT）", 1, exp.clone()))
            .child(gbtn_sep())
            .child(gbtn_svg("保存甘特图数据到数据库", 2, save.clone()))
            .child(gbtn_sep())
            .into_element()
    })
}

/// splitter 三档按钮（旧 teamworkIcon F/O/R：用几何形状等价表达）。
fn gbtn_split(title: &'static str, mode: u8, on: Rc<dyn Fn()>) -> AnyElement {
    let bar = |w: f32| {
        view()
            .w(px(w))
            .h_full()
            .flex_shrink(0.0)
            .bg(rgb(0x666666).to_hsla())
            .into_element()
    };
    view()
        .w(px(30.0))
        .h(px(36.0))
        .flex_row()
        .items_center()
        .justify_center()
        .flex_shrink(0.0)
        .hover(|s| s.bg(rgb(0x00000014).to_hsla()))
        .tooltip(crate::ui::tip(text(title.to_string()).text_size(px(12.0))))
        .on_press(move || on())
        .child(
            view()
                .w(px(16.0))
                .h(px(12.0))
                .flex_row()
                .gap_0()
                .border(px(1.0))
                .border_color(rgb(0x666666).to_hsla())
                .child(match mode {
                    0 => bar(4.0),
                    1 => view().w(px(8.0)).h_full().flex_shrink(0.0).border_r(px(1.0)).border_color(rgb(0x666666).to_hsla()).into_element(),
                    _ => bar(12.0),
                })
                .into_element(),
        )
        .into_element()
}

fn paint_glyph(kind: u8) -> Painter {
    let c = rgb(0x000000).to_hsla();
    let p = Painter::new().stroke_color(c).fill_color(c).line_width(px(1.6));
    // 托盘（导入/导出共用）：底部 U 形
    let tray = |p: Painter| {
        p.begin_path()
            .move_to(1.5, 13.0)
            .line_to(1.5, 15.0)
            .line_to(15.5, 15.0)
            .line_to(15.5, 13.0)
            .stroke()
    };
    match kind {
        0 => {
            let p = tray(p);
            p.begin_path()
                .move_to(8.5, 1.5)
                .line_to(8.5, 10.5)
                .move_to(5.0, 7.0)
                .line_to(8.5, 10.5)
                .line_to(12.0, 7.0)
                .stroke()
        }
        1 => {
            let p = tray(p);
            p.begin_path()
                .move_to(8.5, 10.5)
                .line_to(8.5, 1.5)
                .move_to(5.0, 5.0)
                .line_to(8.5, 1.5)
                .line_to(12.0, 5.0)
                .stroke()
        }
        _ => {
            // 磁盘：外框 + 上右斜角 + 内标签
            let p = p.begin_path().move_to(13.5, 1.5).line_to(1.5, 1.5).line_to(1.5, 15.5).line_to(15.5, 15.5).line_to(15.5, 3.5).close_path().stroke();
            p.begin_path()
                .move_to(4.5, 15.5)
                .line_to(4.5, 9.5)
                .line_to(12.5, 9.5)
                .line_to(12.5, 15.5)
                .stroke()
                .begin_path()
                .move_to(4.5, 1.5)
                .line_to(4.5, 5.5)
                .line_to(11.5, 5.5)
                .stroke()
        }
    }
}

// ───────────────────────────── 状态盒（旧 CHANGE_STATUS 弹层） ─────────────────────────────

fn status_box(
    menu: Signal<Option<(String, f32, f32)>>,
    draft: Draft,
    tick: Signal<u64>,
) -> AnyElement {
    dynamic(move || {
        let _ = tick.get();
        match menu.get() {
            None => view().into_element(),
            Some((id, x, y)) => {
                let cur = draft.status_of(&id).unwrap_or_default();
                let dots: Vec<AnyElement> = STATUSES
                    .iter()
                    .map(|(k, n, hex)| {
                        let k = k.to_string();
                        let n = *n;
                        let dd = draft.clone();
                        let idd = id.clone();
                        let sel = cur == k;
                        view()
                            .w(px(15.0))
                            .h(px(15.0))
                            .flex_shrink(0.0)
                            .rounded(px(7.5))
                            .bg(rgb(*hex).to_hsla())
                            .border(px(if sel { 2.0 } else { 0.0 }))
                            .border_color(rgb(0x666666).to_hsla())
                            .tooltip(crate::ui::tip(text(n.to_string()).text_size(px(12.0))))
                            .on_press(move || {
                                dd.set_status(&idd, &k);
                                menu.set(None);
                                bump(tick);
                            })
                            .into_element()
                    })
                    .collect();
                view()
                    .absolute()
                    .inset_0()
                    .child(
                        view()
                            .absolute()
                            .flex_row()
                            .gap_1()
                            .p_1()
                            .rounded(px(3.0))
                            .border(px(1.0))
                            .border_color(rgb(0xA0A0A0).to_hsla())
                            .bg(move || theme().card)
                            .top(px((y - 34.0).max(4.0)))
                            .left(px(x.max(8.0)))
                            .child(dots),
                    )
                    .on_press(move || menu.set(None))
                    .into_element()
            }
        }
    })
}

// ───────────────────────────── 任务表（旧 TASKSEDITHEAD + TASKROW） ─────────────────────────────

fn table_head(tpl: &str) -> AnyElement {
    grid_row(
        vec![
            head_cell("", None, Al::R, false).into_element(),
            head_cell("", None, Al::C, false).into_element(),
            head_cell("任务编码", None, Al::C, false).into_element(),
            head_cell("任务名称", None, Al::L, false).into_element(),
            head_cell("^", Some("开始日期是里程碑。"), Al::C, false).into_element(),
            head_cell("开始日期", None, Al::C, false).into_element(),
            head_cell("^", Some("结束日期是里程碑。"), Al::C, false).into_element(),
            head_cell("结束日期", None, Al::C, false).into_element(),
            head_cell("工期(天)", None, Al::C, false).into_element(),
            head_cell("进度(%)", None, Al::C, false).into_element(),
            head_cell("依赖项", None, Al::C, false).into_element(),
            head_cell("负责人", None, Al::C, false).into_element(),
            head_cell("描述", None, Al::L, true).into_element(),
        ],
        tpl,
        AXIS_H,
    )
    .border_b(px(2.0))
    .border_color(rgb(0xBBBBBB).to_hsla())
    .into_element()
}

/// 左任务表（含表头；表头随旧页吸顶，故单独由 `table_head` 提供）。
fn task_table(
    draft: Draft,
    rev: Signal<u64>,
    tick: Signal<u64>,
    form: Form,
    menu: Signal<Option<(String, f32, f32)>>,
    tpl: String,
) -> AnyElement {
    dynamic(move || {
        let _ = rev.get();
        let rows = draft.visible();
        let all = draft.rows();
        let sel = draft.selected_id();
        let mut out: Vec<AnyElement> = Vec::with_capacity(rows.len());
        for (i, t) in rows.iter().enumerate() {
            let id = t.id.clone();
            let is_sel = sel.as_deref() == Some(id.as_str());
            let has_child = all
                .iter()
                .position(|x| x.id == id)
                .is_some_and(|j| all.get(j + 1).is_some_and(|n| n.level > t.level));
            let indent = t.level.max(0) as f32 * LEVEL_PX;
            let d = draft.clone();
            let f = form.clone();
            let cells_vec: Vec<AnyElement> = vec![
                // 1. 行号 + ✎（点击开表单，旧 `#symbol-edit`）
                cell(
                    vec![
                        text(format!("{}", i + 1))
                            .text_size(px(14.0))
                            .text_color(rgb(0x666666).to_hsla())
                            .into_element(),
                        text("\u{270E}")
                            .text_size(px(10.0))
                            .text_color(rgb(0x888888).to_hsla())
                            .into_element(),
                    ],
                    Al::R,
                    4.0,
                    false,
                )
                .on_press_down({
                    let f2 = form.clone();
                    let d2 = draft.clone();
                    let t2 = t.clone();
                    move |_: &PressEvent| {
                        f2.open_for(Some(&t2));
                        d2.select(Some(t2.id.clone()));
                        bump(rev);
                    }
                })
                .into_element(),
                // 2. 状态圆点（点击开状态盒）
                cell(
                    vec![status_dot({ let d = draft.clone(); let s2 = id.clone(); move || d.status_of(&s2).unwrap_or_default() }, tick).into_element()],
                    Al::C,
                    2.0,
                    false,
                )
                .on_press_down({
                    let m = menu;
                    let idd = id.clone();
                    move |e: &PressEvent| {
                        m.set(Some((idd.clone(), e.page_position.x.0, e.page_position.y.0)));
                    }
                })
                .into_element(),
                // 3-4. 编码 / 名称
                cell(
                    vec![cell_input(id.clone(), draft.clone(), F::Code, tick, "")],
                    Al::L,
                    2.0,
                    false,
                )
                .into_element(),
                {
                    let mut inner: Vec<AnyElement> = Vec::new();
                    if has_child {
                        let dd = draft.clone();
                        let idd = id.clone();
                        let collapsed = dd.is_collapsed(&idd);
                        inner.push(
                            view()
                                .w(px(16.0))
                                .h(px(16.0))
                                .flex_shrink(0.0)
                                .mr(px(2.0))
                                .flex_row()
                                .items_center()
                                .justify_center()
                                .border(px(1.0))
                                .border_color(rgb(0xBBBBBB).to_hsla())
                                .bg(rgb(0xFFFFFF).to_hsla())
                                .child(
                                    text(if collapsed { "+" } else { "−" })
                                        .text_size(px(12.0))
                                        .text_color(rgb(0x333333).to_hsla()),
                                )
                                .on_press(move || {
                                    dd.toggle_collapse(&idd);
                                    bump(rev);
                                })
                                .into_element(),
                        );
                    }
                    inner.push(cell_input(
                        id.clone(),
                        draft.clone(),
                        F::Name,
                        tick,
                        "任务名称",
                    ));
                    cell(inner, Al::L, 0.0, false)
                        .pl(px(NAME_PAD + indent - 18.0 + 2.0))
                        .into_element()
                },
                // 5. 开始里程碑
                cell(
                    vec![ms_box(
                        {
                            let dd = draft.clone();
                            let idd = id.clone();
                            move || dd.milestone_on(&idd, true)
                        },
                        tick,
                        {
                            let dd = draft.clone();
                            let idd = id.clone();
                            move || {
                                let v = !dd.milestone_on(&idd, true);
                                dd.set_milestone(&idd, true, v);
                                bump(tick);
                            }
                        },
                    )
                    .into_element()],
                    Al::C,
                    2.0,
                    false,
                )
                .into_element(),
                // 6. 开始日期
                cell(
                    vec![cell_input(id.clone(), draft.clone(), F::Start, tick, "")],
                    Al::C,
                    2.0,
                    false,
                )
                .into_element(),
                // 7. 结束里程碑
                cell(
                    vec![ms_box(
                        {
                            let dd = draft.clone();
                            let idd = id.clone();
                            move || dd.milestone_on(&idd, false)
                        },
                        tick,
                        {
                            let dd = draft.clone();
                            let idd = id.clone();
                            move || {
                                let v = !dd.milestone_on(&idd, false);
                                dd.set_milestone(&idd, false, v);
                                bump(tick);
                            }
                        },
                    )
                    .into_element()],
                    Al::C,
                    2.0,
                    false,
                )
                .into_element(),
                // 8. 结束日期
                cell(
                    vec![cell_input(id.clone(), draft.clone(), F::End, tick, "")],
                    Al::C,
                    2.0,
                    false,
                )
                .into_element(),
                // 9. 工期
                cell(
                    vec![cell_input(id.clone(), draft.clone(), F::Dur, tick, "")],
                    Al::C,
                    2.0,
                    false,
                )
                .into_element(),
                // 10. 进度
                cell(
                    vec![cell_input(id.clone(), draft.clone(), F::Prog, tick, "")],
                    Al::R,
                    2.0,
                    false,
                )
                .into_element(),
                // 11. 依赖项
                cell(
                    vec![cell_input(id.clone(), draft.clone(), F::Dep, tick, "")],
                    Al::C,
                    2.0,
                    false,
                )
                .into_element(),
                // 12. 负责人
                cell(
                    vec![cell_input(id.clone(), draft.clone(), F::Resp, tick, "")],
                    Al::C,
                    2.0,
                    false,
                )
                .into_element(),
                // 13. 描述
                cell(
                    vec![cell_input(id.clone(), draft.clone(), F::Desc, tick, "")],
                    Al::L,
                    2.0,
                    true,
                )
                .into_element(),
            ];
            let _ = &f;
            out.push(
                grid_row(cells_vec, &tpl, ROW_H)
                    .bg(if is_sel {
                        rgb(0xEAF8FF).to_hsla()
                    } else {
                        white()
                    })
                    .border_b(px(1.0))
                    .border_color(rgb(0xEEEEEE).to_hsla())
                    .on_press(move || {
                        d.select(Some(id.clone()));
                        bump(rev);
                    })
                    .into_element(),
            );
        }
        if rows.is_empty() {
            out.push(
                view()
                    .w_full()
                    .h(px(ROW_H))
                    .flex_row()
                    .items_center()
                    .px_2()
                    .child(
                        text("（无任务）点击工具栏「新建任务」或在下方插入")
                            .text_size(px(13.0))
                            .text_color(rgb(0x999999).to_hsla()),
                    )
                    .into_element(),
            );
        }
        out
    })
}

impl Draft {
    /// 折叠后的可见行。
    fn visible(&self) -> Vec<GanttTaskDto> {
        visible_rows(&self.0.borrow())
    }

    /// 某行当前状态字符串（状态盒与圆点用）。
    fn status_of(&self, id: &str) -> Option<String> {
        let s = self.0.borrow();
        s.tasks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.status.clone().unwrap_or_else(|| "STATUS_UNDEFINED".to_string()))
    }
}

// ───────────────────────────── 工具栏 / 按钮栏 / 时间轴装配 ─────────────────────────────

/// 外层工具栏右组的任务按钮（旧页：无选中时禁用；primary/secondary/destructive 三种皮肤）。
fn tool_button(
    label: &'static str,
    kind: u8,
    enabled: impl Fn() -> bool + Clone + 'static,
    on: impl Fn() + 'static,
) -> AnyElement {
    let enabled2 = enabled.clone();
    let bg = move || match kind {
        0 => theme().primary,
        2 => theme().destructive,
        _ => theme().secondary,
    };
    let fg = move || match kind {
        0 => theme().primary_foreground,
        2 => AdaptiveColor::rgb(0xFFFFFF, 0xFFFFFF),
        _ => theme().secondary_foreground,
    };
    button()
        .px(px(14.0))
        .h(px(30.0))
        .flex_row()
        .items_center()
        .justify_center()
        .flex_shrink(0.0)
        .rounded(move || theme().radius)
        .bg(bg)
        .text_color(fg)
        .opacity(move || if enabled() { 1.0 } else { 0.45 })
        .on_press(move || {
            if enabled2() {
                on();
            }
        })
        .child(text(label).text_size(px(13.5)))
        .into_element()
}

/// splitter 竖条（旧 `.vSplitBar` 贯穿全高：5px 条 + 两侧暗边（等价 `box-shadow:0 0 3px rgba(0,0,0,.4)`）
/// + 中点 grip）。表头带 / 体表 / 滚动条带各挂一段 → 视觉上是一条分界线，整条都能按住拖。
fn split_strip(h: f32, grip: bool, split: Signal<bool>) -> View {
    let mut v = view()
        .w(px(HANDLE_W))
        .h(px(h))
        .flex_shrink(0.0)
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1()
        .bg(rgba(0xAAAAAA33).to_hsla())
        .border_l(px(1.0))
        .border_r(px(1.0))
        .border_color(rgba(0x0000002E).to_hsla())
        .hover(|st| st.bg(rgba(0xAAAAAA80).to_hsla()))
        .on_press_down(move |_: &PressEvent| split.set(true));
    if grip {
        v = v.child(dot()).child(dot()).child(dot());
    }
    v
}

/// 空行补齐（旧页 `.splitBox1` 的行线铺满整个表格盒）。
fn fill_rows(n: usize, tpl: &str) -> Vec<AnyElement> {
    (0..n)
        .map(|_| {
            grid_row(
                (0..13)
                    .map(|k| cell(vec![], Al::L, 0.0, k == 12).into_element())
                    .collect(),
                tpl,
                ROW_H,
            )
            .border_b(px(1.0))
            .border_color(rgb(0xEEEEEE).to_hsla())
            .into_element()
        })
        .collect()
}

/// splitter 顶端三枚箭头（旧 `.vSplitBar .toLeft/.toCenter/.toRight`：宽 15px、字号 10px、
/// 常态 `rgba(47,170,201,.3)`、悬停 `rgba(47,170,201,1)`）。kind: 0=靠左 1=居中 2=靠右。
fn split_arrow(kind: u8, on: impl Fn() + 'static) -> View {
    let glyph = match kind {
        0 => "\u{25C0}",
        2 => "\u{25B6}",
        _ => "\u{25CF}",
    };
    view()
        .w(px(15.0))
        .h(px(15.0))
        .flex_shrink(0.0)
        .flex_row()
        .items_center()
        .justify_center()
        .bg(rgba(0x2FAAC94D).to_hsla())
        .hover(|s| s.bg(rgba(0x2FAAC9FF).to_hsla()))
        .child(text(SharedString::from(glyph.to_string())).size(px(8.0)).text_color(rgb(0xFFFFFF).to_hsla()))
        .on_press(move |_: &PressEvent| on())
}

/// 滚动条两端箭头按钮（17px，`#757575`）。
fn arrow_btn(glyph: &'static str, on: impl Fn() + 'static) -> View {
    view()
        .w(px(17.0))
        .h(px(17.0))
        .flex_shrink(0.0)
        .flex_row()
        .items_center()
        .justify_center()
        .bg(AdaptiveColor::rgb(0xF1F1F1, 0x2B2B2B))
        .child(text(SharedString::from(glyph.to_string())).size(px(8.0)).text_color(rgb(0x757575).to_hsla()))
        .on_press(move |_: &PressEvent| on())
}

/// 常显横向滚动条（旧 `.splitBox1/.splitBox2 { overflow-x: scroll }` 的原生皮）：17px 高、
/// 两端 17px 箭头、`#c1c1c1` 拖块（宽 = 视口/内容，最短 24px）；内容放得下时只剩轨道。
/// 拖块位置用闭包读 `val`（不在此处反应式取值，避免 dynamic 因拖拽重渲染丢掉 `drag` 状态）。
fn hbar(w: f32, val: Signal<f32>, view0: f32, total: f32, drag: Rc<RefCell<Option<(f32, f32)>>>) -> View {
    if w <= 0.0 {
        return view().w(px(0.0));
    }
    let inner = (w - 34.0).max(1.0);
    let maxv = (total - view0).max(0.0);
    let thumb = (inner * (view0 / total.max(1.0)).min(1.0)).max(24.0).min(inner);
    view()
        .w(px(w))
        .h(px(17.0))
        .flex_shrink(0.0)
        .flex_row()
        .items_center()
        .bg(AdaptiveColor::rgb(0xF1F1F1, 0x2B2B2B))
        .child(arrow_btn("\u{25C0}", {
            let v = val;
            move || v.set((v.get() - SCROLL_ARROW).max(0.0))
        }))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h(px(17.0))
                .child({
                    let th = view()
                        .ml(move || {
                            if maxv > 0.5 {
                                px((val.get() / maxv) * (inner - thumb))
                            } else {
                                px(0.0)
                            }
                        })
                        .w(px(thumb))
                        .h(px(13.0))
                        .flex_shrink(0.0)
                        .bg(AdaptiveColor::rgb(0xC1C1C1, 0x555555))
                        .on_press_down({
                            let d = drag.clone();
                            let v = val;
                            move |e: &PressEvent| {
                                *d.borrow_mut() = Some((e.page_position.x.0, v.get()));
                            }
                        });
                    if maxv > 0.5 {
                        th.into_element()
                    } else {
                        view().w(px(0.0)).into_element()
                    }
                })
                .on_mouse_move({
                    let d = drag.clone();
                    let v = val;
                    move |e: &MouseEvent| {
                        if let Some((x0, v0)) = *d.borrow() {
                            let dx = (e.page_position.x.0 - x0) / (inner - thumb).max(1.0) * maxv;
                            v.set((v0 + dx).clamp(0.0, maxv));
                        }
                    }
                })
                .on_press_up({
                    let d = drag.clone();
                    move |_: &PressEvent| {
                        *d.borrow_mut() = None;
                    }
                }),
        )
        .child(arrow_btn("\u{25B6}", {
            let v = val;
            move || v.set((v.get() + SCROLL_ARROW).min(maxv))
        }))
}

/// 甘特体：左任务表 + splitter + 右时间轴（两块画布：表头带 / 体表带）。
fn gantt_body(
    draft: Draft,
    rev: Signal<u64>,
    tick: Signal<u64>,
    form: Form,
    menu: Signal<Option<(String, f32, f32)>>,
    cw: Signal<f32>,
    aw: Signal<f32>,
    ah: Signal<f32>,
    ax: Signal<f32>,
    pan: Signal<f32>,
    split: Signal<bool>,
    hdrag: [Rc<RefCell<Option<(f32, f32)>>>; 2],
    snap: Rc<RefCell<Option<Snapshot>>>,
    hit: Rc<RefCell<Option<(String, DragMode)>>>,
    tpan: Signal<f32>,
) -> AnyElement {
    dynamic(move || {
        let _ = rev.get();
        let draft = draft.clone();
        let form = form.clone();
        let snap = snap.clone();
        let hit = hit.clone();
        let rows = draft.visible();
        let h = ROW_H * rows.len().max(1) as f32;
        let zi = draft.zoom();
        let _ = zi;
        let left_px = (aw.get() * draft.left() / 100.0).clamp(0.0, aw.get());
        // 甘特内容总宽（旧 splitBox2 的 scrollWidth）
        let total_w = {
            let d = draft.clone();
            make_grid(&d.visible(), d.zoom(), 0.0).width() as f32
        };
        // 体表高：至少铺满可视区（旧页行线铺满整个区域）
        let vh = (ah.get() - AXIS_H - 17.0).max(0.0);
        let body_h = h.max(vh).max(1.0);
        let n_fill = ((body_h / ROW_H).floor() as usize).saturating_sub(rows.len());
        let _ = cw.get();

        // 左：表头带（Shift+滚轮横向平移，等价旧页表格盒的横向滚动条）
        let max_tp = (TABLE_W - left_px).max(0.0);
        let pan_tbl = {
            let tp = tpan;
            move |e: &WheelEvent| {
                if !e.modifiers.shift {
                    return;
                }
                let d = e.delta.points(px(24.0));
                tp.set((tp.get_untracked() + d.x.0 + d.y.0).clamp(0.0, max_tp));
                bump(rev);
            }
        };
        let tpx = tpan.get();
        let head_left = view()
            .w(px(left_px))
            .flex_shrink(0.0)
            .h(px(AXIS_H))
            .overflow_hidden()
            .on_wheel(pan_tbl.clone())
            .child(view().ml(px(-tpx)).child(table_head(&cols_tpl(left_px + tpx))));
        // 中：splitter（旧 `.vSplitBar`：5px，rgba(170,170,170,.2)，hover 加深）
        let bar = view()
            .w(px(HANDLE_W))
            .flex_shrink(0.0)
            .h_full()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_1()
            .bg(rgba(0xAAAAAA33).to_hsla())
            .border_l(px(1.0))
            .border_r(px(1.0))
            .border_color(rgba(0x0000002E).to_hsla())
            .hover(|s| s.bg(rgba(0xAAAAAA80).to_hsla()))
            .on_press_down(move |_: &PressEvent| split.set(true))
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .ml(px(-17.0))
                    .h(px(15.0))
                    .flex_shrink(0.0)
                    .child(split_arrow(0, {
                        let d = draft.clone();
                        move || {
                            d.set_left(SPLIT_MIN);
                            bump(rev);
                            bump(tick);
                        }
                    }))
                    .child(split_arrow(1, {
                        let d = draft.clone();
                        move || {
                            d.set_left(50.0);
                            bump(rev);
                            bump(tick);
                        }
                    }))
                    .child(split_arrow(2, {
                        let d = draft.clone();
                        move || {
                            d.set_left(100.0);
                            bump(rev);
                            bump(tick);
                        }
                    })),
            )
            .child(dot())
            .child(dot())
            .child(dot());
        // 右：表头画布
        let head_right = canvas({
            let d = draft.clone();
            move || {
                let _ = tick.get();
                let g = make_grid(&d.visible(), d.zoom(), pan.get());
                paint_gantt(&g, d.zoom(), &d.visible(), None, &palette(), PaintMode::Head, 0.0)
            }
        })
        .flex_1()
        .min_w(px(0.0))
        .h(px(AXIS_H))
        .flex_shrink(0.0)
        .on_layout(move |b: &Bounds<Points>| {
            let w = b.size.width.0.round();
            if cw.get_untracked() != w {
                cw.set(w);
            }
        })
        .into_element();

        let outer = view()
            .flex_1()
            .min_h(px(0.0))
            .flex_col()
            .overflow_hidden()
            .on_layout(move |b: &Bounds<Points>| {
                aw.set(b.size.width.0.round());
                ah.set(b.size.height.0.round());
                ax.set(b.origin.x.0);
            })
            .on_mouse_move({
                let d = draft.clone();
                move |e: &MouseEvent| {
                    if split.get_untracked() {
                        let w = aw.get_untracked().max(1.0);
                        let x = e.page_position.x.0 - ax.get_untracked();
                        d.set_left(x / w * 100.0);
                        bump(rev);
                        return;
                    }
                    if d.dragging() {
                        let cx = e.position.x.0 + pan.get_untracked();
                        let gg = make_grid(&d.visible(), d.zoom(), 0.0);
                        if d.drag_to(cx, gg.fx) {
                            bump(tick);
                        }
                    }
                }
            })
            .on_press_up({
                let d = draft.clone();
                let f = form.clone();
                let sn = snap.clone();
                let ht = hit.clone();
                move |e: &PressEvent| {
                    if split.get_untracked() {
                        split.set(false);
                    }
                    if d.dragging() {
                        let before = sn.borrow_mut().take();
                        let moved = d.end_drag(before);
                        *sn.borrow_mut() = None;
                        let hh = ht.borrow_mut().take();
                        *ht.borrow_mut() = None;
                        if moved {
                            bump(tick);
                            bump(rev);
                        } else if let Some((id, _)) = hh {
                            let dbl = e.clicks >= 2;
                            d.select(Some(id.clone()));
                            bump(rev);
                            if dbl {
                                let t = d.rows().into_iter().find(|t| t.id == id);
                                if let Some(t) = t {
                                    f.open_for(Some(&t));
                                }
                            }
                        }
                    }
                }
            })
            .child(
                view()
                    .flex_row()
                    .items_start()
                    .h(px(AXIS_H))
                    .flex_shrink(0.0)
                    .child(head_left)
                    .child(bar)
                    .child(head_right),
            )
            .child(scroll().flex_1().min_h(px(0.0)).child(
                view()
                    .flex_row()
                    .items_start()
                    .min_h(px(0.0))
                    .child(
                        view()
                            .w(px(left_px))
                            .flex_shrink(0.0)
                            .flex_col()
                            .overflow_hidden()
                            .on_wheel(pan_tbl)
                            .child(view().ml(px(-tpx)).child(task_table(
                                draft.clone(),
                                rev,
                                tick,
                                form.clone(),
                                menu,
                                cols_tpl(left_px + tpx),
                            )))
                            .child(fill_rows(n_fill, &cols_tpl(left_px + tpx))),
                    )
                    .child(split_strip(body_h, true, split))
                    .child(
                        canvas({
                            let d = draft.clone();
                            move || {
                                let _ = tick.get();
                                let rows = d.visible();
                                let g = make_grid(&rows, d.zoom(), pan.get());
                                let sel = d.selected_id();
                                paint_gantt(
                                    &g,
                                    d.zoom(),
                                    &rows,
                                    sel.as_deref(),
                                    &palette(),
                                    PaintMode::Body,
                                    body_h,
                                )
                            }
                        })
                        .flex_1()
                        .min_w(px(0.0))
                        .h(px(body_h))
                        .flex_shrink(0.0)
                        .on_wheel({
                            let d = draft.clone();
                            move |e: &WheelEvent| {
                                let dl = e.delta.points(px(24.0));
                                let dx = dl.x.0 + dl.y.0;
                                let g = make_grid(&d.visible(), d.zoom(), 0.0);
                                let max = (g.width() - cw.get_untracked()).max(0.0);
                                pan.set((pan.get_untracked() + dx).clamp(0.0, max));
                                bump(tick);
                            }
                        })
                        .on_press_down({
                            let d = draft.clone();
                            let sn = snap.clone();
                            let ht = hit.clone();
                            move |e: &PressEvent| {
                                let g = make_grid(&d.visible(), d.zoom(), pan.get_untracked());
                                match hit_bar(&g, &d.visible(), e.position.x.0, e.position.y.0) {
                                    Some((id, mode)) => {
                                        if d.begin_drag(&id, mode, e.position.x.0 + g.pan) {
                                            *ht.borrow_mut() = Some((id, mode));
                                            *sn.borrow_mut() = Some(d.snapshot_now());
                                        }
                                    }
                                    None => *ht.borrow_mut() = None,
                                }
                            }
                        }),
                    ),
            )
            .child(
                view()
                    .flex_row()
                    .flex_shrink(0.0)
                    .h(px(17.0))
                    .child(hbar(left_px.max(0.0), tpan, left_px, TABLE_W, hdrag[0].clone()))
                    .child(split_strip(17.0, false, split))
                    .child(hbar(cw.get().max(0.0), pan, cw.get(), total_w, hdrag[1].clone())),
            ))
            .child(status_box(menu, draft.clone(), tick));
            outer.into_element()
    })
}

fn dot() -> AnyElement {
    view()
        .w(px(2.0))
        .h(px(2.0))
        .rounded(px(1.0))
        .flex_shrink(0.0)
        .bg(rgb(0x888888).to_hsla())
        .into_element()
}

// ───────────────────────────── 页面 ─────────────────────────────

#[component]
pub fn Page() -> impl IntoElement {
    let draft = Draft::new(SPLIT_DEFAULT);
    let rev = signal(0_u64);
    let tick = signal(0_u64);
    let status = signal(SharedString::from("就绪·mk7"));
    let pid = signal(state::take_pending_project());
    let menu = signal(Option::<(String, f32, f32)>::None);
    let cw = signal(0_f32);
    let aw = signal(0_f32);
    let ah = signal(0_f32);
    let ax = signal(0_f32);
    let pan = signal(0_f32);
    let split = signal(false);
    let hdrag: [Rc<RefCell<Option<(f32, f32)>>>; 2] =
        [Rc::new(RefCell::new(None)), Rc::new(RefCell::new(None))];
    let snap: Rc<RefCell<Option<Snapshot>>> = Rc::new(RefCell::new(None));
    let hit: Rc<RefCell<Option<(String, DragMode)>>> = Rc::new(RefCell::new(None));
    let tpan = signal(0_f32);
    let form = Form::new();
    let can_edit = computed({
        let r = rev;
        let d = draft.clone();
        move || {
            let _ = r.get();
            d.has_selection()
        }
    });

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

    // 载入（旧 `loadGanttData`：状态串逐字照抄）
    let load: Rc<dyn Fn(i64)> = {
        let draft = draft.clone();
        let status = status;
        let rev = rev;
        let pan = pan;
        let cw = cw;
        Rc::new(move |id: i64| {
            status.set("正在加载甘特数据…".into());
            let loaded = state::db().with(move |c| {
                gantt::load_gantt_data(c, id).map(|d| d.tasks).map_err(|e| e.to_string())
            });
            match loaded {
                Ok(tasks) => {
                    draft.reset(Some(id), tasks);
                    // 旧 `centerOnToday`：把今天放进视野中部
                    let rows = draft.visible();
                    let g0 = make_grid(&rows, draft.zoom(), 0.0);
                    let vw = cw.get_untracked().max(200.0);
                    let maxp = (g0.width() - vw).max(0.0);
                    pan.set((g0.x_of(today_ms()) - vw / 2.0).clamp(0.0, maxp));
                    bump(rev);
                    bump(tick);
                    status.set("".into());
                }
                Err(e) => status.set(format!("加载甘特数据失败：{e}").into()),
            }
        })
    };

    // 挂载即选项目并载入；切换项目走同一 effect（旧 `handleProjectChange`）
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

    // 保存（旧 `gantt_tauri_save`）
    let save: Rc<dyn Fn(i64)> = {
        let draft = draft.clone();
        let load = load.clone();
        let status = status;
        Rc::new(move |id: i64| {
            status.set("正在保存甘特数据…".into());
            let data = draft.payload();
            let res =
                state::db().with_mut(move |c| gantt::save_gantt_data(c, id, &data).map_err(|e| e.to_string()));
            match res {
                Ok(map) => {
                    draft.apply_id_map(&map);
                    state::refresh();
                    load(id);
                    status.set("保存成功".into());
                }
                Err(e) => status.set(format!("保存失败：{e}").into()),
            }
        })
    };

    // 导出（旧 `gantt_tauri_export`：默认文件名 + 四种扩展名）
    let export: Rc<dyn Fn(i64)> = {
        let draft = draft.clone();
        let status = status;
        let projects = projects;
        Rc::new(move |id: i64| {
            let name = projects
                .get()
                .into_iter()
                .find(|(i, _)| *i == id)
                .map(|(_, n)| n)
                .unwrap_or_else(|| format!("项目{id}"));
            status.set("正在导出甘特图…".into());
            let dialog = SaveDialog::new()
                .file_name(format!("项目_{name}_甘特图_{}.xlsx", stamp()))
                .title("导出甘特图")
                .filter(FileFilter::new("Excel 文件", ["xlsx"]))
                .filter(FileFilter::new("JSON 文件", ["json"]))
                .filter(FileFilter::new("CSV 文件", ["csv"]))
                .filter(FileFilter::new("文本文档", ["txt"]));
            let d = draft.clone();
            let st = status;
            let _task = spawn(async move {
                match pick_save_path(dialog).await {
                    Ok(Some(path)) => {
                        let data = d.payload();
                        match gantt::export_gantt_file(&path, &data) {
                            Ok(()) => st.set("导出成功".into()),
                            Err(e) => st.set(format!("导出失败：{e}").into()),
                        }
                    }
                    Ok(None) => st.set("导出已取消".into()),
                    Err(e) => st.set(format!("导出失败：{e}").into()),
                }
            });
        })
    };

    // 导入（旧 `gantt_tauri_import`：整体替换 = 先 clear 再 save 再重载）
    let import: Rc<dyn Fn(i64)> = {
        let load = load.clone();
        let status = status;
        let rev = rev;
        Rc::new(move |id: i64| {
            status.set("正在导入甘特图…".into());
            let dialog = OpenDialog::files()
                .title("导入甘特图数据")
                .filter(FileFilter::new("JSON 文件", ["json"]));
            let st = status;
            let load = load.clone();
            let _task = spawn(async move {
                let picked = match pick_paths(dialog).await {
                    Ok(v) => v,
                    Err(e) => {
                        st.set(format!("导入失败：{e}").into());
                        return;
                    }
                };
                let Some(path) = picked.and_then(|v| v.into_iter().next()) else {
                    st.set("导入已取消".into());
                    return;
                };
                let text = match std::fs::read_to_string(&path) {
                    Ok(t) => t,
                    Err(e) => {
                        st.set(format!("导入失败：{e}").into());
                        return;
                    }
                };
                let parsed: Result<gantt::GanttProjectData, String> =
                    serde_json::from_str::<gantt::GanttProjectData>(&text)
                        .map_err(|e| e.to_string());
                let parsed = match parsed {
                    Ok(v) => v,
                    Err(_) => {
                        st.set("导入失败：文件格式不正确：缺少 tasks 数组（请选择导出的 JSON 文件）"
                            .into());
                        return;
                    }
                };
                let res = state::db().with_mut(move |c| {
                    gantt::clear_project_gantt(c, id)
                        .map_err(|e| e.to_string())
                        .and_then(|_| gantt::save_gantt_data(c, id, &parsed).map_err(|e| e.to_string()))
                });
                match res {
                    Ok(_) => {
                        state::refresh();
                        load(id);
                        st.set("导入成功".into());
                        let _ = rev;
                    }
                    Err(e) => st.set(format!("导入失败：{e}").into()),
                }
            });
        })
    };

    let act: Rc<dyn Fn(Act)> = Rc::new({
        let d = draft.clone();
        let rev = rev;
        let tick = tick;
        move |kind: Act| {
            let ok = match kind {
                Act::Undo => d.undo(),
                Act::Redo => d.redo(),
                Act::InsertAbove => {
                    d.insert_near(true);
                    true
                }
                Act::InsertBelow => {
                    d.insert_near(false);
                    true
                }
                Act::Outdent => d.change_level(-1),
                Act::Indent => d.change_level(1),
                Act::Up => d.move_updown(true),
                Act::Down => d.move_updown(false),
                Act::ExpandAll => {
                    d.expand_all();
                    true
                }
                Act::CollapseAll => {
                    d.collapse_all();
                    true
                }
                Act::ZoomOut => {
                    let z = (d.zoom() + 1).min(ZOOMS.len() - 1);
                    d.set_zoom(z);
                    true
                }
                Act::ZoomIn => {
                    let z = d.zoom().saturating_sub(1);
                    d.set_zoom(z);
                    true
                }
            };
            if ok {
                bump(rev);
                bump(tick);
            }
        }
    });

    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_col()
        .gap_2()
        // 工具栏（旧 `.list-toolbar`）
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_shrink(0.0)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(
                            text("选择项目：")
                                .text_size(px(13.5))
                                .text_color(move || theme().foreground),
                        )
                        .child(project_select(projects, pid, load.clone())),
                )
                .child(
                    text(move || status.get().to_string())
                        .ml(px(16.0))
                        .text_size(px(12.5))
                        .text_color(rgb(0x666666).to_hsla()),
                )
                .child(view().flex_1().min_w(px(0.0)))
                .child(tool_button("新建任务", 0, || true, {
                    let f = form.clone();
                    let d = draft.clone();
                    let rev = rev;
                    let tick = tick;
                    move || {
                        let id = d.insert_near(false);
                        bump(rev);
                        bump(tick);
                        if let Some(t) = d.rows().into_iter().find(|t| t.id == id) {
                            f.open_for(Some(&t));
                        }
                    }
                }))
                .child(
                    tool_button("编辑任务", 1, { let cd = can_edit.clone(); move || cd.get() }, {
                        let f = form.clone();
                        let d = draft.clone();
                        move || {
                            let sel = d.selected_id();
                            if let Some(t) =
                                sel.and_then(|id| d.rows().into_iter().find(|t| t.id == id))
                            {
                                f.open_for(Some(&t));
                            }
                        }
                    }),
                )
                .child(
                    tool_button("删除任务", 2, { let cd = can_edit.clone(); move || cd.get() }, {
                        let d = draft.clone();
                        let st = status;
                        let rev = rev;
                        let tick = tick;
                        move || {
                            let answer = alert_dialog()
                                .title("确认删除")
                                .description("确认删除吗？")
                                .cancel("cancel", "取消")
                                .destructive("delete", "确定")
                                .show();
                            let d2 = d.clone();
                            let _task = spawn(async move {
                                if answer
                                    .await
                                    .is_ok_and(|r| r.action.as_deref() == Some("delete"))
                                {
                                    if d2.remove_selected() {
                                        bump(rev);
                                        bump(tick);
                                        st.set("".into());
                                    }
                                }
                            });
                        }
                    }),
                ),
        )
        .child({
            let d0 = draft.clone();
            let f0 = form.clone();
            dynamic(move || {
            if projects.get().is_empty() {
                ui::empty_state("暂无项目数据。请先在\"项目清单\"页创建项目。").into_element()
            } else {
                view()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex_col()
                    .gap_2()
                    .rounded(px(8.0))
                    .border(px(1.0))
                    .border_color(move || theme().border)
                    .bg(move || theme().background)
                    .overflow_hidden()
                    .child(button_bar(
                        d0.clone(),
                        rev,
                        tick,
                        act.clone(),
                        Rc::new({
                            let sv = save.clone();
                            move || match pid.get_untracked() {
                                Some(id) => sv(id),
                                None => status.set("未选择项目".into()),
                            }
                        }),
                        Rc::new({
                            let ex = export.clone();
                            move || match pid.get_untracked() {
                                Some(id) => ex(id),
                                None => status.set("未选择项目".into()),
                            }
                        }),
                        Rc::new({
                            let im = import.clone();
                            move || match pid.get_untracked() {
                                Some(id) => im(id),
                                None => status.set("未选择项目".into()),
                            }
                        }),
                    ))
                    .child(
                        view().flex_1().min_h(px(0.0)).child(gantt_body(
                        d0.clone(),
                        rev,
                        tick,
                        f0.clone(),
                        menu,
                        cw,
                        aw,
                        ah,
                        ax,
                        pan,
                        split,
                        hdrag.clone(),
                        snap.clone(),
                        hit.clone(),
                        tpan,
                    )))
                    .into_element()
            }
            })
        })
        .child(task_dialog(form, draft, rev, tick, status))
}

#[derive(Clone, Copy)]
enum Act {
    Undo,
    Redo,
    InsertAbove,
    InsertBelow,
    Outdent,
    Indent,
    Up,
    Down,
    ExpandAll,
    CollapseAll,
    ZoomOut,
    ZoomIn,
}

/// 项目下拉（旧 select：选项只有项目名，空列表时一项「暂无项目」）。
fn project_select(
    projects: Memo<Vec<(i64, String)>>,
    pid: Signal<Option<i64>>,
    load: Rc<dyn Fn(i64)>,
) -> AnyElement {
    let items = move || {
        let list = projects.get();
        if list.is_empty() {
            return vec![SelectItem::new("", "暂无项目")];
        }
        list.iter()
            .map(|(id, n)| SelectItem::new(id.to_string(), n.clone()))
            .collect()
    };
    let label = move || {
        let id = pid.get();
        projects
            .get()
            .into_iter()
            .find(|(i, _)| Some(*i) == id)
            .map(|(_, n)| n)
            .unwrap_or_else(|| "暂无项目".into())
    };
    select().popup_class(crate::ui::POPUP_CLASS)
        .items(items)
        .value(move || {
            SelectValue::Controlled(pid.get().map(|id| SharedString::from(id.to_string())))
        })
        .trigger(sel_trigger(label, Some(240.0), 28.0))
        .min_w(px(240.0))
        .h(px(28.0))
        .on_change(move |v: &Option<SharedString>| {
            let Some(v) = v else { return };
            let Ok(id) = v.parse::<i64>() else { return };
            if pid.get_untracked() != Some(id) {
                pid.set(Some(id));
                load(id);
            }
        })
        .into_element()
}


