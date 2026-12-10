//! 直接在本机原生后端运行应用（Windows: Direct2D）。

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use std::path::PathBuf;

use nsh_platform_windows as platform;

/// 窗口标题（真源在库里的 `WINDOW_TITLE`，见那里的注释）：这里给 AUMID 注册 / 通知用。
const TITLE: &str = research_toolset_shell::WINDOW_TITLE;
/// 图标：旧 Tauri 版 `src-tauri/icons/icon.ico`（已提取到 `assets/app.ico`，
/// 16/24/32/48/64/256 全尺寸）。编译期绝对路径 → 运行时不依赖工作目录。
/// exe 自身的那份由 `build.rs` 编成 .res 打进 PE 资源（标题栏/任务栏用运行时的这份）。
const APP_ICON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "\\assets\\app.ico");

fn main() -> impl std::process::Termination {
    env_logger::init();
    // ⚠️ 这里的 `size` 只在「窗口元素不下发任何属性」时才说话。`App` 里的 `window()`
    // 一旦下发属性（标题就是属性之一），平台改按该元素声明的 `default_size` 开窗，
    // 所以元素那边写了同值的 `.default_size(...)`；两处同读 `WINDOW_W/H`，不会走偏。
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<research_toolset_shell::App>()),
        platform::AppOptions {
            title: TITLE.to_owned(),
            app_id: "com.likang.researchtoolset".to_owned(),
            icon: Some(PathBuf::from(APP_ICON)),
            size: (
                research_toolset_shell::WINDOW_W as i32,
                research_toolset_shell::WINDOW_H as i32,
            ),
            ..Default::default()
        },
    )
}
