# -*- coding: utf-8 -*-
"""组便携版（免安装）分发件：exe 改名 + 一份 SQLite 库 + 说明，并压成 zip。

用法（仓库根或任意处均可，路径按本文件位置解析）：

    python pack-portable.py            # → dist/portable/ResearchToolset/ + dist/ResearchToolset-v<版本>-portable-win-x64.zip

前置：`cargo build --release --manifest-path native/Cargo.toml`（`nsh build --release` 对纯 Rust
工程只出 `.nsh/out/app.json`，不产 exe）。版本取自 `native/Cargo.toml` 的 `version`（与 `nsh.json` 同值）。

约定（见 README「打包便携版」）：exe 改名安全（库路径按 current_exe 现算）；
**不带** `database/last_db.txt`、`database/nsh_theme.txt`、`database/ui_state.txt`（那是本机状态，
带上会把使用者指向别人的库、别人的主题、别人上次停在哪个项目）。本脚本只拷 exe 与 `database.db`，
天然不带这三样。
"""
import io
import os
import re
import shutil
import zipfile

ROOT = os.path.dirname(os.path.abspath(__file__))
SRC_EXE = os.path.join(ROOT, "native", "target", "release", "research-toolset-shell.exe")
SRC_DB = os.path.join(ROOT, "database", "database.db")
STAGE = os.path.join(ROOT, "dist", "portable", "ResearchToolset")
DIST = os.path.join(ROOT, "dist")


def version():
    toml = io.open(os.path.join(ROOT, "native", "Cargo.toml"), encoding="utf-8").read()
    return re.search(r'^version\s*=\s*"([^"]+)"', toml, re.M).group(1)


def nsh_version():
    """原生壳框架版本：取 `native/Cargo.toml` 依赖行 `nsh-core = "0.9.0"`。

    说明文件里这一行手写过期过一次（写着 NSH 0.8.0 而依赖已升 0.9.0），从此现读，不再手写。
    """
    toml = io.open(os.path.join(ROOT, "native", "Cargo.toml"), encoding="utf-8").read()
    m = re.search(r'^nsh-core\s*=\s*"([^"]+)"', toml, re.M)
    if not m:
        raise SystemExit('native/Cargo.toml 里找不到 nsh-core 依赖版本，说明文件版本行无处可取')
    return m.group(1)


READM = """科研工具集 v%s · 便携版（原生壳 NSH）
════════════════════════════════════════════════════

一、这是什么
  单目录免安装版：双击 ResearchToolset.exe 即可运行，不写注册表、不留开始菜单项。
  界面走 Windows 原生 Direct2D 渲染（NSH 原生壳），不含 WebView / WebView2，也不需要浏览器内核。

二、目录结构
  ResearchToolset.exe        主程序（图标已编进 exe 资源，资源管理器 / 任务栏 / Alt+Tab 同源）
  database\\database.db       SQLite 数据库（开箱即带数据）
  database\\last_db.txt       只在「设置 → 选择数据库」切换后出现，记录上次打开的库
  database\\nsh_theme.txt    只在「设置 → 外观」改过主题后出现（light / dark）
  database\\ui_state.txt     只在工具条「选择项目：」换过项目后出现（记的是各页下次启动直接进哪一项）
  便携版说明.txt             本文件

三、数据放在哪、怎么换库
  数据库始终读本目录旁的 database\\database.db——这是「便携」的关键：换机器、挪盘符都不用配置。
  要用自己的库：设置页 →「选择数据库」，指到任意位置的 .db 即可，此后启动回到上次那本。
  搬走整套数据：把整个目录拷走就行（程序与数据不分离）。
  注意：程序要在自己所在目录下建 database 子目录，请放在**可写**位置（用户目录、U 盘均可；
  放 Program Files 这类只读目录会启动失败）。

四、常见问题
  · 「Windows 已保护你的电脑」：本程序未做代码签名，点「更多信息」→「仍要运行」即可。
  · 杀毒软件报警：程序读写 SQLite 文件并调用 Win32 绘图，属正常行为，可加白名单。
  · 深色模式：默认跟随系统；要固定在浅色/深色，去设置页外观里选（会记住）。
  · 高分屏：按系统缩放渲染（DPI 感知），不必开 DPI 兼容模式。
  · 起始页：`RT_START_PAGE=home|projects|fund|…` 可指定启动页（调试用，正式使用不必设）。

五、版本
  本包 = 科研工具集 v%s（原生壳 NSH %s）。
  旧 Tauri 版（含 WebView）的便携包在仓库 main 分支 portable/ 目录；两版共用同一种 .db 文件，可直接互用。
"""


def main():
    ver = version()
    if not os.path.exists(SRC_EXE):
        raise SystemExit("缺 release exe，先跑 cargo build --release --manifest-path native/Cargo.toml")
    shutil.rmtree(os.path.join(DIST, "verify"), ignore_errors=True)
    shutil.rmtree(STAGE, ignore_errors=True)
    os.makedirs(os.path.join(STAGE, "database"))
    shutil.copy2(SRC_EXE, os.path.join(STAGE, "ResearchToolset.exe"))
    shutil.copy2(SRC_DB, os.path.join(STAGE, "database", "database.db"))

    with io.open(os.path.join(STAGE, u"便携版说明.txt"), "wb") as fh:
        fh.write(b"\xef\xbb\xbf")  # BOM：记事本直读
        fh.write((READM % (ver, ver, nsh_version())).encode("utf-8"))

    zip_path = os.path.join(DIST, "ResearchToolset-v%s-portable-win-x64.zip" % ver)
    if os.path.exists(zip_path):
        os.remove(zip_path)
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for base, _dirs, files in os.walk(STAGE):
            for name in files:
                full = os.path.join(base, name)
                zf.write(full, "ResearchToolset/" + os.path.relpath(full, STAGE).replace("\\", "/"))

    print("staged :", STAGE)
    print("  exe  ", os.path.getsize(os.path.join(STAGE, "ResearchToolset.exe")), "B")
    print("  db   ", os.path.getsize(os.path.join(STAGE, "database", "database.db")), "B")
    print("  说明 ", os.path.getsize(os.path.join(STAGE, u"便携版说明.txt")), "B")
    print("zip    :", zip_path, os.path.getsize(zip_path), "B")


if __name__ == "__main__":
    main()
