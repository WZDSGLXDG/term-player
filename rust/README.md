# term-player Rust 版（`rust-port` 分支；2026-12-22 起 `tp` 默认）

Node 版 (`player.js` + `lib/`) 的 Rust 移植，目标行为与界面逐帧对齐，Node 版保持原样可回退。

## 构建与运行

需要 Rust 1.99+ 工具链（开发机路径 `D:\chengxu\dev\rust\cargo\bin`）。

```powershell
cd rust
cargo build --release
.\target\release\tp.exe "<音乐目录>"
```

与 Node 版共用同一份 `config.json`、`meta-cache.json`（在仓库根目录）：
开发时 `target/<profile>/tp.exe` 会向上找到含 `player.js` 的仓库根，找不到则用 exe 所在目录。
环境变量 `TP_CONFIG_DIR` 可指定配置目录（测试用）。

### 切换 `tp` / 回退 Node（2026-12-22 已切换）

在仓库根目录运行 `install-tp.cmd`：`tp` 绑定到 `rust\target\release\tp.exe`（同时写 `tp-rs` 别名和 `tp-node` → `node player.js`）。如果 `rust\target\release\tp.exe` 不存在（例如只拿到 Node 版源码包），`tp` 会退回 Node 版。回退：直接用 `tp-node`，或运行 `install-tp-node.cmd` 把 `tp` 重新绑回 `player.js`。旧的 `install-tp-rs.cmd` 仍可用，只写 `tp-rs.cmd`。

### 打包

```powershell
powershell -ExecutionPolicy Bypass -File rust\scripts\pack-release.ps1        # 含截图
powershell -ExecutionPolicy Bypass -File rust\scripts\pack-release.ps1 -NoDocs  # 仅 exe + README/LICENSE
```

产物在 `dist\term-player-rs-<日期>[-nodocs].zip`；加 `-Build` 会先跑 `cargo build --release --locked`，否则要求 `tp.exe` 已构建。

## 已实现（2026-12-20）

- 参数解析与 `--help` / `--show-config` / `--set-dir` / `--set-remote` 等：与 Node 版输出一致（已比对）；一次性配置写入（`--set-dir` / `--set-remote` / `--forget`）写盘失败时退出码 1、不打印成功提示（Node 同步修复）。
- 本地扫描、多级分类树、三列布局（左树 / 中歌单 / 右歌词）、搜索、分组、滚动、歌词头部剥离。
- 播放后端 mpv（Windows 命名管道 / Unix socket）：加载、暂停、seek、音量、倍速、EQ `af`、事件、超时；Windows 轮询读取避免命名管道同步读写互锁。Windows 上 mpv 挂在 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 的 Job Object 上（`backend.rs::job`）：关终端窗口或 `tp` 被强杀时由内核一并终止 mpv，不再留下后台孤儿（2026-12-22 修）。
- 配置原子写、损坏保护、10 秒节流、`pathKey` 大小写无关续播、`last` 续播。
- 远程库：`/api/list`、`/api/lyrics`、`/media?...&br=`；`r` 切换本地/远程；歌词缓存、懒加载。
- 10 段均衡器 + 前置/低音/高音/限幅，面板实时生效。
- 文件监视：800ms/1200ms 轮询（跨平台一致），自动刷新歌曲与歌词。
- `--rendertest`、`--selftest`、`--show-config`、`--help` 已可用。

## 验证结果（2026-12-20 复测）

- `cargo test`：100 passed / 0 failed（61 lib + 18 `app_behaviour` + 11 `args_and_keys` + 3 `remote_http` + 2 `remote_app` + 4 `oneshot_config` + 1 `golden_frames`，golden 含 27 帧；其中 `backend::tests::job_object_kills_child_when_handle_closes` 仅在 Windows 编译/运行，Linux/WSL 上为 99/0）。
- 远程 HTTPS 实联（`examples/remote_e2e.rs`，真实 share-music）：扫描 221 首约 190–230 ms，歌词抽样能取到。
- `cargo clippy --all-targets`：0 警告；`cargo fmt` 通过。
- `--rendertest` 矩阵（120/100/80/76/70/60/40 × 30/24/20/18 = 28 组）：超宽 0 行。
- 单元测试里列表/歌词视图宽度循环覆盖 120/100/84/80/76/70/60/40/20 × 30/24/20/18/10。
- `tp.exe "$env:TEMP\tp-rs-music" --selftest`：扫描 / 歌词命中 / 播放 / seek / 暂停 / 倍速 / 暂停载入 / 文件监视全部 OK（约 6.8 s）。
- 27 个 golden 帧与 Node 版逐行全等（渲染去 ANSI 后比对，含 list/lyrics/搜索/EQ 面板/远程/窄屏）。
- 真实曲库 `--rendertest`：Node 与 Rust 输出行数/宽度一致、0 超宽；差异只在进度条脉冲位置（按时间闪烁）与未缓存行的时长——Node 只 `await` lookahead 的几首，其余靠后台 kickMeta 竞态补齐，常显示 `--:--`，Rust 同步探测把可见行全补齐（真实时长）。诊断输出不作逐字节对齐，交互渲染对齐由 27 帧 golden 保证。
- `--show-config`、`--help` 与 Node 版逐字节一致。
- Node 测试 438/0 通过（新增 7 条一次性配置写入失败用例；Rust 侧 `tests/oneshot_config.rs` 4 项对应）。
- 真实 TUI 已在 Windows Terminal + pwsh 7 中实测（键盘操作、列表/歌词视图、退出恢复）。PowerShell 5.1 不再作为支持目标（其控制台不解析 alt-screen 序列）。
- 终端边界自动化（`rust/scripts/test-terminal.py`，pywinpty ConPTY，临时 `TP_CONFIG_DIR`，不碰真实配置）：非 TTY 启动打印提示并 rc=1、无 alt-screen；TUI 内 Ctrl+C 约 370–397 ms 退出 0 并恢复终端（离备用屏、显示光标、无 panic）；运行中 140x40→100x30 缩放约 0.8 s 内整帧重绘（最大引用行 30、页脚仍在），随后 `q` 退出 0。3/3 连续 4 次稳定通过。
- 远程慢载入与流槽泄漏修复（2026-12-22）：   - share-music 服务端（`server.mjs`）：客户端在等整首转码期间断开时，转码完成后不再 `writeHead`/登记流；`trackStream` 与看门狗也会清掉已经 `destroyed`/`writableEnded` 的流记录。修复前手机 TUI 连按 `n` 快速跳冷歌，`/api/info` 的 `streams` 会从 0 涨到 4 并卡住（实测 20:27 下一首报 `mpv 无法打开该文件`，60 s 空闲看门狗回收后才恢复，与「再按一次 Enter 就能播」吻合）；修复后同样连按 `n` ×10，`streams` 全程 0、转码缓存正常落盘、下一首正常播放。   - Rust `backend::load`：远程载入单次 30 s 等不到 `file-loaded` 不再立刻判失败——同一代内自动重发 `loadfile` 重试，最多 3 次（`timeout_ms >= 10000` 时启用；本地 4 s 仍单次不重试）；`mpv 无法打开该文件` 这类偶发错误也会隔 300 ms 再试。mock 探针验证：首次连接拖 12 s 再成功 → 第 1 次超时（10 s）后立刻换新连接重试，`load -> Ok(())` 共 10.65 s；三次都卡住 → 30.17 s 后 `Err("mpv 载入超时")`。   - 载入耗时提示：`play_song` 记录 `load_started_ms`；`tick` 调 `update_load_note`，载入超过 3 s 后顶栏每秒刷新 `正在载入…已等 Ns`，成功/失败即清；载入期间保持渲染，进度条脉动不再停。`app_behaviour::slow_load_shows_elapsed_note_and_clears_on_success` 覆盖。   - 真机复测（2026-12-22，aarch64 交叉构建 6,189,472 B 推到手机）：远程库冷歌 `僕が夢を捨てて大人になるまで` 载入期间顶栏实拍到 `正在载入…已等 3s`，随后正常播放（00:03 / 03:35）并清掉提示；连按 `n` 快速跳歌后 `streams` 保持 0、下一首正常开播。 
- 关闭终端后 mpv 孤儿修复（2026-12-22）：用户反馈「tp 打开一首歌播放时直接关闭终端，它还会在后台播放，新开终端也控制不了，再试一次还会再多一个后台」。修复前复现：Python 用 `CREATE_NEW_CONSOLE` 起 `tp.exe "D:\glx\Music"`，另一进程 `AttachConsole` 后 `PostMessageW(GetConsoleWindow(), WM_CLOSE)` 关窗（等价点终端 ×）→ `tp.exe` 已消失，`mpv.exe`（父进程为已死的 tp pid，管道 `\\.\pipe\term-player-<旧pid>-<ts>`）仍存活继续播放；根因是控制台关闭时系统直接终止 tp、不跑 `Drop`/`cleanup`，而 `CREATE_NO_WINDOW` 启动的 mpv 没有父进程约束。修复：`rust/src/backend.rs` 新增 `job` 模块（直接 FFI `kernel32`）：`spawn_once` 启动 mpv 后立刻 `CreateJobObjectW` + `SetInformationJobObject(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)` + `AssignProcessToJobObject`，Job 句柄存 `Shared.job` 随 tp 存活；`kill_child` 置 `s.job=None` 关句柄连带清理作业；`dispose`、正常退出、崩溃、被强杀都走内核兜底。验证：修复后同样新控制台关窗、真实 Windows Terminal 窗口关窗、`Stop-Process -Force` 强杀 tp 三种关法下 `tp.exe` 与 `mpv.exe` 均 0 残留；`--selftest`（真实库 222 首）7.07 s 全过、config 哈希不变、无残留 mpv；`test-terminal.py` 3/3；`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 0 警告、`cargo test` 100/0（61 lib + 18 + 11 + 1 golden + 4 + 2 + 3；新增 Windows 专属回归测试 `backend::tests::job_object_kills_child_when_handle_closes`：`cmd /c ping -n 30` 模拟子进程，关 Job 句柄后 5 s 内被系统终止）；WSL 最新源码 `cargo test` 99/0（该 Job 测试仅 Windows）。Node 回退版（`tp-node` / `node player.js`）关控制台实测 node 与 mpv 一并退出、无孤儿，未改 Node 代码。
## 性能对比（2026-12-20，`D:\glx\Music` 219 首，`rust/scripts/bench.ps1`）

每个场景先预热 1 次，再交替测量 5 次；取中位数。`--rendertest` 是冷启动代理（扫描 + 建歌词索引 + 渲染一帧后退出），不是真实 TUI 首帧计时。

| 场景 | Node（ms） | Rust（ms） | 加速 | Node 峰值 RSS | Rust 峰值 RSS |
|---|---:|---:|---:|---:|---:|
| `--help` | 61.8 | 30.1 | 2.1x | 58.5 MB | 2.0 MB |
| `--rendertest 100x30` | 136.1 | 75.3 | 1.8x | 71.9 MB | 10.6 MB |
| `--rendertest 120x30` | 139.4 | 71.1 | 2.0x | 72.0 MB | 10.5 MB |

RSS 是轮询采样到的 `PeakWorkingSet64`，属于近似值。结果符合 PLAN M4 目标方向（Rust 峰值内存 ~11 MB < 20 MB）。

### 真实 TUI 首帧（2026-12-20，`rust/scripts/bench-firstframe.py`，140x40，`D:\glx\Music` 221 首）

在 Windows ConPTY 伪终端里启动真实 TUI，计时到收到第一帧帧头 `♪`（`setup` 首字节 / `alt` 进备用屏 / `frame` 首帧）。需要 `pip install pywinpty`；脚本用临时副本跑，不会动仓库里的 config/meta-cache。

| 场景 | Node | Rust |
|---|---:|---:|
| 暖 meta-cache（预热 1 次后交替 5 次取中位） | 83.0 ms | 22.1 ms |
| 清空 meta-cache 后首次（各 1 次） | 104.0 ms | 137.8 ms |

暖缓存下 Rust 约 3.7 倍快、达到 PLAN 的 <100 ms 目标；`setup` 约 6 ms（终端查询），进备用屏 Node ~79 ms / Rust ~20 ms。**无缓存首启 Rust 比 Node 慢**（~138 vs ~104 ms）：Node 只同步等 lookahead 几首、其余 `--:--` 后台补；Rust 首帧前同步探测可见行以显示真实时长。两者都只计到首帧，不是冷盘基准。

## 与 PLAN.md 的差异

- 参数解析：手写（不用 clap），为了与 Node 版报错/帮助文字完全一致。
- TUI 绘制：沿用 Node 的 ANSI 渲染算法 + `crossterm` 输入/终端，未引入 ratatui/unicode-width（宽度按 Node 的 `visWidth` 规则移植在 `render.rs` 中）。
- HTTP：`ureq` 按平台选 TLS 后端——Windows 用 `native-tls`（系统 schannel）；非 Windows（Linux / Termux）用 `rustls + ring`（纯 Rust 加密后端，不依赖 OpenSSL 头文件/库，`remote.rs::rustls_provider` 显式装 ring provider，避免 aws-lc 的 C 工具链）。ureq 3 的默认 provider 是 Rustls，必须在 `Agent` 配置里显式设 provider，否则 https 会 panic（`remote.rs::agent_config`）；`examples/remote_play_e2e` 复用同一个 `agent_config()`。
- 文件监视：轮询（未用 notify）。
- 测试跨平台：路径相关 fixture 用 `MAIN_SEPARATOR`；golden 逐行比较前把 `\` 归一为 `/`（golden 文本由 Windows Node 生成，`dir` 用 `X:/m` 让两端 basename 都是 `m`）。

## 待办

- Linux 原生构建已在 WSL Ubuntu 24.04 实测通过（rustup 1.99 + build-essential + mpv 0.37；现已不再需要 libssl-dev）：`cargo build --release`、`cargo test` 99/0（同步最新源码后 WSL 复跑全量通过；Windows 专属 Job 回归测试不计）、`--selftest`（221 首真实库，含 mpv 播放/拖动/倍速/暂停载入/文件监视）全过、`--rendertest` 0 超宽、`--help`/`--show-config` 正常。验证方式：在 WSL 里卸掉 `libssl-dev` 后 `cargo clean && cargo build --release` 通过，`remote_e2e` / `remote_play_e2e`（含 `/media` Range 与 mpv 播放/seek/暂停/恢复）也通过。
- Android 交叉构建（2026-12-20，Windows + NDK r27c，API 24）：`cargo check --target aarch64-linux-android`、`cargo build --release --target aarch64-linux-android` 通过，产物 `rust/target/aarch64-linux-android/release/tp` 为 ELF64 AArch64 PIE（6,187,408 B，仅依赖 `libdl.so`/`libc.so`）；`cargo test --no-run --target aarch64-linux-android` 可编出全部测试二进制（只编译，未在 Android 上运行）。一键脚本：`powershell -ExecutionPolicy Bypass -File rust\scripts\build-android.ps1 -Ndk <NDK目录>`（可加 `-Check` 只 check；NDK r27c 下载 781 MB，解压在 `D:\chengxu\android-ndk\android-ndk-r27c`）。注意脚本/NDK 路径按 Windows x86_64 写死；NDK r27c 需要 API 24 工具链（`aarch64-linux-android24-clang.cmd`）。
- 无真机时的 Android 用户态模拟验证（2026-12-20，WSL Ubuntu 24.04）：`apt install qemu-user-static`，用 Android API 24 arm64 default 系统镜像（`dl.google.com/android/repository/sys-img/android/arm64-v8a-24_r09.zip`，约 305 MB；本地在 `D:\chengxu\android-sysimg\api24`，用 `debugfs` 从 `system.img` 抽出 `/bin`、`/lib64`、`/etc` 到 `rootfs/system/`）后 `qemu-aarch64-static -L <rootfs> rust/target/aarch64-linux-android/release/tp ...` 直接跑 Android NDK 产物（bionic linker 会警告 `unsupported flags DT_FLAGS_1=0x8000001`，无害）。验证结果：`--help` 输出与 Windows exe（去 CR 后）逐字节一致（2045 B，sha256 `fc79ff3a…c751`）；`--show-config` 输出 `{}` 与 Windows 一致；`--rendertest` 28 组尺寸（120/100/80/76/70/60/40 × 30/24/20/18）全部 rc=0 且 lyrics/list 两视图 0 超宽；PTY 下进入备用屏、`l` 切列表、`q` 退出码 0。**仅覆盖 bionic 用户态主流程（CLI 解析/渲染/终端控制），mpv/ffprobe 子进程、音频输出（aaudio/opensles）、IPC socket、Tailscale 远程与真实 Termux 环境仍未在 Android 上运行**（qemu 下没有 Android 音频服务与 aarch64 mpv；`--selftest` 因此未跑）。
- Termux 用户态模拟验证（2026-12-20，WSL Ubuntu 24.04，proot + qemu-aarch64-static + Termux bootstrap aarch64）：把 Termux 的 `$PREFIX` 解进 API 24 rootfs，`apt install mpv ffmpeg`（mpv 0.42.0、ffmpeg 9.1），用 Android NDK 产物完整跑通：`--selftest --ao null` 全过（扫描/元数据/歌词/mpv 播放/seek/暂停/倍速/暂停载入/文件监视，12.66–14.57 s）；`--rendertest` 28 组尺寸全 0 超宽；PTY 下 TUI 本地 1 首 → `r` 切远程库（221 首；分类 纯音乐 12 / 其他 9 / 日V 19 / 中V 138）→ Enter 远程播放（进度 00:03 / 03:01）→ `q` 退出码 0。当时尚未验证：真实手机 Termux 上的 aaudio/opensles 音频输出、Android netd DNS、真机 adb（其后已接入真机验证，见「Termux 真机验证」条）。
- Android 模拟器实跑验证（2026-12-20，Windows 11 + Android Studio Emulator 37.4.4，WHPX，AVD `tp24`，API 24 x86_64 default 镜像）：`rust/scripts/build-android.ps1 -Arch x86_64` 交叉构建 `x86_64-linux-android` 产物（6,785,528 B）；把 Termux 的 x86_64 包（`packages-cf.termux.dev` 的 `dists/stable/main/binary-x86_64/Packages`，138 个 .deb，含 mpv 0.42.0 / ffmpeg 9.1）解到模拟器 `/data/data/com.termux/files/usr` 后：`--selftest --ao null` 全过（本地 1 首 mp3；6.79–6.82 s）、`--rendertest` 28 组尺寸 0 超宽；PTY（`adb shell -tt`，140x40）TUI：本地 1 首 → `r` 切远程库 221 首（宿主 share-music，`http://10.0.2.2:8777`）→ Enter 远程播放成功（00:03/03:01）。限制：API 24 镜像里 Android 音频输出（aaudio/opensles/audiotrack/pulse）均不可用（需 root + `.asoundrc` 的 ALSA `hw:0,0` 才能出声，属模拟器专有，产品默认不变），功能验证用 `--ao null`。Windows 下 `adb.exe shell -tt` 的管道 stdin 有个假象：单个 `\r`（Enter）会挂起直到下一个字节到达才发出（CRT 文本模式 lookahead），测试脚本里 Enter 实际在下一键时送达；曾因此误判「q 无响应」。用 `TP_DEBUG_LOG` 打点确认 flush 后 `j` 与 `q` 同一毫秒到达、`q` 事件后 7 ms 内完成退出（rc 0）；WSL 原生对照（mock 服务端 8 s 延迟）载入期间按 q 0.01 s 退出。真实手机 Termux 的 aaudio/opensles 音频输出与 Android netd DNS 已另行接入真机验证（见「Termux 真机验证」条）。
- Android 模拟器音频 AO 验证（2026-12-20，Android 11 / API 30 x86_64 default 镜像，AVD `tp30`，3072 MB RAM + 4 核，WHPX；Termux x86_64 包同上）：mpv 默认 AO 列表在 API 30 镜像实测可用——`Trying audio driver 'aaudio' … AO: [aaudio] 44100Hz stereo 2ch float`，`--ao=opensles` 也能初始化（`AO: [opensles] 44100Hz stereo 2ch float`）；`--selftest` 不传 `--ao`（走默认 `aaudio,opensles,audiotrack,pulse`）全过（6.94 s）；PTY 140x40 TUI 本地 1 首 → `r` 远程库 221 首 → Enter 远程播放（03:01）→ `q` 退出码 0。说明模拟器能否测音频取决于 API 镜像的音频服务（API 30 起 aaudio/opensles 可用）；真机 aaudio/opensles 行为与 netd DNS 随后已接入真机验证（见「Termux 真机验证」条）。 Android 模拟器 netd DNS 实测（2026-12-20，API 30 `tp30`）：外部主机名 `10.0.2.2.nip.io` 经系统 DNS 解析到宿主 10.0.2.2，`tp --set-remote http://10.0.2.2.nip.io:8777 --remote-token <token>` 写入配置后，原生构建的 TUI 切远程库显示 221 首并远程播放（进度到 00:24 / 03:01、`q` 退出码 0）；说明 Termux 下域名解析路径在模拟器可用。真实手机 Tailscale MagicDNS 已另行接入真机验证（见「Termux 真机验证」条）。
- Termux 适配细节（已写进代码；proot 用户态模拟与真机均已跑通）：Android/Termux 下 mpv IPC socket 放 `$PREFIX/tmp`（`backend.rs::socket_dir`，TMPDIR 缺失时兜底）；默认音频输出 `--ao=aaudio,opensles,audiotrack,pulse`；IPC 重试 90 次（其它平台 50 次）。
- Termux 内原生构建验证（2026-12-20，Android 11 / API 30 x86_64 模拟器 `tp30`（WHPX，5 GB RAM）的 Termux 用户态）：装好 Termux 的 `rust 1.100.1` / `cargo 1.100.1` / `clang 21.1.8` / `mpv 0.42.0` / `ffmpeg 9.1` 后，`cargo vendor` 离线依赖 + `sh scripts/termux-build.sh --offline`（即 `cargo build --release -j 1`）**2m19s 构建通过**，产物 `target/release/tp` 6,783,088 B（ELF64 x86_64 Android 24）；`--selftest`（默认 AO 列表）6.71–6.75 s、`--ao null` 6.85 s 全过，`--rendertest` 28 组 0 超宽，`--show-config` = `{}`。踩坑：ring 的 cc-rs 找 `<target>-clang`（Termux 只有 `clang`）→ 设 `CC_x86_64_linux_android`；cc-rs 传 `--target=x86_64-linux-android` 无 API 级别 → Termux bionic 报 `Unversioned target triples are not supported!`，包装脚本改用 `--target=$(clang -dumpmachine)`（`x86_64-unknown-linux-android24`）；`AR=llvm-ar`；`-j 1`（3 GB RAM 时并行构建 rustc 被 OOM kill，5 GB 下 `-j 1` 成功）。`scripts/termux-build.sh` 已封装这些（POSIX sh）。
- Termux 真机验证（2026-12-20，Android 15 / API 35，Redmi 2311DRK48C，arm64-v8a，Termux 自带 mpv 0.42.0 / ffmpeg 9.1 / rustc 1.100.0 / cargo 1.100.0 / clang 21.1.8）：NDK 交叉构建的 aarch64 `tp`（b7e8808 代码，6,187,392 B）拷到 `$HOME/tp` 后，`--selftest`（默认 Android AO 列表）7.11 s 全过、`--ao null` 6.81 s 全过（本地 1 首 mp3：扫描/元数据/歌词/mpv 播放/seek/暂停/倍速/暂停载入/文件监视）。TUI 实跑：本地库 1 首 → 空格播放 `00:03/03:17`；默认 AO 下 mpv 日志 `AO: [opensles] 44100Hz stereo 2ch float`（`--ao=aaudio` 也能 `AO: [aaudio]` 初始化），logcat AudioTrack `[audioTrackData][fine] … mMaxAmplitude 32565`（有非零音频数据、非静音）→ `r` 切远程库 221 首 → Enter 播放《独角》`00:05/03:01` → `n` 切《风屿》`00:03/04:06` → 空格暂停 `00:09` 停住 → `e` 均衡器面板正常渲染 → `e` 关闭 → `q` 退出回 shell 且无残留 tp/mpv 进程。远程走真实 tailnet：手机 Tailscale Android 登录同一 tailnet 并连接后（该机原本 Clash Meta 占用 VPN 槽位，star 解析为 fake-IP 198.18.0.4、https 不通；断开 Clash VPN → Tailscale 点 Connect → Connected），Termux 里 `curl https://star.tail055963.ts.net:8443/api/info?t=…` 返回 200（MagicDNS → 100.79.107.83），`tp` 的 `remoteBase=https://star.tail055963.ts.net:8443`、`remoteBitrate=96` 实跑通过。真机上 Termux 默认软键盘隐藏时 `input text` 偶尔不达，改用 `input keyevent` 发字母键；窄终端（约 40 列）下底部快捷键提示条按宽度截断。此外在真机 Termux 内（自带 rustc 1.100.0 / cargo 1.100.0 / clang 21.1.8，离线 vendor）运行 `sh scripts/termux-build.sh --offline` **4m08s 原生构建通过**（产物 `target/release/tp` 6,159,048 B），原生构建版默认 AO 下 `--selftest` 6.94 s 全过、`--rendertest` 28 组 0 超宽。
- Android 打包：`powershell -ExecutionPolicy Bypass -File rust\scripts\pack-android.ps1`（`-Build -Ndk <NDK>` 先构建）→ `dist\term-player-android-arm64-<日期>.zip`，内含 `tp`、`README.md`、`LICENSE`、`README-termux.txt`（含 Termux 安装步骤；配置存在 `tp` 同目录或 `TP_CONFIG_DIR`）。
- 断言对照表里标注 ⬜/🟡 的剩余自动化（`rust/tests/PARITY.md`）。
- ✅ 2026-12-22 已把 `tp` 命令切换到 Rust 版（`rust\target\release\tp.exe`；`tp-node` / `install-tp-node.cmd` 回退 Node 版，Node 版保留一个版本周期）。
- 远程联调示例：`$env:TP_REMOTE_BASE=...; $env:TP_REMOTE_TOKEN=...; cargo run --example remote_e2e`。
- 远程播放联调示例：`$env:TP_REMOTE_BASE=...; $env:TP_REMOTE_TOKEN=...; $env:TP_AO='null'; cargo run --example remote_play_e2e`（直接校验 `/media` Range/内容类型/ID3 并驱动 mpv 播放/seek/暂停/恢复；`TP_REMOTE_SONG` 可按歌名挑歌，`TP_REMOTE_BITRATE` 默认 96）。
