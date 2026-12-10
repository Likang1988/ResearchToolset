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
