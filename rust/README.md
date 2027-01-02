# term-player — Rust 版开发说明

`term-player` 现在是 **Rust 单版本**：`src/` 编出可执行文件 `tp`（Windows `tp.exe`，Android/Unix 为 `tp`），
播放引擎只走 mpv，元数据走 ffprobe。用户向文档在仓库根的 [README.md](../README.md)。

> 历史：最初是 Node 实现（`player.js` + `lib/`，无 npm 依赖）；2026-12 在 `rust-port` 分支用 Rust 重写并逐帧对齐，
> 2026-12-22 起 `tp` 默认指向 Rust 版，**2026-12-23 清理掉 Node 实现、Node 测试与回退脚本**。
> 旧 Node 版只留在 git 历史（重写前的旧提交，如 `f3632ab` 及更早）与 27 帧 golden 快照（从旧渲染器冻结的基线）里。2026-12-23 已把 `rust-port` 合并进 `main`。

## 构建与运行

需要 Rust 1.99+ 工具链（开发机：`CARGO_HOME=D:\chengxu\dev\rust\cargo`、`RUSTUP_HOME=D:\chengxu\dev\rust\rustup`，PATH 加其 `cargo\bin`）。

```powershell
cd rust
cargo build --release
.\target\release\tp.exe "<音乐目录>"
```

**配置目录**（`src/config.rs::default_config_dir`）：优先环境变量 `TP_CONFIG_DIR`；否则从 exe 所在目录向上找仓库根
（含 `rust/Cargo.toml` 的目录）——开发时 `rust\target\release\tp.exe` 对应仓库根 `config.json` / `meta-cache.json`；
找不到就用 exe 所在目录（发行包 / Termux：配置跟着 exe 走）。

**绑成 `tp` 命令**：仓库根运行 `install-tp.cmd` → 写 `%USERPROFILE%\.local\bin\tp.cmd` 指向 `rust\target\release\tp.exe`，
并删除旧版遗留的 `tp-node.cmd` / `tp-rs.cmd`。没有 Rust 构建时它报错并提示先 `cargo build --release`，不再回退 Node。
不再提供 `tp-node` / `install-tp-node.cmd`（Node 回退版已随 Node 清理移除；需要旧版请从 git 历史的重写前提交 `f3632ab` 或更早取）。

## 打包

```powershell
powershell -ExecutionPolicy Bypass -File rust\scripts\pack-release.ps1        # → dist\term-player-rs-<日期>.zip
powershell -ExecutionPolicy Bypass -File rust\scripts\pack-release.ps1 -NoDocs  # 仅 exe + README/LICENSE
powershell -ExecutionPolicy Bypass -File rust\scripts\pack-android.ps1 [-Build] [-Ndk <dir>]  # → dist\term-player-android-arm64-<日期>.zip
```

`-Build` 先跑 `cargo build --release --locked`（Android 调 `build-android.ps1`），否则要求产物已存在。
发行包含 `tp(.exe)`、**根 `README.md`**（用户文档）、`LICENSE`、`docs/` 截图（`-NoDocs` 不含）；Android 包另有 `README-termux.txt`。

## 发布（GitHub Release）

`rust\scripts\release.ps1` 负责把一次发行发布出去：自动 `cargo build --release --locked` + 打包 + 打 tag + 建 Release + 上传资产。朋友端的 `share-music\friend-setup.ps1` 永远从 `releases/latest/download/term-player-rs-win-x64.zip` 下载，所以发完新版他们只要重跑脚本即可。

```powershell
# 平时改动：改代码 → 测试 → 实机/自检 → 更新文档 → 提交并推送 main
git add -A; git commit -m "fix: ..."; git push origin main

# 发布新版（tag 必填；资产名固定，tag 建议 v<日期>）
pwsh -File rust\scripts\release.ps1 -Tag v2027.01.01
pwsh -File rust\scripts\release.ps1 -Tag v2026.12.24 -Notes "修复了 xxx"      # 或 -NotesFile notes.md
```

- 前置条件：工作区干净、HEAD 已推到 `origin/<当前分支>`、`gh` 已登录（`repo` scope）、该 tag 还不存在。同名 tag/release 已存在会直接报错，换一个 tag（如 `v2026.12.23-2`）即可。
- 上传资产（固定名，`releases/latest/download/<名>` 永久可用）：`term-player-rs-win-x64.zip`（= `dist\term-player-rs-<yyyyMMdd>.zip` 的副本）、`term-player-android-arm64.zip`（若当天 `dist\term-player-android-arm64-<yyyyMMdd>.zip` 存在，否则跳过并提示）、`SHA256SUMS.txt`。Release 的 tag 指向运行时 HEAD；脚本会打印页面地址与 sha256。
- 选项：`-Draft` 草稿；`-SkipBuild` 不重新编译；`-NoAndroid` 只发 Windows；`-Title` 自定义标题；`-Repo` 换仓库。直连 GitHub 失败时会自动改用本机代理 `127.0.0.1:7897` 重试（仅本机方便，不是必须）。
- 发布后同步更新 `README.md` / `PLAN.md` / 交接里的 hash、测试数（与普通提交一样）。
- 发布记录：`v2026.12.23` = 首个 Rust 单版本（Windows zip 10,307,169 B，sha256 `cc1dbb61…8b43cc`；另含 Android zip 与 `SHA256SUMS.txt`）。
- 发布记录：`v2027.01.01`（Latest，tag target `654370c`）= 只读 `.m3u8` 歌单 + 左栏同屏 + `[` `]` 循环、撤销 `?` 隐藏提示、退出残留修复、五轮内部重构；Windows `term-player-rs-win-x64.zip` 10,342,797 B sha256 `A1817A7F…36AA3`（6 文件，含三张截图）；Android `term-player-android-arm64.zip` 2,852,560 B sha256 `BE34D9FD…6DB09A`（重新交叉构建，`tp` 6,249,152 B）；`SHA256SUMS.txt`；已用 `releases/latest/download/...` 实测下载 sha 与本地一致。

## 源码结构

| 文件 | 职责 |
|---|---|
| `src/main.rs` | 入口；panic 时恢复终端（raw mode / 备用屏 / 光标） |
| `src/cli.rs` | 命令行入口与启动：`parse_args`、`merge_config_into_opts`、`--show-config`/`--set-dir`/`--set-remote`/`--forget`/`--help` 等一次性选项、`run_main` |
| `src/app/` | 运行时状态机（按职责拆 8 个子模块）：`mod.rs`（App 字段/`new`/通用/持久化，约 230 行）、`collection.rs`（左栏 `[` `]` 循环、本地重扫与分类过滤、本地/远程切库，约 350 行）、`metadata.rs`（ffprobe 元数据队列/磁盘缓存、歌词索引与加载，约 168 行）、`playlist_scope.rs`（只读 `.m3u8` 歌单作用域，约 116 行）、`playback.rs`（载入与超时重试、并发守卫、切歌、播放模式、seek/倍速，约 438 行）、`keys.rs`（搜索/全局/导航/动作键分发 + `split_keys`）、`eq_panel.rs`（均衡器面板交互）、`tui.rs`（`tick`/`render_frame`/渲染查询/`cleanup`/`quit`/`start_tui`） |
| `src/backend.rs` | mpv 后端：Windows 命名管道 / Unix socket JSON IPC、加载与超时重试、加减速/音量/EQ、`job` 模块（Windows Job Object 绑定 mpv 生命周期） |
| `src/render.rs` | 一帧构造与差分重绘：进度条、歌词区、列表区（三列/两列/单列）、分类树、均衡器面板、底部提示条；只读 `State` / `Opts` / `PlaybackView`（不依赖后端类型）。列表视图拆成 `list_layout` / `list_header_lines` / `build_list_sidebar` / `build_display_rows` / `build_list_rows` / `list_heading` / `list_lyric_rows`，`render_list` 只做编排；歌词视图拆成 `push_no_song_empty` / `now_playing_head_lines` / `lyrics_area_height` / `lyric_view_lines` / `lyrics_placeholder_lines`，`render_now_playing` 只做编排；列表分组拆成 `group_view`（按 relDir 分桶/排序/相对组名）/ `parent_group` / `group_prefix`，`build_display_rows` 只负责把分组展开成展示行；进度/均衡器/列表头部再拆出 `progress_texts`、`eq_panel_head_lines`、`eq_panel_window`、`eq_bar`、`list_empty_text`、`list_playing_line`，`progress_line` / `render_eq_panel` / `list_header_lines` 只做编排 |
| `src/config.rs` | `config.json` 读写（原子写、损坏保护、10 秒节流、大小写无关 `pathKey` 续播）、配置目录定位 |
| `src/library.rs` / `src/paths.rs` | 扫描、多级分类树、过滤/分组/排序、路径键 |
| `src/playlists.rs` | 歌单 `.m3u8` 读写与解析、条目 → 歌曲（本地绝对路径；远程 `tp://remote/<百分号编码 rel_path>`；相对路径/UTF-16LE/唯一文件名兜底）；目录 `<配置目录>/playlists/` |
| `src/probe.rs` | ffprobe 探测、并发上限、磁盘缓存 `meta-cache.json`、失败 3 次不再重试 |
| `src/lyrics.rs` | 歌词查找/评分/编码回退/`[offset:]`/头部噪声剥离 |
| `src/remote.rs` | share-music 客户端：`/api/list`、`/api/lyrics`、`/media?...&br=`，平台 TLS 后端 |
| `src/eq.rs` / `src/format.rs` / `src/state.rs` / `src/ui.rs` / `src/toolsearch.rs` | 均衡器状态、显示名、运行期状态（含渲染用 `PlaybackView` 快照）、宽度规则、找工具（`find_tool`，如 mpv/ffprobe） |
| `src/selftest.rs` | `--selftest` / `--rendertest` |

测试：`tests/app_behaviour.rs`、`args_and_keys.rs`、`golden_frames.rs`（27 帧，`tests/golden/`）、`oneshot_config.rs`、`remote_app.rs`、`remote_http.rs`、`playlists.rs`（歌单：面板/作用域/导入/远程条目/窄屏渲染/左栏 b 面板与常驻歌单列表）；
`examples/remote_e2e.rs`、`remote_play_e2e.rs` 联调真实 share-music；`scripts/`：打包、Android 交叉构建、`termux-build.sh`、`test-terminal.py`（ConPTY 边界自动化，需 `pip install pywinpty`）。

## 设计取舍（与早期 Node 对照）

- 参数解析手写（不用 clap）；报错/帮助文案、一次性配置写失败退出码 1 与旧版一致（`--help` 已改为 `tp` 用法，不再提 Node）。
- TUI 绘制沿用原 ANSI 渲染算法 + `crossterm` 输入/终端，未引入 ratatui；宽度按原 `visWidth` 规则移植（`ui.rs`）。
- HTTP 用 `ureq`：Windows `native-tls`（系统 schannel），非 Windows `rustls + ring`（显式 ring provider；不依赖 OpenSSL 开发包）。
- 文件监视用轮询（曲库约 0.8 s、歌词约 1.2 s）：跨平台一致、便于测试。
- Windows 上 mpv 挂在 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 的 Job Object 上：关终端窗口 / 强杀 `tp` 时由内核一并终止 mpv，不留孤儿（2026-12-22 修）。
- 远程载入：单次 30 s（本地 4 s）；远程等不到 `file-loaded` 会在同一代内自动重发 `loadfile`，最多 3 次；`mpv 无法打开该文件` 这类偶发错误隔 300 ms 重试。载入 >3 s 时顶栏每秒提示 `正在载入…已等 Ns`（2026-12-22 修）。
- 元数据按需探测：缓存命中即时补全（一次可补齐可见范围）；冷缓存每次最多新起 3 个 ffprobe，队列每轮继续泵到空为止（2026-12-23 修：之前 `added==0` 就停泵，导致可见行一直 `--:--`）。
- 路径 fixture 用 `MAIN_SEPARATOR`；golden 比较前把 `\` 归一 `/`（golden 里目录用 `X:/m`）。
- TUI 输出纪律（2027-01-02）：终端被 TUI 接管（备用屏）期间**绝不直接写 stdout/stderr**——裸写会落在上一帧末尾，换行即顶滚整屏而差分重绘还按旧坐标覆盖，留下残影。远程库失败等用户可见错误走 `App::say`（顶部消息）；`config.rs` 的读写失败与渲染错误走 `ui::stderr_warn`（`ui::TUI_ACTIVE` 为真时静默，非 TUI 的 CLI 路径照常打印）。
- 模块边界（2027-01-01 第五轮重构）：`split_keys` 从 `app/mod.rs` 挪到 `keys.rs` 并经 `pub use keys::split_keys` 保持 `tp::app::split_keys` 路径；`catalog.rs` 拆成 `collection.rs`（左栏循环/重扫/分类过滤/本地·远程切库）与 `metadata.rs`（元数据队列/歌词）；`render.rs` 再拆小函数：`progress_texts`（进度行右侧素材）、`eq_panel_head_lines` / `eq_panel_window` / `eq_bar`、`list_empty_text` / `list_playing_line`，`progress_line` / `render_eq_panel` / `list_header_lines` 各自只剩 40–55 行编排。
- 模块边界（2027-01-01 第四轮重构）：`build_display_rows` 拆出 `group_view`（分桶/排序/相对组名，约 68 行）与 `group_prefix`/`parent_group`，本函数只留展示行构造（约 64 行）；`catalog.rs` 再拆出 `playlist_scope.rs`（只读 `.m3u8` 歌单作用域 116 行），`catalog.rs` 剩约 512 行（左栏循环/重扫/分类过滤/切库/元数据/歌词）。
- 模块边界（2027-01-01 第三轮重构）：`render_now_playing`（曾 231 行）拆成空态 / 头部行 / 歌词区高度 / 歌词行 / 无歌词占位，只留约 72 行编排；`app` 再把均衡器面板拆到 `eq_panel.rs`、主循环与终端生命周期拆到 `tui.rs`，`app/mod.rs` 只剩 App 字段/new/通用/持久化（约 270 行）。
- 模块边界（2027-01-01 第二轮重构）：`render_list`（曾 518 行）拆成布局/头部/左栏/分组/行/表头/右栏歌词七个纯辅助函数；`state.songs` 统一由 `App::sync_lib_songs()` 写入（切库、远程刷新、重扫、退出歌单四处都走它）；`app` 拆为目录模块 `app/{mod,catalog,playback,keys}.rs`（mod 只留 App 字段/new/EQ/持久化/主循环/退出，按键分发独立到 `keys.rs`，`crate::app::*` 路径与全部测试不变）。
- 模块边界（2027-01-01 第一轮重构）：`render.rs` 只接收只读 `State`、`Opts` 与 `PlaybackView { state, speed, volume, pos, dur }` 快照——`App::playback_view()` 每帧从后端读一次，渲染层不再 `use crate::backend::MpvBackend`；`cli.rs` 独立承担参数解析、配置合并、一次性选项与 `run_main`，`app.rs` 只留运行时状态机（`toolsearch::find_tool` 负责找 ffprobe 等外部工具）。
- 歌单（2027-01-01 改为纯外部只读 + 左栏同屏）：歌单只是 `<配置目录>/playlists/*.m3u8` 文件，程序**不再提供任何管理界面**（新建/改名/删除/导入/加歌/移出全部在程序外改文件）——`playlists.rs` 只保留解析与条目→歌曲解析（`parse_m3u8`/`decode_text`/`resolve`/`load_all`，`Resolved { songs, missing }`）；`State` 只剩 `playlists`、`playlist_scope` 两个字段（删除 `PlaylistPanelMode`/`PlaylistPrompt`/`playlist_panel`/`playlist_prompt`/`playlist_confirm_delete` 等）。**左栏**：`render_dir_tree` 永远画上半部分分类树（歌单作用域时不亮任何分类，`render_dir_bar` 同理），`render_playlist_section(state, cols, budget)` 画下半部分（空行 + ` 歌单 N 个` + ` 名字 N 首`，当前歌单用 `dir_chip` 蓝底高亮；预算不够围绕当前开窗，标题显示 `当前/总数`）；`render_list` 把两者拼成同一列 `tree_lines`（预算 `sidebar_avail = rows-5`），没有 `b/a` 面板、没有常驻列表/面板切换。**选择**：`[` / `]` → `App::cycle_sidebar(step)`，在 `全部 → state.dirs 各节点 → state.playlists…` 里一路循环回绕：落在分类 = 设 `dir_filter` + `apply_filter`（在歌单里则先 `exit_playlist_scope`）；落在歌单 = `activate_playlist`；每次切换前 `refresh_playlists()` 重读文件（外部改动即时生效；若当前歌单被删/改名则 `refresh_playlists` 里安静退回曲库）；切完 `save_play_state(true)`。`Esc` 在歌单里 `exit_playlist_scope(true)` 回曲库；`activate_playlist` 不再清理面板字段；保留 `config.playlist` 重启恢复（`restore_playlist_scope`）。`help_items`：删除面板分支与 `b/a/x`，`[]` 说明在有歌单时显示 `分类/歌单`（无歌单时仍 `分类`，旧 golden 不变），歌单作用域追加 `Esc 回曲库`；空态提示改为「（[ ] 换歌单，Esc 回曲库）」。

## 验证结果

最新（2027-01-02：五轮重构后，修远程预取失败时裸写 stderr 顶滚备用屏导致的「两行进度条」残影；歌单为纯外部只读 + 左栏同屏）：

- `cargo fmt --check` 通过；`cargo clippy --all-targets -- -D warnings` 0 警告。
- `cargo test`：**118 passed / 0 failed**（68 lib + 22 `app_behaviour` + 11 `args_and_keys` + 1 `golden_frames`(27 帧) + 4 `oneshot_config` + 6 `playlists` + 3 `remote_app` + 3 `remote_http`）；Windows 专属 `backend::tests::job_object_kills_child_when_handle_closes` 使 WSL/Linux 上为 117/0。新增回归 `remote_app::silent_remote_failure_is_shown_as_message_not_raw_stderr`（启动静默预取远程库失败只写顶部消息、不裸写 stderr）。`?` 已不是快捷键（`app_behaviour::question_mark_is_no_longer_a_hints_toggle`：`?` 不写配置、不产生消息，搜索框里仍是普通字符；配置不再写 `showHints`）。渲染快照回归：`app_behaviour::playback_view_is_a_pure_snapshot_of_backend`（无后端 `None`；有后端时 `state/speed/volume/pos/dur` 正确；快照是值拷贝，后端之后变化不影响已取出的那份；`PlaybackView::default()` = stopped/1x/0）；golden 27 帧改用 `PlaybackView` 字面量、逐行输出不变。退出与歌单持久化回归：`app_behaviour::tick_after_quit_does_not_render_or_touch_state`（quit 后 tick 不渲染、帧缓存不动；正常 tick 照常出整帧）、`playlists::playlist_scope_is_remembered_across_restarts_until_esc`（进入歌单保存 `playlist=通勤`；模拟重启恢复作用域与 m3u8 顺序、提示已恢复、左栏常驻歌单列表；Esc 回曲库写回 `null`；重启回曲库；歌单不存在恢复失败留曲库）。歌单测试（`tests/playlists.rs` 6 项）：`sidebar_shows_folder_tree_and_playlists_together`（左栏上半分类树 + 下半歌单区同屏、只有一个高亮项、无 `b/a/x` 管理键、`[]` 说明为 `分类/歌单`）；`bracket_keys_cycle_category_tree_then_playlists_and_wrap`（`]` 一圈 = 各分类 → 各歌单 → 回全部；`[` 反向；歌单内 m3u8 顺序；`Esc` 回曲库保留分类；`bax` 无副作用且不改写文件）；`external_edits_are_reloaded_on_cycle_and_deleted_scope_falls_back`（程序外改歌单/新增/删除文件，按 `[` `]` 重读即时生效；当前歌单被删安静退回曲库；清空歌单后提示复原）；`playlist_scope_is_remembered_across_restarts_until_esc`（`]` 进歌单写 `config.playlist`、模拟重启恢复顺序/提示/左栏、`Esc` 后写 `null`、歌单不存在不恢复）；`playlist_entries_missing_remote_and_read_only`（本地+远程+缺失条目解析顺序、`N 首找不到`、左栏按条目数、文件一字不改）；`playlist_sidebar_layout_is_sane_across_widths_and_long_lists`（21 张歌单含超长名，140–20 列 × 30–10 行不超宽不超行，窗口标题 `歌单 21 个 · 17/21`，无歌单时无歌单区）。`playlists.rs` 单测 6 项：解析/注释/EXTINF、远程前缀+百分号解码与 roundtrip、UTF-16LE/UTF-8 BOM、本地绝对/相对/文件名兜底/missing、远程+空库 missing、`load_all` 只读外部 m3u8（排序/忽略非 m3u8/前后文件不变）。
- `--rendertest` 矩阵（120/100/80/76/70/60/40 × 30/24/20/18 = 28 组）：超宽 0 行；单元测试另覆盖 120/100/84/80/76/70/60/40/20 列 × 30/24/20/18/10 行。
- 真实库（222 首）`--selftest` 约 7 s 全过（扫描 / 元数据 / 歌词 / mpv 播放 / seek / 暂停 / 倍速 / 暂停载入 / 文件监视），前后 config/meta 哈希不变。
- 终端边界自动化 `scripts/test-terminal.py`：非 TTY rc=1 + 提示、无 alt-screen；Ctrl+C 约 0.4 s 退出 0 并恢复终端、无 panic；resize 140x40→100x30 约 0.8 s 整帧重绘到 30 行；播放中按 `q`：退出 0 且 `LEAVE_ALT` 之后没有任何字节（旧 bug 会多出一帧进度条）。4/4。
- 2027-01-02 TUI 残影修复验证：真实 Windows Terminal（1972×1094）里启动 tp 且远程预取返回 502 → 画面保持正常（单行进度条、列表/歌词对齐），顶部短暂显示「连不上远程库：远程库返回 502」；修复前同场景会因裸 `eprintln` 的换行把备用屏顶滚一行，出现两行进度条 + 列表错位。
- 远程实测：`examples/remote_e2e.rs` 扫描 221 首约 190–230 ms；`remote_play_e2e.rs` 校验 `/media` Range 206 / `audio/mpeg` / ID3 并驱动 mpv 播放/seek/暂停/恢复（Windows 与 WSL 均过）。
- Windows 10（19045）+ Windows Terminal / PowerShell 7 真实 TUI 实测（键盘、列表/歌词视图、EQ、退出恢复）。PowerShell 5.1 不再支持（控制台不解析 alt-screen）。
- Linux：WSL Ubuntu 24.04 原生 `cargo build --release` / `cargo test` / `--selftest` / `--rendertest` 均通过（无 libssl-dev）。
- Android：NDK r27c `aarch64-linux-android` 交叉构建（`scripts/build-android.ps1`，可 `-Arch x86_64`）；API 24/30 x86_64 模拟器 + Termux 用户态（proot/qemu 与原生构建）验证；**真机 Termux**（Redmi 2311DRK48C，Android 15 / arm64-v8a）实测：默认 AO 下 `--selftest`、本地 TUI 播放（`opensles`/`aaudio` 可初始化，AudioTrack 非零振幅）、Tailscale 后 MagicDNS + `https://star.tail055963.ts.net:8443` 远程切库/播放/切歌/暂停/均衡器/`q` 退出均通过；真机 Termux 内 `sh scripts/termux-build.sh --offline` 4m08s 原生构建通过（6,159,048 B），原生构建版 `--selftest` 6.94 s 全过、`--rendertest` 0 超宽。
- 2026-12-22 远程慢载入与流槽泄漏（share-music 服务端 + 客户端重试 + 耗时提示）与 `tp` 切换 Rust 的验证记录见交接文档 `C:\Users\glx\Desktop\pi\交接文档\02-term-player.md`。

## 性能（2026-12-20 对照快照，Windows 10 19045，`D:\glx\Music` 219–221 首）

对照脚本（`bench.ps1` / `bench-firstframe.py`）依赖旧 Node 实现，已随 Node 版清理移除；以下为清理前实测数据：

| 场景 | Node（ms） | Rust（ms） | 证据 |
|---|---:|---:|---|
| `--help` 冷启动 | 61.8 | 30.1 | 5 次交替取中位 |
| `--rendertest 100x30` | 136.1 | 75.3 | 同上；峰值 RSS Node ~72 MB / Rust ~11 MB |
| 真实 TUI 首帧（ConPTY 140x40，暖 meta-cache） | 83.0 | 22.1 | 预热 1 次后交替 5 次取中位（2026-12-20） |
| 真实 TUI 首帧（清空 meta-cache 首次） | 104.0 | 137.8 | 各 1 次；Rust 首帧前同步探测可见行，故冷首启反而慢 |

## 常用命令

```powershell
$env:TP_REMOTE_BASE = "https://star.tail055963.ts.net:8443"; $env:TP_REMOTE_TOKEN = "<token>"
cargo run --example remote_e2e                                   # 只测列表/歌词 API
$env:TP_AO = "null"; cargo run --example remote_play_e2e         # 校验 /media Range 并驱动 mpv 播放/seek/暂停/恢复
$env:TP_REMOTE_SONG = "独角"; $env:TP_REMOTE_BITRATE = 96        # 可选：按歌名挑歌、指定码率

python scripts\test-terminal.py --library "<音乐目录>"           # 需要 pip install pywinpty
powershell -File scripts\build-android.ps1 -Ndk D:\chengxu\android-ndk\android-ndk-r27c
sh scripts\termux-build.sh --offline                             # 在 Termux 里原生构建（低内存 TP_BUILD_JOBS=1）
```

## 待办 / 已知限制

- 观察一段时间后再做其它增强；真机上仅验证过单机型与常用远程流程（未做多机型音频路由压力测试）。
- Android 原生构建、真机音频、Tailscale 远程已验证的范围与边界见根 README「已验证的平台」与交接文档。
- 旧 Node 版对拍脚本已删；若将来需要再对照，从 git 历史的重写前提交（`f3632ab` 或更早）取 `player.js` / `lib/`。
