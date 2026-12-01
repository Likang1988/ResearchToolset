//! 直接在本机原生后端运行应用（Windows: Direct2D）。

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use nsh_platform_windows as platform;

fn main() -> impl std::process::Termination {
    env_logger::init();
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<research_toolset_shell::App>()),
        platform::AppOptions {
            title: "科研工具集 ResearchToolset".to_owned(),
            app_id: "com.likang.researchtoolset".to_owned(),
            size: (1320, 860),
            ..Default::default()
        },
    )
}
