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

/// 默认数据库路径：`database/database.db`（源码模式在项目根，发布模式在 exe 旁）。
fn resolve_default_db_path() -> PathBuf {
    if cfg!(debug_assertions) {
        return PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("database")
            .join("database.db");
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
        let start = startup_path(&default_path);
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
    ctx().page.set(page);
}

/// 跳转到某页并预选项目（经费/进度/支出类页面消费 `pending_project`；经费页同步记入 `fund_project`）。
pub fn goto_project(page: PageId, project_id: i64) {
    let c = ctx();
    c.pending_project.set(Some(project_id));
    if matches!(page, PageId::Fund) {
        c.fund_project.set(Some(project_id));
    }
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
