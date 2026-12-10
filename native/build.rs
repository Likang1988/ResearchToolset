//! 构建脚本：把应用图标编成 Windows 资源塞进 exe（RT_ICON×N + RT_GROUP_ICON×1）。
//!
//! 为什么要这一步：`AppOptions.icon`（见 `src/main.rs`）只喂给**运行时**的窗口标题栏 /
//! 任务栏 / Alt+Tab；exe 文件自己在资源管理器里、被固定到开始屏幕/任务栏时、以及窗口还没
//! 建出来的那一瞬，用的都是 PE 资源里的图标。旧 Tauri 版由 tauri bundle 把
//! `src-tauri/icons/icon.ico` 打进了 exe，新壳要「和旧版对齐」就得两边都给。
//!
//! 为什么手写 .res：MSVC 的 `link.exe` 有 `/APPICON`，但 Rust 现在默认走 **rust-lld**，
//! 它不认这个开关（实测 `LINK : warning LNK4044: 无法识别的选项"/APPICON:…"; 已忽略`），
//! 而 `rc.exe` 要找 Windows Kits、加 `winres/embed-resource` 又要引依赖。`.res` 版式按
//! rc.exe 输出逐字节反推（32 字节文件头 + 32 字节条目头、类型/名字用 0xFFFF 序数标记、
//! 语言 0x0409、数据 4 字节对齐、RT_ICON mem=0x1010、组 mem=0x1030、图标在前组在后），
//! 该写法已在另一个仓库（KomoGUI）与 rc.exe 金标逐字节对拍通过；.res 写错会当场链接失败，
//! 链接通过即证明。
//!
//! 图标 = 旧分支的 `src-tauri/icons/icon.ico`（16/24/32/48/64/256 全尺寸），提取到
//! `assets/app.ico` 随仓库走（取二进制必须 `cmd /c git show … 1> …`，PS 重定向会破坏字节）。
//! 非 Windows/非 MSVC 目标跳过：产物只是图标，缺它不改变程序语义。

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=build.rs");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if !(windows && msvc) {
        return;
    }
    let ico = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("assets")
        .join("app.ico");
    let bytes = match std::fs::read(&ico) {
        Ok(b) => b,
        Err(e) => {
            println!("cargo:warning=图标资源缺失（{e}），exe 将回退系统通用图标");
            return;
        }
    };
    let res = ico_to_res(&bytes).expect("assets/app.ico 不是合法 ICO（ICONDIR 保留字=0、类型=1）");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.res");
    std::fs::write(&out, res).expect("写 OUT_DIR/app.res 失败");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// ICO 文件 → .res 字节流。
fn ico_to_res(ico: &[u8]) -> Option<Vec<u8>> {
    let (reserved, kind, count) = read_le16x3(ico, 0)?;
    if reserved != 0 || kind != 1 || count == 0 || count as usize * 16 + 6 > ico.len() {
        return None;
    }
    // 逐条 ICONDIRENTRY：w/h/色数/保留 各 1 字节，planes/bpp 各 2，size/offset 各 4。
    struct Entry {
        b: u8,
        h: u8,
        colors: u8,
        planes: u16,
        bpp: u16,
        size: u32,
        offset: u32,
    }
    let mut entries = Vec::with_capacity(count as usize);
    for i in 0..count as usize {
        let at = 6 + i * 16;
        let e = Entry {
            b: ico[at],
            h: ico[at + 1],
            colors: ico[at + 2],
            planes: u16::from_le_bytes(ico[at + 4..at + 6].try_into().unwrap()),
            bpp: u16::from_le_bytes(ico[at + 6..at + 8].try_into().unwrap()),
            size: u32::from_le_bytes(ico[at + 8..at + 12].try_into().unwrap()),
            offset: u32::from_le_bytes(ico[at + 12..at + 16].try_into().unwrap()),
        };
        let end = e.offset.checked_add(e.size)? as usize;
        if e.size == 0 || end > ico.len() {
            return None;
        }
        entries.push(e);
    }
    // RT_GROUP_ICON 的目录：条目只有 14 字节——ICO 里末尾的 u32 偏移在这里换成
    // u16 的 RT_ICON 资源名序数（第一次按 16 字节写就多出了这 2×N 字节）。
    let group_len = 6 + 14 * entries.len();
    let mut group = Vec::with_capacity(group_len);
    group.extend_from_slice(&[0, 0, 1, 0]);
    group.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (i, e) in entries.iter().enumerate() {
        group.push(e.b);
        group.push(e.h);
        group.push(e.colors);
        group.push(0);
        group.extend_from_slice(&e.planes.to_le_bytes());
        group.extend_from_slice(&e.bpp.to_le_bytes());
        group.extend_from_slice(&e.size.to_le_bytes());
        group.extend_from_slice(&(i as u16 + 1).to_le_bytes());
    }
    debug_assert_eq!(group.len(), group_len);

    let mut res: Vec<u8> = Vec::new();
    // rc.exe 的文件头恒量：0、32（首条目偏移）、两枚 0xFFFF 序数标记、余量补零。
    res.extend_from_slice(&[
        0, 0, 0, 0, 32, 0, 0, 0, 0xff, 0xff, 0, 0, 0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0,
    ]);
    for (i, e) in entries.iter().enumerate() {
        // RT_ICON = 3，名字序数 1..N；mem=0x1010（DISCARDABLE|MOVEABLE）。
        let at = e.offset as usize;
        push_entry(&mut res, 3, i as u16 + 1, 0x1010, &ico[at..at + e.size as usize]);
    }
    // RT_GROUP_ICON = 14，名字序数 1；mem=0x1030（MOVEABLE|PURE）；组必须最后。
    push_entry(&mut res, 14, 1, 0x1030, &group);
    Some(res)
}

fn read_le16x3(b: &[u8], at: usize) -> Option<(u16, u16, u16)> {
    if b.len() < at + 6 {
        return None;
    }
    Some((
        u16::from_le_bytes(b[at..at + 2].try_into().unwrap()),
        u16::from_le_bytes(b[at + 2..at + 4].try_into().unwrap()),
        u16::from_le_bytes(b[at + 4..at + 6].try_into().unwrap()),
    ))
}

/// 32 字节条目头 + 4 字节对齐数据（版式来自 rc.exe 反推，见模块注释）。
fn push_entry(res: &mut Vec<u8>, type_id: u16, name_id: u16, mem: u16, data: &[u8]) {
    let head_len = 32u32;
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&head_len.to_le_bytes());
    res.extend_from_slice(&[0xff, 0xff]);
    res.extend_from_slice(&type_id.to_le_bytes());
    res.extend_from_slice(&[0xff, 0xff]);
    res.extend_from_slice(&name_id.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&mem.to_le_bytes());
    res.extend_from_slice(&0x0409u16.to_le_bytes()); // 语言：EN-US，与 rc 一致
    res.extend_from_slice(&0u32.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes());
    res.extend_from_slice(data);
    let pad = (4 - data.len() % 4) % 4;
    res.extend(std::iter::repeat(0).take(pad));
}
