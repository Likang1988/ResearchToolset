//! 应用全局状态：数据库单例 + 导航/刷新信号 + 错误提示。

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use nsh_core::prelude::*;
use rusqlite::Connection;

use research_toolset_core::db;

// ─────────────────────────────────────────────────────────────────────────────
// 数据库单例（沿用 src-tauri 壳的路径规则：调试=源码根，发布=exe 旁便携）
// ─────────────────────────────────────────────────────────────────────────────

pub struct DbState {
    conn: Mutex<Connection>,
    path: Mutex<PathBuf>,
    default_path: PathBuf,
    root: PathBuf,
}

/// 词法清洗 `.`/`..` 段（不触盘）。调试态默认路径 = `CARGO_MANIFEST_DIR\..\database\…`，
/// 原样留着 `..` 会连锁污染附件根：库里的凭证绝对路径带 `..` 后，文件 API（exists/copy）
/// 都能解析、唯独 ShellExecute（查看/打开所在目录）不认 ⇒「系统找不到指定的文件」
/// （批次 I 用户实报：替换附件后无法查看的根因；发布态 exe 旁路径本就干净，属调试态独坑）。
fn normalize_lexical(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(std::path::MAIN_SEPARATOR_STR),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(name) => out.push(name),
        }
    }
    out
}

/// 默认数据库路径：`database/database.db`（源码模式在项目根，发布模式在 exe 旁）。
fn resolve_default_db_path() -> PathBuf {
    if cfg!(debug_assertions) {
        return normalize_lexical(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("database")
                .join("database.db"),
        );
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("database").join("database.db")))
        .unwrap_or_else(|| PathBuf::from("database").join("database.db"))
}

fn last_db_file(default_path: &Path) -> PathBuf {
    default_path.with_file_name("last_db.txt")
}

fn startup_path(default_path: &Path) -> PathBuf {
    match std::fs::read_to_string(last_db_file(default_path)) {
        Ok(s) => {
            let saved = PathBuf::from(s.trim());
            if saved.exists() { saved } else { default_path.to_path_buf() }
        }
        Err(_) => default_path.to_path_buf(),
    }
}

fn open_and_init(path: &Path) -> Result<Connection, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("创建数据库目录失败: {e}"))?;
    }
    let mut conn = db::open(path).map_err(|e| e.to_string())?;
    db::init_db(&mut conn).map_err(|e| e.to_string())?;
    Ok(conn)
}

impl DbState {
    fn bootstrap() -> Result<Self, String> {
        let default_path = resolve_default_db_path();
        let start = normalize_lexical(&startup_path(&default_path));
        let root = start
            .parent()
            .and_then(|p| p.parent())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let conn = open_and_init(&start)?;
        Ok(DbState {
            conn: Mutex::new(conn),
            path: Mutex::new(start),
            default_path,
            root,
        })
    }

    pub fn with<R>(&self, f: impl FnOnce(&Connection) -> Result<R, String>) -> Result<R, String> {
        let conn = self.conn.lock().map_err(|_| "数据库锁毒化".to_string())?;
        f(&conn)
    }

    pub fn with_mut<R>(
        &self,
        f: impl FnOnce(&mut Connection) -> Result<R, String>,
    ) -> Result<R, String> {
        let mut conn = self.conn.lock().map_err(|_| "数据库锁毒化".to_string())?;
        f(&mut conn)
    }

    pub fn path(&self) -> PathBuf {
        self.path.lock().map(|p| p.clone()).unwrap_or_else(|_| self.default_path.clone())
    }

    pub fn default_path(&self) -> &Path {
        &self.default_path
    }

    /// 项目根目录（documents/、vouchers/ 附件目录的父级）。
    pub fn root_dir(&self) -> &Path {
        &self.root
    }

    fn remember(&self, path: &Path) {
        let file = last_db_file(&self.default_path);
        if path == self.default_path {
            if file.exists() {
                let _ = std::fs::remove_file(&file);
            }
            return;
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&file, path.to_string_lossy().as_bytes());
    }

    /// 切换数据库：先打开并初始化新库，全部成功后才替换连接。
    pub fn switch(&self, path: &Path) -> Result<(), String> {
        // 归一后进出同一口径：连接、path、last_db.txt 记的都是无 `..` 的绝对路径。
        let path = &normalize_lexical(path);
        let conn = open_and_init(path)?;
        *self.conn.lock().map_err(|_| "数据库锁毒化".to_string())? = conn;
        *self.path.lock().map_err(|_| "数据库锁毒化".to_string())? = path.to_path_buf();
        self.remember(path);
        Ok(())
    }

    pub fn restore_default(&self) -> Result<(), String> {
        let default = self.default_path.clone();
        self.switch(&default)
    }
}

static DB: OnceLock<Result<DbState, String>> = OnceLock::new();

/// 全局数据库句柄；启动失败时返回 Err（根组件展示错误页）。
pub fn db() -> &'static DbState {
    DB.get_or_init(|| DbState::bootstrap())
        .as_ref()
        .expect("数据库初始化失败")
}

pub fn db_error() -> Option<String> {
    DB.get_or_init(|| DbState::bootstrap()).as_ref().err().cloned()
}

// ─────────────────────────────────────────────────────────────────────────────
// 导航与刷新
// ─────────────────────────────────────────────────────────────────────────────

/// 页面枚举（与侧栏顺序一致）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageId {
    Home,
    Projects,
    Fund,
    Progress,
    Documents,
    Outcomes,
    Activity,
    Budgeting,
    Tools,
    Settings,
}

impl PageId {
    pub fn label(self) -> &'static str {
        match self {
            PageId::Home => "主页",
            PageId::Projects => "项目清单",
            PageId::Fund => "项目经费",
            PageId::Progress => "项目进度",
            PageId::Documents => "项目文档",
            PageId::Outcomes => "项目成果",
            PageId::Activity => "学术活动",
            PageId::Budgeting => "预算编制",
            PageId::Tools => "小工具",
            PageId::Settings => "设置",
        }
    }
}

/// 注入组件树的共享上下文（在 `App` 根创建）。
#[derive(Clone)]
pub struct AppCtx {
    /// 当前页面。
    pub page: Signal<PageId>,
    /// 数据版本号：任何写库后 `refresh()`，页面的 computed 重算。
    pub version: Signal<u64>,
    /// 最近一次错误（根组件顶部横幅展示）。
    pub error: Signal<Option<SharedString>>,
    /// 跨页预选项目（goto_project 写入；目标页读取后应清空/忽略）。
    pub pending_project: Signal<Option<i64>>,
    /// 经费页上次所选项目（跨页保持=旧 App 受控 selectedProjectId 语义；不清空）。
    pub fund_project: Signal<Option<i64>>,
}

pub fn ctx() -> AppCtx {
    use_context::<AppCtx>().expect("AppCtx 未注入")
}

/// 写库后调用：令所有读取数据的 computed 失效重查。
pub fn refresh() {
    ctx().version.update(|v| *v += 1);
}

/// 报告错误（根组件横幅）。
pub fn report_error(msg: impl Into<SharedString>) {
    ctx().error.set(Some(msg.into()));
}

/// 报告 core 层 Result，Err 时顺带弹横幅并返回默认值。
pub fn or_report<T: Default>(result: Result<T, String>) -> T {
    match result {
        Ok(v) => v,
        Err(e) => {
            report_error(e);
            T::default()
        }
    }
}

/// 在渲染闭包中订阅数据版本：`let _ = touch(); 查询…`
pub fn touch() -> u64 {
    ctx().version.get()
}

/// 跳转到某页。
pub fn goto(page: PageId) {
    // 批次 I：所有跨页跳转与侧栏点击同权入历史栈（主页卡片快捷进入后可返回）。
    nav_push(NavFrame::Page(page));
    ctx().page.set(page);
}

/// 跳转到某页并预选项目（经费/进度/支出类页面消费 `pending_project`；经费页同步记入 `fund_project`）。
pub fn goto_project(page: PageId, project_id: i64) {
    let c = ctx();
    c.pending_project.set(Some(project_id));
    if matches!(page, PageId::Fund) {
        c.fund_project.set(Some(project_id));
        // 批次 L：跨页跳进来的选择同样是「上一次选中项」，否则下次启动会回到旧记忆
        remember_project("project.fund", Some(project_id));
    }
    nav_push(NavFrame::Page(page));
    c.page.set(page);
}

/// 消费跨页预选项目（读后即清；不建订阅）。
pub fn take_pending_project() -> Option<i64> {
    let c = ctx();
    let v = untracked(|| c.pending_project.get());
    if v.is_some() {
        c.pending_project.set(None);
    }
    v
}

// ─────────────────────────────────────────────────────────────────────────────
// 界面记忆（`database/ui_state.txt`）
// ─────────────────────────────────────────────────────────────────────────────
//
// 用户 2026-12-11 点名：「默认选中第一项（有全部选项的除外），记住上一次关闭前选中项，下次启动直接进入该项」。
// 落盘位置与形态沿用本壳既有约定：与 `last_db.txt` / `nsh_theme.txt` 同族 = 躺在**默认库旁边**，
// `key=value` 行式（不是 SQLite —— 那是用户数据，偏好不该混进去；也不是注册表 —— 便携版不留系统痕迹）。
// ⚠️ 这文件属本机状态，便携包里**不许带**（见 README「打包便携版」与 `pack-portable.py` 的说明模板）。

/// 记忆文件路径（挂在默认库旁边，与 `last_db.txt` 同一目录同一族）。
fn ui_state_file(default_path: &Path) -> PathBuf {
    default_path.with_file_name("ui_state.txt")
}

/// 解析 `key=value` 行：跳空行与注释（`#`），无 `=` 的行跳过，重复键后者赢。
pub(crate) fn parse_ui_state(text: &str) -> std::collections::BTreeMap<String, String> {
    let mut map = std::collections::BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

/// 序列化成稳定文本（键有序 ⇒ 同一份状态永远写出同一份字节）。
pub(crate) fn render_ui_state(map: &std::collections::BTreeMap<String, String>) -> String {
    let mut out = String::from("# ResearchToolset 界面记忆（本机状态，便携包不要带；删掉即回到默认）\n");
    for (k, v) in map {
        out.push_str(k);
        out.push('=');
        out.push_str(v);
        out.push('\n');
    }
    out
}

/// 启动时该选哪一项（纯函数 = 「默认选中第一项（有全部选项的除外）」+「记住上次」的唯一表达）。
///
/// * `record` = 记忆文件里该键的原始值：`None` 从没记过、`Some("")` 上次停在「全部 / 未选」；
/// * `ids` = 本页下拉当前的真实项目 id（按下拉顺序，第一个 = 下拉里的第一项）；
/// * `can_be_none` = 本页有没有可以停的「全部 / 未选」档（文档/成果有「全部…」，经费有「请选择项目…」，进度没有）；
/// * `default_first` = 没记忆时是否直接落到下拉第一项（用户口径：有「全部」档的页面除外）。
pub(crate) fn pick_project(
    record: Option<&str>,
    ids: &[i64],
    can_be_none: bool,
    default_first: bool,
) -> Option<i64> {
    let fallback = if default_first { ids.first().copied() } else { None };
    match record {
        // 明确记着「全部 / 未选」：本页有这一档就停在那儿，没有则落回第一项
        Some("") => {
            if can_be_none {
                None
            } else {
                ids.first().copied()
            }
        }
        None => fallback,
        // 记着具体 id：库里还在就用它；被删了 / 换库对不上就落回默认
        Some(v) => v
            .parse::<i64>()
            .ok()
            .filter(|id| ids.contains(id))
            .or(fallback),
    }
}

static UI_STATE: OnceLock<Mutex<std::collections::BTreeMap<String, String>>> = OnceLock::new();

/// 首次使用即读盘（之后走内存，切页不重复触盘）；锁中毒时照用内里数据。
fn ui_state_map() -> &'static Mutex<std::collections::BTreeMap<String, String>> {
    UI_STATE.get_or_init(|| {
        let text = std::fs::read_to_string(ui_state_file(db().default_path())).unwrap_or_default();
        Mutex::new(parse_ui_state(&text))
    })
}

fn ui_state_lock() -> std::sync::MutexGuard<'static, std::collections::BTreeMap<String, String>> {
    ui_state_map().lock().unwrap_or_else(|e| e.into_inner())
}

/// 本页启动时该选哪个项目（`key` 形如 `"project.fund"`；参数含义见 [`pick_project`]）。
pub fn startup_project(
    key: &str,
    ids: &[i64],
    can_be_none: bool,
    default_first: bool,
) -> Option<i64> {
    let record = ui_state_lock().get(key).cloned();
    pick_project(record.as_deref(), ids, can_be_none, default_first)
}

/// 记住当前选中项（`None` = 停在「全部 / 未选」，同样要记——否则下次启动弹回第一项）。
/// 写盘失败静默：这只是偏好，不该为此弹错误横幅。
pub fn remember_project(key: &str, id: Option<i64>) {
    let text = {
        let mut map = ui_state_lock();
        match map.get(key) {
            Some(v) if v == &id.map(|i| i.to_string()).unwrap_or_default() => return,
            _ => {}
        }
        map.insert(
            key.to_string(),
            id.map(|i| i.to_string()).unwrap_or_default(),
        );
        render_ui_state(&map)
    };
    let file = ui_state_file(db().default_path());
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&file, text);
}

/// 项目列表的 id 顺序表（页面把 `Vec<ProjectVm>` 折成 `&[i64]` 喂 [`startup_project`] 用）。
pub fn project_ids<T>(projects: &[T], id_of: impl Fn(&T) -> i64) -> Vec<i64> {
    projects.iter().map(id_of).collect()
}

// ─────────────────────────────────────────────────────────────────────────────
// 全局导航历史（批次 I：侧栏「返回」按钮 · 用户点名）
// ─────────────────────────────────────────────────────────────────────────────

/// 一个导航帧：侧栏顶层页，或经费页内部的支出管理子页（当前唯一有「层」概念的页面）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavFrame {
    Page(PageId),
    FundExpense { budget: i64, year: i64 },
    /// 小工具页子视图（0=间接经费计算器，1=树形列表工具）。
    Tools { tool: u8 },
}

/// 历史栈，栈顶 = 当前帧；`nav_init` 播初始帧，用户导航 push，`nav_back` pop。
static NAV_STACK: Mutex<Vec<NavFrame>> = Mutex::new(Vec::new());
/// 栈深镜像（侧栏返回按钮的可用性据此响应）。
static NAV_DEPTH: OnceLock<Signal<usize>> = OnceLock::new();
/// 侧栏页信号（返回时切页用）。
static NAV_PAGE: OnceLock<Signal<PageId>> = OnceLock::new();
/// 经费页命令通道：tick 驱动页根钩子；arg=Some → 重进子页、None → 退回预算树。
static NAV_FUND_TICK: OnceLock<Signal<u64>> = OnceLock::new();
static NAV_FUND_ARG: OnceLock<Signal<Option<(i64, i64)>>> = OnceLock::new();
/// 小工具页命令通道（批次 I：工具子视图参与全局返回）。
static NAV_TOOLS_TICK: OnceLock<Signal<u64>> = OnceLock::new();
static NAV_TOOLS_ARG: OnceLock<Signal<Option<u8>>> = OnceLock::new();

/// 根组件在反应式上下文里调用一次，播入初始帧。
pub fn nav_init(page: Signal<PageId>, start: PageId) {
    let _ = NAV_PAGE.set(page);
    let _ = NAV_DEPTH.set(signal(1_usize));
    let _ = NAV_FUND_TICK.set(signal(0_u64));
    let _ = NAV_FUND_ARG.set(signal(None));
    let _ = NAV_TOOLS_TICK.set(signal(0_u64));
    let _ = NAV_TOOLS_ARG.set(signal(None));
    if let Ok(mut s) = NAV_STACK.lock() {
        s.clear();
        s.push(NavFrame::Page(start));
    }
}

/// 用户导航入栈（与栈顶同帧吞掉：反复点同一侧栏项不撑栈）。
pub fn nav_push(frame: NavFrame) {
    let Some(depth) = NAV_DEPTH.get().copied() else { return };
    let Ok(mut s) = NAV_STACK.lock() else { return };
    if s.last() == Some(&frame) {
        return;
    }
    s.push(frame);
    depth.set(s.len());
}

/// 返回：弹掉当前帧，回到新栈顶（返回本身不 push）。
pub fn nav_back() {
    let Some(depth) = NAV_DEPTH.get().copied() else { return };
    let Ok(mut s) = NAV_STACK.lock() else { return };
    if s.len() < 2 {
        return;
    }
    s.pop();
    depth.set(s.len());
    let Some(&target) = s.last() else { return };
    drop(s);
    let page = NAV_PAGE.get().copied();
    let tick = NAV_FUND_TICK.get().copied();
    let arg = NAV_FUND_ARG.get().copied();
    let tcmd = nav_tools_cmd();
    match target {
        NavFrame::Page(p) => {
            // 回有子层的页的「主页态」：若还停在子视图，命令通道驱动退出。
            if p == PageId::Fund {
                if let (Some(t), Some(a)) = (tick, arg) {
                    a.set(None);
                    t.set(t.get_untracked() + 1);
                }
            }
            if p == PageId::Tools {
                if let Some((t, a)) = tcmd {
                    a.set(None);
                    t.set(t.get_untracked() + 1);
                }
            }
            if let Some(pg) = page {
                pg.set(p);
            }
        }
        NavFrame::FundExpense { budget, year } => {
            if let (Some(pg), Some(t), Some(a)) = (page, tick, arg) {
                pg.set(PageId::Fund);
                a.set(Some((budget, year)));
                t.set(t.get_untracked() + 1);
            }
        }
        NavFrame::Tools { tool } => {
            if let (Some(pg), Some((t, a))) = (page, tcmd) {
                pg.set(PageId::Tools);
                a.set(Some(tool));
                t.set(t.get_untracked() + 1);
            }
        }
    }
}

/// 栈深信号（返回按钮可用态据此渲染）。
pub fn nav_depth() -> Option<Signal<usize>> {
    NAV_DEPTH.get().copied()
}

/// 经费页根钩子订阅的命令通道。
pub fn nav_fund_cmd() -> Option<(Signal<u64>, Signal<Option<(i64, i64)>>)> {
    Some((*NAV_FUND_TICK.get()?, *NAV_FUND_ARG.get()?))
}

/// 小工具页根钩子订阅的命令通道。
pub fn nav_tools_cmd() -> Option<(Signal<u64>, Signal<Option<u8>>)> {
    Some((*NAV_TOOLS_TICK.get()?, *NAV_TOOLS_ARG.get()?))
}

// ─────────────────────────── 批次 J · P0：数据库读写统一口（页内私有 read_db/write_db 上提） ───────────────────────────

/// 统一库读：`f` 的业务错误与连接层错误（锁中毒等）一律加 `{what}{sep}` 前缀。
/// 旧行为差异保留方式＝`sep` 传参（经费页全角「：」/成果·活动页半角「: 」，旧版逐字）。
pub fn read_db<T>(
    what: &str,
    sep: &str,
    f: impl FnOnce(&rusqlite::Connection) -> Result<T, research_toolset_core::DbError>,
) -> Result<T, String> {
    db()
        .with(|c| f(c).map_err(|e| e.to_string()))
        .map_err(|e| format!("{what}{sep}{e}"))
}

/// 统一库写：成功后 bump 全局版本（`refresh`）驱动各页重取。budgeting 页的 `skip_version`
/// 卫兵路径不走本函数（其注释明示），保持页内特例。
pub fn write_db<T>(
    what: &str,
    sep: &str,
    f: impl FnOnce(&rusqlite::Connection) -> Result<T, research_toolset_core::DbError>,
) -> Result<T, String> {
    let out = read_db(what, sep, f);
    if out.is_ok() {
        refresh();
    }
    out
}

#[cfg(test)]
mod ui_state_tests {
    use super::{parse_ui_state, pick_project, render_ui_state};

    fn ids() -> Vec<i64> {
        vec![11, 3, 42]
    }

    /// 行式记忆的读回与稳定写出（顺序无关，写出的字节序只由键决定）。
    #[test]
    fn ui_state_round_trips_and_is_stable() {
        let raw = "# 注释行\n\nproject.fund=3\n坏行没有等号\nproject.documents=\nproject.fund=42\n";
        let map = parse_ui_state(raw);
        assert_eq!(map.get("project.fund").map(String::as_str), Some("42"), "重复键后者赢");
        assert_eq!(map.get("project.documents").map(String::as_str), Some(""), "空值 = 明确记着「全部」");
        assert!(!map.contains_key("坏行没有等号"));
        let text = render_ui_state(&map);
        assert_eq!(parse_ui_state(&text), map, "写出去再读回来必须同一份");
        // 键有序 → 同一状态永远同一份字节（第一行是注释头）
        let body: Vec<&str> = text.lines().skip(1).collect();
        assert_eq!(body, vec!["project.documents=", "project.fund=42"]);
    }

    /// 首次进入（无记忆）：有「全部」档的页面（文档 / 成果）停在全部；没有的（进度）与
    /// 有「未选」档但按用户口径仍落首项的（经费）→ 下拉第一项。
    #[test]
    fn pick_project_defaults_per_page_kind() {
        // 文档 / 成果页：can_be_none = true，default_first = false
        assert_eq!(pick_project(None, &ids(), true, false), None);
        // 经费页：can_be_none = true（有「请选择项目…」档），default_first = true
        assert_eq!(pick_project(None, &ids(), true, true), Some(11));
        // 进度页：can_be_none = false，default_first = true
        assert_eq!(pick_project(None, &ids(), false, true), Some(11));
        assert_eq!(pick_project(None, &[], true, true), None, "库里没项目 → 无解");
        assert_eq!(pick_project(None, &[], false, true), None);
    }

    /// 有记忆就用记忆；记着「全部 / 未选」（空值）同样算记忆；id 对不上（删了 / 换库）落回默认。
    #[test]
    fn pick_project_prefers_remembered_id() {
        assert_eq!(pick_project(Some("42"), &ids(), true, false), Some(42));
        assert_eq!(pick_project(Some("42"), &ids(), true, true), Some(42));
        assert_eq!(pick_project(Some("3"), &ids(), false, true), Some(3));
        assert_eq!(pick_project(Some(""), &ids(), true, false), None, "上次停在「全部」→ 还停全部");
        assert_eq!(pick_project(Some(""), &ids(), true, true), None, "上次停在「未选」→ 不抢首项");
        assert_eq!(pick_project(Some(""), &ids(), false, true), Some(11), "本页没有「未选」档 → 第一项");
        assert_eq!(pick_project(Some("999"), &ids(), true, true), Some(11), "记着的项目已删 → 落回默认");
        assert_eq!(pick_project(Some("999"), &ids(), true, false), None);
        assert_eq!(pick_project(Some("脏值"), &ids(), true, false), None, "脏值不炸，按无记忆处理");
    }
}
