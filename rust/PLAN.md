# term-player Rust 重写整体计划

> 状态：**2026-12-23 Node 版已清理 → 仓库为 Rust 单版本**（`player.js` / `lib/` / `test/` / `tp-node`、`tp-rs` 别名与回退脚本全部移除；`install-tp.cmd` 只绑 `rust\target\release\tp.exe`；`cargo test` 102/0，WSL 101/0；根 README 重写为 Rust 单版本 + 3 张新截图）。M0–M3 已实现并通过验证；M4 硬化/性能/文档已完成（含真实 TUI 首帧对比），Linux（WSL）原生构建与自检已通过，Android 模拟器（API 24 `tp24` / API 30 `tp30`）的 Termux 用户态交叉构建产物与原生构建均已验证，**Termux 真机（Redmi 2311DRK48C，Android 15 arm64-v8a）已验证**（默认 AO selftest、本地 TUI 播放、Tailscale 真 tailnet 远程切库/播放/切歌/暂停/均衡器/退出），切换 `tp` 已于 2026-12-22 完成（`tp` → Rust，`tp-node` / `install-tp-node.cmd` 回退 Node）；Android 模拟器 netd DNS 主机名远程访问已验证；2026-12-22 修复远程慢载入（30 s 超时自动重试最多 3 次 + 「正在载入…已等 Ns」提示）与 share-music 流槽泄漏（`streams` 不再卡在 4）；修复关闭终端后 mpv 孤儿（Windows Job Object `KILL_ON_JOB_CLOSE`：关窗 / 强杀 `tp` 时内核一并终止 mpv；新增 Windows 专属回归测试）。
> 分支：`rust-port`（从 `main` 的 `f3632ab` 切出），代码放 `rust/`；Node 版在重写期间原样保留作对照/回退，2026-12-23 清理（旧版见 git 历史的重写前提交 `f3632ab` 及更早；2026-12-23 已将 `rust-port` 合并进 `main` 并推送）。

## 1. 已确认的决策

| 项目 | 决定 |
|---|---|
| 范围 | 先只重写 `term-player` 播放器；`share-music` 服务端保持 Node，HTTP 接口不动 |
| 代码位置 | 同一仓库，新增 `rust/` 子目录 + 开发分支；Node 版清理前保留作对照/回退（2026-12-23 已移除，仅 git 历史保留） |
| 平台节奏 | Windows 先跑通，之后补 Termux / Linux |
| 验收标准 | 功能对齐 + 尽量逐帧对齐现有布局（现有 `--rendertest` 矩阵和帧输出做基准） |
| 切换方式 | ✅ 2026-12-22 切换 `tp` → Rust 版；2026-12-23 清理 Node 版：`install-tp.cmd` 只绑 `rust\target\release\tp.exe`（没有 Rust 构建就报错，不再回退 Node），并删除旧 `tp-node.cmd` / `tp-rs.cmd`；旧版见 git 历史（`f3632ab` 及更早） |

已定默认（有异议随时说）：

- 二进制名 `tp`（Windows 产出 `tp.exe`，替换现在 `~/.local/bin/tp.cmd` 的位置）；
- 与 Node 版**共用** `config.json` 和 `meta-cache.json`（字段和格式保持兼容，这样切换/回退设置不丢）；
- 新分支名 `rust-port`。

## 2. 现状基线（main @ f3632ab）

- Node 版：3841 行（`player.js` 1309 + `lib/` 2532），测试 1626 行 / 438 个断言（2026-12-20 新增 7 条一次性配置写入用例后）。
- 播放后端只支持 mpv：Windows 命名管道 / Termux Unix socket，JSON IPC；`ffprobe` 探测本地元数据。
- 远程库：`lib/remote.js` 递归拉 `/api/list`，媒体交给 mpv 直接拉 `/media?...&mp3=1&t=...`（可带 `&br=` 码率）。
- 配置 `config.json` 键：`musicDir`、`ao`、`volume`、`volumeMax`、`speed`、`playMode`、`viewMode`、`dirFilter`、`last`、`lyricsDirs`、`remoteBase`、`remoteToken`、`remoteBitrate`、`eqOn`、`eqGains`、`eqPreamp`、`eqBass`、`eqTreble`、`eqLimit` 等。
- 工具链：本机 `rustc` / `cargo` 1.99 已装。

## 3. 技术选型

| 用途 | 选型 | 对应 Node 模块 |
|---|---|---|
| TUI 绘制/输入 | `ratatui` + `crossterm`（自定义 widget 保留三列布局）；`unicode-width` 算 CJK 宽度 | `lib/render.js`、`lib/ui.js`、`player.js` 输入分支 |
| 配置 | `serde_json`，原子写（tmp + rename）、损坏保护、10 秒节流、`pathKey` 大小写无关 | `lib/config.js`、`lib/paths.js` |
| 本地库 | `std::fs` 递归扫描 + 多级分类统计 | `lib/library.js`、`player.js` `rebuildDirs` |
| 歌词 | `regex` 解析 LRC、头部噪音剥离、匹配/索引/热重载 | `lib/lyrics.js` |
| 远程库 | `ureq`（rustls）同步 GET `/api/list`、`/api/lyrics`，15 秒超时 | `lib/remote.js` |
| 播放后端 | 调 `mpv --input-ipc-server=...`；Windows 命名管道 `\\.\pipe\...`，Unix `UnixStream`；独立读写线程 + 超时 | `lib/backend-mpv.js` |
| 元数据 | 继续调 `ffprobe`（JSON 输出），3 次失败标记、mtime+size 增量缓存 | `lib/probe.js` |
| 均衡器 | 10 段 + 前置/低音/高音/限幅，拼成 mpv `af` 字符串 | `lib/eq.js` |
| 命令行 | `clap` | `player.js` 的参数解析 |
| 文件变化 | `notify`（Termux 不可用时退回定时轮询） | `watchDirs` / rescan |
| 自检 | `--selftest` / `--rendertest` 对照移植 | `lib/selftest.js` |

## 4. 模块划分

```
rust/
  Cargo.toml               # 单 crate：lib + bin（bin 名 tp）
  PLAN.md
  src/
    main.rs                # 参数解析 + 模式分发（TUI / rendertest / selftest / show-config ...）
    app.rs                 # 状态机、按键处理、播放模式、EQ 面板、定时器
    config.rs              # config.json 读写/续播/保护
    paths.rs               # pathKey、路径规范化
    library.rs             # 扫描、音频后缀、多级分类树
    lyrics.rs              # LRC 解析、头部剥离、匹配、索引、热更新
    remote.rs              # /api/list、/api/lyrics、媒体 URL/码率
    probe.rs               # ffprobe + 元数据缓存
    eq.rs                  # 均衡器
    format.rs              # 时间/大小格式化
    ui/
      mod.rs
      render.rs            # 三列布局、树、歌曲列表、歌词、EQ 面板、帮助栏
      width.rs             # 可见宽度、截断、内边距（ANSI 不计宽）
      input.rs             # 键位解析（方向键转义、Windows 按键）
    backend/
      mod.rs               # Backend trait
      mpv.rs               # mpv 启动、IPC、事件、加载超时、退出清理
    selftest.rs
  tests/                   # 单元/快照/集成
    golden/                # 从 Node 版抓的帧基线
```

## 5. 里程碑

### M0 脚手架 + 兼容层（0.5–1 天）

- 建 cargo 工程、bin 名 `tp`、模块骨架；`cargo fmt` / `clippy` 可用。
- 参数解析（帮助、`--show-config`、`--set-dir`、`--set-remote` 等）与 `config.json` 读写兼容：原子写、损坏保护、`last` 续播规则、`pathKey`。
- 验收：读取现有 `config.json` 不丢字段；`--show-config` 与 Node 版输出一致；`cargo test` 通过。

### M1 本地播放 MVP（2–3 天）

- 扫描本地库、多级分类树、三列布局（左树 / 中歌曲 / 右歌词区）、搜索、切歌；路由与滚动。
- mpv IPC：启动/退出清理、播放/暂停/seek/音量/倍速、加载超时（本地 4 s / 远程 30 s）、断线处理。
- 验收：用 Rust 版完整试听一遍本地库；现有 `--rendertest` 宽度矩阵 0 超宽；关键尺寸帧与 Node 版一致。

### M2 功能对齐（3–5 天）

- 歌词：LRC 解析、头部噪音剥离、匹配规则、滚动高亮、热重载、增量索引。
- 播放模式（顺序/循环/随机）、断点续播、音量上限（默认 200，最高 600）。
- 10 段均衡器面板（前置/低音/高音/限幅）、实时生效、配置持久化。
- 元数据探测与缓存、目录变化自动刷新、自检 `--selftest`、歌词/分类/提示栏的边界与宽度规则。
- 验收：现有 438 个断言的行为逐条对应（表格记录在 `rust/tests/PARITY.md`，能测的都自动化）；真实 mpv 集成测试通过。

### M3 远程库 + 移动端（2–3 天）

- 远程列表/歌词拉取、token、`--remote-bitrate`、`/media?...&mp3=1&br=...`、`r` 切换本地/远程、`--set-remote` 保留码率。
- Termux：Unix socket、`--ao=aaudio`、Android 构建（机上 cargo 或交叉编译）；Linux 桌面同理可用。
- 验收：连接现有 share-music，远程播放/拖动/搜索/歌词正常；手机端能启动并播放。

### M4 硬化、打包与切换（2–3 天）

- 终端边界：窗口缩放、Ctrl+C、异常退出恢复终端（panic hook）、非 TTY 行为、PowerShell 5.1/Windows Terminal 实测。自动化：`rust/scripts/test-terminal.py`（pywinpty ConPTY：非 TTY / Ctrl+C / resize 三项，3/3 通过）。
- 性能对比：冷启动到首帧、常驻内存、CPU；目标首帧 < 100 ms（Node 实测约 140 ms）、RSS < 20 MB（Node 约 70 MB）。
- 打包：`cargo build --release` 单 exe；Node 回退（`tp-node` / `install-tp-node.cmd`）随 Node 版于 2026-12-23 一并移除；更新 README 与交接文档。
- 验收：连续使用 3 天无回归 → 切换 `tp` 到 Rust；Node 版保留一个版本周期。**2026-12-22 经用户拍板切换。**

粗估总量 **约 10–15 个工作日**（按里程碑推进，每个里程碑做完停下来实机确认）。

## 6. 测试与验收方式

- **行为对照**：把现有 `test/run-tests.js` 的 438 个断言分成清单，逐条移植为 Rust 单测/集成测试；暂时无法自动化的标注原因。
- **帧快照**：从 Node 版抓关键画面（树/列表/歌词/搜索/EQ 面板，宽 100/80/76/60/40 × 多种行数，含 200×30 宽屏）存 `tests/golden/`；Rust 渲染去 ANSI 后逐行比对，差异视为回归（有意改进单独记录）。
- **矩阵**：`--rendertest` 复刻，所有组合要求 0 超宽。
- **真实集成**：本机 mpv 播放本地 flac/mp3、IPC 命令、退出清理；远程库连本机 share-music（现有服务端不动）。
- **性能基准**：脚本记录 Node/Rust 各自的冷启动到首帧、RSS、CPU。

## 7. 风险与对策

| 风险 | 对策 |
|---|---|
| Windows 命名管道 / Unix socket 行为差异 | 封装在 `backend/mpv.rs`，抽象成同一接口；Windows 先做，Termux 后补；失败带诊断信息 |
| 终端原始模式、退出恢复、旧控制台兼容 | crossterm + panic hook 恢复终端；PowerShell 5.1、Windows Terminal、重定向场景都测 |
| 中文宽字符/emoji/ANSI 宽度对不齐 | 统一 `visible_width` 模块；用 Node 版规则 + 快照帧双重校验 |
| 双版本共用配置/缓存互相影响 | 配置字段兼容读写；缓存只在格式确认兼容后共用，否则 Rust 用独立缓存文件 |
| 远程网络延迟/超时 | 复用已验证的超时/缓存参数；不阻塞界面线程 |
| 范围蔓延 | 只对齐 Node 版已有功能；新需求先记 backlog，不进本期 |
| Termux 构建链 | 先保证能交叉编译或手机上 `cargo build`；不可行则 Termux 暂留 Node 版并在文档注明 |

## 8. 不在本期范围

- `share-music` 服务端（鉴权/Range/转码缓存）保持 Node，不改接口；
- 新增功能（波形、封面图、网页端等）不主动加；
- GUI/非终端形态。

## 9. 开工顺序

1. M0：`rust/` 下建 cargo 工程 + 骨架 + 配置兼容层；
2. 抓 Node 版基准帧；
3. M1：本地扫描 + TUI 三列布局 + mpv IPC；
4. 之后按里程碑推进，每个里程碑结束做成一次实机验证给你。

## 10. 实现进展（2026-12-20）

- 已建 `rust/` crate（lib `tp` + bin `tp`），模块：app / backend / config / eq / format / library / lyrics / paths / probe / remote / render / selftest / state / toolsearch / ui。
- 实际选型与上表的差异：参数手写解析（保帮助/报错一致）、ANSI 渲染沿用 Node 算法（未用 ratatui）、`ureq` 按平台选 TLS 后端：Windows native-tls（schannel），非 Windows rustls + ring（不依赖 OpenSSL 头文件）、文件监视用轮询（未用 notify）。详见 `rust/README.md`。
- 验证：`cargo test` 100/0（61 lib + 18 `app_behaviour` + 11 `args_and_keys` + 3 `remote_http` + 2 `remote_app` + 4 `oneshot_config` + 1 golden 27 帧；其中 `job_object_kills_child_when_handle_closes` 仅 Windows，Linux/WSL 为 99/0）；`cargo clippy --all-targets` 0 警告；`cargo fmt` 通过；`--rendertest` 28 组（120/100/80/76/70/60/40 × 30/24/20/18）0 超宽；`--selftest` 全过（6.82 s）；`--help`、`--show-config` 与 Node 逐字节一致；Node 测试仍 438/0。
- 2026-12-20 补测：远程 HTTPS 实联（`examples/remote_e2e.rs`）初跑暴露 ureq 3 默认 Rustls 未开特性会 panic，已改为显式 NativeTls 并加回归单测；真实 share-music 扫描 221 首约 190–230 ms，歌词抽样命中，新增 `tests/remote_http.rs` 本地 HTTP stub 覆盖 /api/list 递归、401、/api/lyrics 200/404/500。
- 测试：`rust/tests/golden/` 27 帧 golden（`tests/golden_frames.rs`）与 Node 逐行全等；`rust/tests/app_behaviour.rs` 18 项行为集成（第 6 轮补：`App.load_stub` 测试桩接住 `play_song` 的载入线程，慢 40ms/快 5ms 两个并发载入，旧载入晚到不改 playing/后端 file/loading、不报错，`follow=false` 不移动光标；第 5 轮补：按键行为、播放模式表/循环/next_index 方向、`]`/`[` 多级分类与空父分类；第 3 轮补：刷新后光标跟歌/不误停远程歌、切库后分类树与「♪ 远程库」标题、歌词索引延迟建/增量复用与删除/空结果负缓存、洗牌 40 次合法性与提示条）；断言对照表 `rust/tests/PARITY.md`（34 块，标出 🟡/⬜ 待补）。
- 实测：Windows Terminal + pwsh 7 真实 TUI 交互、退出恢复正常；PowerShell 5.1 不再要求。
- Linux（WSL Ubuntu 24.04，2026-12-20）：原生 `cargo build --release` 通过（rustup 1.99、build-essential、mpv 0.37；TLS 改 rustls+ring 后在 WSL 卸掉 libssl-dev 仍通过）；`cargo test` 99/0（同步最新测试后复跑；修掉测试夹具里硬编码的 Windows 路径分隔符，golden 比较前把 `\` 归一为 `/`，`dir` 改 `X:/m`）；`--selftest` 在真实曲库（221 首、209 个歌词索引）全过，约 8.5–8.8 s；`--rendertest` 0 超宽；`--help`/`--show-config` 正常。测试副本在 WSL `~/tp-rust`。
- 性能（`rust/scripts/bench.ps1`，219 首，5 次中位）：`--help` Node 61.8 ms / Rust 30.1 ms；`--rendertest 100x30` 136.1 / 75.3 ms；峰值 RSS Node ~72 MB / Rust ~11 MB。
- 真实 TUI 首帧（`rust/scripts/bench-firstframe.py`，Windows ConPTY 伪终端 140x40，`D:\glx\Music` 221 首，需要 `pip install pywinpty`）：计时从 spawn 到收到含 `♪` 的帧头。暖 meta-cache（预热 1 次后交替 5 次中位）：Node 83.0 ms / Rust 22.1 ms（setup 首字节 ~6 ms；进备用屏 Node ~78.9 / Rust ~19.9 ms）；清空 meta-cache 后首次各 1 次：Node 104.0 ms / Rust 137.8 ms。暖缓存下达到 <100 ms 目标；无缓存首启因 Rust 同步探测可见行显示真实时长而比 Node 慢，已在 README 记录。
- Windows 命名管道坑：同步管道上的阻塞读会锁住写（需 PeekNamedPipe 轮询读 + 类型化 JSON 命令）；细节写在 `backend.rs` 注释与经验记录里。
- 远程播放实测（2026-12-20，`examples/remote_play_e2e.rs`）：对真实 share-music 直接校验 `/media` 字节流（Range 206、`audio/mpeg`、ID3 头、2048 字节）并驱动真实 mpv 播放转码流：载入 187–208 ms，播放 2.5 s 位置 2.50 s、时长 183.5 s，seek 30 s→31.2 s，暂停 0.8 s 漂移 0.000 s，恢复 32.01 s；结论 OK。WSL Ubuntu 24.04 + mpv 0.37 下同样跑通（扫描 467 ms、载入 267 ms、seek/暂停/恢复均 OK）。PARITY 中 `/media` 字节流已由该示例覆盖。
- 试用与打包：仓库根 `install-tp-rs.cmd` 写 `%USERPROFILE%\.local\bin\tp-rs.cmd` 指向 `rust\target\release\tp.exe`（2026-12-22 已切换：`tp` 默认 → Rust，`tp-node` 回退 Node；旧 `install-tp-rs.cmd` 仍只写 `tp-rs.cmd`）；`rust\scripts\pack-release.ps1` 产出 `dist\term-player-rs-<日期>[-nodocs].zip`（`-NoDocs` 仅 exe+README/LICENSE，`-Build` 先 cargo build）。
- `--rendertest` 真实曲库（221 首）Node/Rust 逐尺寸对照：输出行数与总宽一致、0 超宽；差异仅进度条脉冲（时间相关）与未缓存行时长（Node 只同步 `await` lookahead、其余靠后台 kickMeta 竞态常显 `--:--`；Rust 同步泵干队列显示真实时长）。诊断命令不作逐字节对齐，交互渲染由 golden 27 帧保证；已在 `README.md`/`PARITY.md` 记录为有意差异。
- Android 交叉构建（2026-12-20，Windows + NDK r27c，API 24）：`cargo check --target aarch64-linux-android`、`cargo build --release --target aarch64-linux-android` 通过，产物 `rust/target/aarch64-linux-android/release/tp` 为 ELF64 AArch64 PIE（6,187,408 B，NEEDED 只有 `libdl.so`/`libc.so`）；`cargo test --no-run --target aarch64-linux-android` 编出全部测试二进制；脚本 `rust/scripts/build-android.ps1`。Android 打包：`rust/scripts/pack-android.ps1` → `dist/term-player-android-arm64-<日期>.zip`（`tp` + README/LICENSE/README-termux.txt）。仅交叉编译通过，未在 Android 设备运行（`adb devices` 无设备）。
- 无真机 Android 用户态模拟验证（2026-12-20，WSL + qemu-user-static + Android API 24 arm64 bionic rootfs）：`--help` 与 Windows 去 CR 后逐字节一致、`--show-config` 一致、`--rendertest` 28 组 0 超宽、PTY 下 TUI 进备用屏/`l` 切列表/`q` 退出 0。仅覆盖 bionic 用户态渲染与终端控制；mpv/ffprobe 子进程、音频输出、IPC socket、Tailscale 远程、真实 Termux 环境仍未验证（无 aarch64 mpv/音频服务，`--selftest` 未跑）。
- Termux 用户态模拟验证（2026-12-20，WSL + proot + qemu-aarch64-static + Termux bootstrap aarch64）：在 API 24 rootfs 的 `$PREFIX` 里 `apt install mpv ffmpeg`（mpv 0.42.0、ffmpeg 9.1；bootstrap 的 DNS：`$PREFIX/etc/resolv.conf`=WSL DNS 192.168.144.1，hosts 精简为 localhost + star 一行后 bionic 能解析 100.79.107.83）后，Android NDK 产物 `tp`（6,187,408 B）`--selftest --ao null` 全过（12.66–14.57 s：扫描/元数据/歌词/mpv 播放/seek/暂停/倍速/暂停载入/文件监视）；`--rendertest` 28 组尺寸 0 超宽；PTY TUI：本地 1 首 → `r` 切远程库 221 首（纯音乐 12 / 其他 9 / 日V 19 / 中V 138）→ Enter 远程播放 00:03/03:01 → `q` 退出 0。仅 `--ao null`；真实 Termux 的 aaudio/opensles 音频输出、netd DNS 与真机待验证。
- Android 模拟器实跑验证（2026-12-20，Android Studio Emulator 37.4.4 + WHPX，AVD `tp24`，API 24 x86_64 default 镜像）：`build-android.ps1 -Arch x86_64` 交叉构建 `x86_64-linux-android` 产物（6,785,528 B）；模拟器内 Termux x86_64 .deb（138 个：mpv 0.42.0 / ffmpeg 9.1）解包到 `/data/data/com.termux/files/usr` 后：`--selftest --ao null` 全过（1 首本地 mp3，6.79–6.82 s）、`--rendertest` 28 组尺寸 0 超宽；PTY 140x40 TUI：本地 1 首 → `r` 切远程库 221 首（`http://10.0.2.2:8777`）→ Enter 远程播放 00:03/03:01 成功、`q` 退出码 0。限制：API 24 镜像里 Android 音频输出（aaudio/opensles/audiotrack/pulse）均不可用（ALSA 需 root + `.asoundrc` 的 `hw:0,0`，属模拟器专有、不进产品），用 `--ao null`。Windows `adb.exe shell -tt` 管道 stdin 有假象：单个 `\r` 会挂到下一字节才发出（CRT 文本模式 lookahead），曾因此误判「q 无响应」；`TP_DEBUG_LOG` 打点确认 flush 后 `q` 事件 7 ms 内完成退出，WSL 原生对照载入期间按 q 0.01 s 退出。
- Android 模拟器音频 AO 验证（2026-12-20，Android 11 / API 30 x86_64 default 镜像，AVD `tp30`，3072 MB + 4 核，WHPX）：默认 AO 列表实跑可用——`AO: [aaudio] 44100Hz stereo 2ch float`，`--ao=opensles` 也能初始化（`AO: [opensles] 44100Hz stereo 2ch float`）；`--selftest` 不传 `--ao`（走默认 `aaudio,opensles,audiotrack,pulse`）全过（6.94 s）；PTY 140x40 TUI：本地 1 首 → `r` 远程库 221 首 → Enter 远程播放（03:01）→ `q` 退出码 0。（真机 Termux 的音频输出与 netd DNS 随后已另行验证，见下一条。）
- Android 模拟器 netd DNS 实测（2026-12-20 API 30 `tp30`）：外部主机名 `10.0.2.2.nip.io` 经系统 DNS 解析到宿主 10.0.2.2，原生构建 `tp --set-remote http://10.0.2.2.nip.io:8777 --remote-token <token>` 后 TUI 远程库 221 首、播放到 00:24/03:01、`q` 退出 0；真实手机 Tailscale MagicDNS 随后已验证（见下条）。
- Termux 真机验证（2026-12-20，Redmi 2311DRK48C，Android 15 / API 35，arm64-v8a；Termux 自带 mpv 0.42.0 / ffmpeg 9.1 / rustc 1.100.0 / cargo 1.100.0 / clang 21.1.8）：交叉构建 aarch64 `tp`（b7e8808 代码，6,187,392 B）拷到 `$HOME/tp`：`--selftest` 默认 AO 7.11 s 全过、`--ao null` 6.81 s 全过；TUI 本地库 1 首 → 空格播放 `00:03/03:17`（默认 AO 实际用 `opensles`，`--ao=aaudio` 也可初始化；logcat AudioTrack `[fine]` `mMaxAmplitude 32565` 有非零音频数据）→ `r` 切远程库 221 首 → Enter 播放《独角》`00:05/03:01` → `n` 切《风屿》`00:03/04:06` → 空格暂停 `00:09` → `e` 均衡器面板正常 → `e` 关闭 → `q` 退出回 shell 且无残留 tp/mpv 进程。远程走真实 tailnet：手机 Tailscale Android 登录同 tailnet 并 Connected 后 MagicDNS 解析 `star.tail055963.ts.net` → 100.79.107.83，`curl https://star.tail055963.ts.net:8443/api/info?t=…` 返回 200；`tp` 配 `remoteBase=https://star.tail055963.ts.net:8443`、`remoteBitrate=96` 实跑通过。注意该机原本 Clash Meta 占用 VPN 槽位（star 被解析为 fake-IP 198.18.0.4，https 不通），断开 Clash VPN 并在 Tailscale app 点 Connect 后才通；Termux 默认软键盘隐藏时 `input text` 偶尔不达，改用 `input keyevent`。真机 Termux 内离线原生构建：`sh scripts/termux-build.sh --offline`（rustc 1.100.0 / cargo 1.100.0 / clang 21.1.8）4m08s 通过，产物 6,159,048 B，默认 AO 下 `--selftest` 6.94 s 全过、`--rendertest` 28 组 0 超宽。窄终端（约 40 列）底部快捷键提示条按宽度截断。
- 远程慢载入与流槽泄漏修复（2026-12-22）：share-music `server.mjs` 在客户端等转码期间断开后不再 writeHead/登记流，trackStream/看门狗清理 destroyed/writableEnded 记录（修前手机连按 n 跳冷歌 streams 卡 4 → 429 / `mpv 无法打开该文件`，60 s 看门狗后才恢复；修后连按 n×10 streams 全程 0、转码缓存落盘、下一首正常播放）。Rust `backend::load` 远程 30 s 超时自动重发 `loadfile` 重试最多 3 次（偶发错误隔 300 ms 再试；本地仍单次），mock 探针：首次拖 12 s → 10 s 超时后新连接 10.65 s 成功；三次全拖 → 30.17 s 报 `mpv 载入超时`。`app.rs` 新增 `load_started_ms/load_note_at`、`update_load_note`：载入超 3 s 后顶栏每秒「正在载入…已等 Ns」，成功清提示，载入期间保持渲染；新增 `app_behaviour::slow_load_shows_elapsed_note_and_clears_on_success`（当时 99/0；现加 Job 测试后 Windows 100/0、WSL 99/0）。真机 aarch64（6,189,472 B）实拍冷歌载入时 `正在载入…已等 3s` → 正常播放 00:03/03:35；`streams` 全程 0。
- 关闭终端后 mpv 孤儿修复（2026-12-22）：复现：新控制台起 `tp.exe` 后 `PostMessage(WM_CLOSE)` 关窗（等价点 ×）→ `tp.exe` 消失、`mpv.exe` 仍存活（父 pid 已死，管道 `term-player-<旧pid>-<ts>`）；根因：控制台关闭时系统直接终止 tp，不跑 `Drop`/`cleanup`，`CREATE_NO_WINDOW` 的 mpv 无父进程约束成孤儿。修复：`rust\src\backend.rs` 新增 `job` 模块（FFI `kernel32`）：`spawn_once` 启动 mpv 后立刻 `CreateJobObjectW` + `SetInformationJobObject(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)` + `AssignProcessToJobObject`，句柄存 `Shared.job` 随 tp 存活；`kill_child` 置 `s.job=None` 关句柄连作业一起清。验证：修复后新控制台关窗、真实 Windows Terminal 窗口关窗、`Stop-Process -Force` 强杀 tp 三种关法 `tp.exe` 与 `mpv.exe` 均 0 残留；`--selftest`（真实库 222 首）7.07 s 全过、config 哈希不变、无残留 mpv；`test-terminal.py` 3/3；`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 0 警告；`cargo test` 100/0（61 lib + 18 + 11 + 1 + 4 + 2 + 3；新增 Windows 专属测试 `backend::tests::job_object_kills_child_when_handle_closes`）；WSL 最新源码 99/0；Node 回退版关控制台 node+mpv 一并退出、无需改。
- tp 切换（2026-12-22，用户拍板上线）：`install-tp.cmd` 默认把 `tp` 指向 `rust\target\release\tp.exe` 并写 `tp-node`（Node 回退；Rust 构建不存在时 `tp` 自动退回 `node player.js`）；新增 `install-tp-node.cmd` 一键把 `tp` 改回 Node；`tp-rs` 保留为 Rust 别名（旧 `install-tp-rs.cmd` 只重绑 `tp-rs`）。**（上述 Node 回退入口已于 2026-12-23 清理移除）** 验收：`cargo build --release` 后 `tp.exe` 5,222,400 B（sha256 8F57C4CD…3C7D21）；`tp --help` / `--show-config` 与 Node 逐字节一致（2045 B / 563 B）；真实库 222 首 `--selftest` 7.08 s 全过、`--rendertest` 28 组 0 超宽、`scripts/test-terminal.py` 3/3；从桌面目录直接 `tp` 进 Rust TUI（约 50 ms 首帧）`q` 退出 0；`tp-node` 正常；`config.json` / `meta-cache.json` 沿用（真实启动只更新 `last` 播放进度）。
- ✅ 2026-12-22 已切换 `tp` 到 Rust（`install-tp.cmd` → `rust\target\release\tp.exe`；`tp-node` / `install-tp-node.cmd` 回退 Node 版，Node 版保留一个版本周期）。待办：一个版本周期后决定是否清理 Node 回退。→ ✅ 2026-12-23 已清理（见文末）。

- Node 版清理 + 收尾（2026-12-23，用户「先把node版的清理一下吧，然后整体检查测试一遍」）：`git rm` 删除 `player.js`、`lib/`（16 文件）、`test/`（4 文件）、`play.cmd`、根 `pack-release.ps1`、`install-tp-node.cmd`、`install-tp-rs.cmd`、`rust/tests/golden/gen-golden.js`、`rust/scripts/bench.ps1`、`rust/scripts/bench-firstframe.py`；`install-tp.cmd` 重写为 Rust-only（只写 `tp.cmd`，删除旧 `tp-node.cmd`/`tp-rs.cmd`；无构建报错退出 1）；`rust/src/config.rs::default_config_dir` 改为向上找 `rust/Cargo.toml` 仓库根（不再用 `player.js`+`lib` 作标记，新增单测 `repo_root_marker_is_rust_cargo_toml`），否则发行包会用错配置目录；`rust/src/app.rs` 的 `--help` / 首用提示 / `--set-dir` 成功提示 / 非 TTY 提示全部改成 `tp` 用法、不再提 `node player.js` / `play.cmd`；根 README 重写为 Rust 单版本（356 行，嵌入新截图 `screenshot-list/lyrics/eq.png`）；`rust/README.md` 重写为开发说明；`CONTRIBUTORS.md`、`rust/scripts/pack-release.ps1`、`pack-android.ps1`（改打包根 README、Android 真机说明）同步；`tests/golden_frames.rs` 注释更新。
- 元数据队列停泵修复（2026-12-23）：用户新截图里列表多行时长 `--:--`。根因 `kick_meta` 只在 `added>0` 时调 `pump_meta`，首轮泵 3 首后其余全部 pending → `added==0` 不再泵，队列永久卡住（即使 `meta-cache.json` 全命中）。修复：`kick_meta` 在 `added>0 || !meta_queue.is_empty()` 时都泵；`pump_meta` 每轮最多新起 3 个 ffprobe（`spawns` 增量计），缓存命中不限数量，最多循环 256 步。新增 `app_behaviour::meta_queue_keeps_pumping_after_first_batch_from_disk_cache`（缓存全命中一次补齐 12 首零 spawn；冷缓存 8 首分 3 轮泵完、失败 3 次标 `meta_fail`）。`cargo test` 102/0（62 lib + 19 app_behaviour + 11 args_and_keys + 1 golden + 4 oneshot_config + 2 remote_app + 3 remote_http；多出的一项 lib 为 `repo_root_marker_is_rust_cargo_toml`）；WSL 101/0；探针复测可见行 15–38 全部显示真实时长。
- `rust-port` 合并进 `main`（2026-12-23，用户指示）：快进合并并推送（`main` 与 `rust-port` 同指向收尾提交）；用户修复后的新截图替换 `docs/screenshot-list.png`（可见行时长全部正常），重打 2026-12-23 三种 zip；`share-music/friend-setup.ps1` 仍指向旧 Node 流程，按用户意思朋友那边后续自行处理。
- GitHub Release + friend-setup Rust 化（2026-12-23，R29）：新增 `rust/scripts/release.ps1`（校验工作区干净 & HEAD 已推 → `pack-release.ps1 -Build` → 资产改固定名 `term-player-rs-win-x64.zip` / 可选 `term-player-android-arm64.zip` + `SHA256SUMS.txt` → `gh release create <tag> --target HEAD --latest`；直连失败自动经本机代理重试）；已发布 `v2026.12.23`（tag 指向 `78dde7f`；Windows zip 10,307,169 B sha256 `cc1dbb6144851e82bccdfe72b5137e66fd6582eca9481e625235c3a8828b43cc`；Android zip 2,820,100 B sha256 `21edbb3aa16f35e98d785a4014bd5d7250d230c2be9b4d4b2e2f8ac93d3c4bdb`）。`share-music/friend-setup.ps1` 重写为 Rust 版（无 Node 步骤；1/3 mpv+ffprobe、2/3 Tailscale、3/3 从 `releases/latest/download/term-player-rs-win-x64.zip` 下载最新 release → 解压覆盖到目标目录并保留 config/meta → 写 `tp.cmd` → `tp.exe --set-remote` → 启动；支持 `-Zip` 离线包、`-ReleaseUrl`、`-Dir`；`-CheckOnly/-CleanOnly/-KeepOld/-Yes` 保留，旧副本判定改为 `tp.exe` 或旧 `player.js`+`lib\render.js`；ASCII、PS5.1 兼容，用 .NET SHA256 不用 Get-FileHash）。沙箱（临时 USERPROFILE）测试 6 项全过：新装 `-Zip`、旧 Node 目录升级（config 保留、tp-node/tp-rs 清理、tp.cmd 改指 tp.exe）、`-CheckOnly`、真实 `releases/latest` 下载（需代理，sha 与资产一致）、`-CleanOnly -Yes` 识别并删旧副本、带空格目标路径。
- `share-music/friend-setup.ps1` 单脚本双模式（2026-12-23，R29 补）：新增 `-LocalOnly`（跳过 Tailscale 与远程设置，仅装 mpv/ffmpeg + 从最新 Release 下载 `tp` + 写 `tp.cmd`；可选 `-MusicDir "<目录>"` 用 `tp --set-dir` 记住默认曲库）——只给本地播放的朋友用同一个脚本，不拆两版；默认（不带 `-LocalOnly`）仍是远程库流程。沙箱验证（临时 USERPROFILE + `-Zip`）：① 全新 `-LocalOnly`：输出 1/2、2/2，无 Tailscale，`tp.cmd` 指向目标 `tp.exe`，无 config；② `-LocalOnly -MusicDir "…\my music"`：`config.json` 的 `musicDir` 正确、无 `remoteBase`；③ `-CheckOnly -LocalOnly`：`Tailscale: skipped (-LocalOnly)`、`tp.exe -> True`、`tp.cmd points at`；④ 默认远程流程回归：2/3 Tailscale、`--set-remote` 写入 `remoteBase/token`；⑤ PTY 实测全新本地首启：无参数 `tp.exe` 先问「请输入音乐文件夹路径」→ 输入后「已记住默认目录」→ 显示 `♪ local music 1 首` 轮摆 → `q` 退出码 0，config 写入 `musicDir` 无 `remoteBase`。`share-music/README.md` 增「只要本地播放的朋友」小节与更新记录。
- 歌单功能（2026-12-30，方案 A + `.m3u8` 文件；**未提交**，用户要求先别急着提交）：新增 `rust/src/playlists.rs`（`<配置目录>/playlists/*.m3u8`；`#EXTM3U` + `#EXTINF:-1,显示名` + 位置；本地绝对路径、远程 `tp://remote/<百分号编码 rel_path>`；UTF-8/BOM/UTF-16LE 读取；相对路径、曲库根、唯一文件名兜底；缺失条目保留并计数；原子写）。`state.rs` 增 `playlists` / `playlist_panel` / `playlist_panel_mode`(Manage|AddSong) / `playlist_add_label` / `playlist_scope` / `playlist_prompt`(New|Rename|Import) / `playlist_confirm_delete`。`app.rs`：`b` 面板（↑↓ 选、Enter 播放、n 新建、r 改名、d 删除两段确认、i 导入 .m3u8、Esc/b 关闭）、`a` 加入歌单（AddSong 面板，n 可新建并加入）、歌单作用域（view 来自 `playlist_songs`，按 m3u8 顺序；`n/p`/自动切歌/随机/搜索沿用；`x` 移出写回；`Esc` 或 `r` 退作用域；`[`/`]` 在歌单里禁用并提示；rescan/remote 回来后重解析；远程条目缺失时自动触发远程库加载后再解析）。`render.rs`：歌单面板（标题 `歌单 N 个` / `＋ 添加到歌单`）、底部输入框（新歌单名 / 改名为 / .m3u8 路径）、歌单作用域第一行 `♪ 歌单  名 · N 首` 与平铺单列列表、空态提示、`help_items` 分场景（面板 / AddSong / 歌单作用域 / 有歌单时默认才提示 b、a，无歌单时与旧画面逐字节一致保证 golden 不变）。测试：`tests/playlists.rs` 5 项 + `playlists.rs` 单测 6 项；`cargo test` **115 passed / 0 failed**（69 lib + 20 app_behaviour + 11 args_and_keys + 1 golden + 4 oneshot_config + 5 playlists + 2 remote_app + 3 remote_http；WSL 114/0；后加歌单模式左栏，见下条），`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过。真实 PTY（pywinpty + pyte 还原屏幕，临时 `TP_CONFIG_DIR`，`--ao null`，224 首真实库）：`b` 空面板 → `n` 输入「通勤」→ 创建 → `a` 加入「八辈子」→ 下移两首加「白石溪」→ `b` 面板显示 `通勤 2 首` → Enter 进入歌单（`♪ 歌单 通勤 · 2 首` / `歌单 · 通勤 · 2 首`）→ `n` 切到白石溪播放 → `x` 移除（剩 1 首）→ `Esc` 回曲库 → `q` 退出码 0；m3u8 落盘内容正确。文档：README 新增「歌单（.m3u8 文件）」+ 按键表 + 功能/目录结构，rust/README、PARITY、交接同步；`.gitignore` 加 `playlists/`。未提交（用户「不用急着提交」）。
- 帮助条显示切换（2026-12-30 晚，仍未提交）：用户「看着底下的提示有点多了，是否可以选择用一个键来控制显示和关闭」→ `?` 切换底部按键提示条。`State.show_hints`（默认 true；`config.showHints` 持久化：`merge_config_into_opts` 读回、`play_state_record` 写入）；`handle_action_key("?")` → `toggle_hints()`（切换后顶部消息「已隐藏按键提示（按 ? 显示）」/「已显示按键提示」，并 `save_play_state(true)` 立即写盘）；`help_items` 末尾加 `? 提示`；`render_lines` 仅在 `state.show_hints` 或处于搜索输入/歌单输入提示/均衡器面板/歌单面板（`contextual_help`）时才画底部条，隐藏时末行为空。测试：`app_behaviour::question_mark_toggles_hints_and_persists`（? 切换、showHints=false/true 写盘并读回、旧配置缺省 true、搜索框里的 ? 不切换） + `render::tests::hints_can_be_hidden_but_contextual_help_stays`（可见/隐藏/各上下文仍显示/20–120 列不超宽）；**golden 200 列宽屏 `list__200x30`/`lyrics__200x30` 两帧末行加 `? 提示`**（其余 25 帧不变，`golden_frames.rs` 头注明）；`cargo test` 115/0，fmt/clippy 通过；`--selftest --ao null` 6.78s 全过、`--rendertest --ao null` 28 组 0 超宽；PTY（140×40、临时 config）`?` 隐藏（末行空 + 顶部消息 + config showHints=false）→ `?` 恢复（末行含 `空格 播/停` 与 `? 提示`，config true）→ 隐藏时歌单面板与搜索框仍显示上下文提示 → q 退出 0。文档同步（README 按键表/配置表/界面段、rust/README、PARITY、交接）。
- 歌单模式左栏 + 歌单操作提示（2026-12-30 晚，仍未提交）：用户「我看我们本来就有文件夹选择，是否可以在切成歌单时将原本文件夹的部分换成歌单，然后底部的操作也变成歌单操作的提示」。实现：`render.rs` 新增 `render_playlist_tree`（` 歌单 N 个` 标题 + 每个歌单 ` 名字 N 首`、`dir_chip` 高亮当前歌单；预算 `(rows-11).clamp(3,16)`，超出时窗口跟随当前项且标题显示 `当前/总数`）；`render_list` 不再把歌单模式强制单列，取消分类树为空的分支——左栏在三列/两列/堆叠里都改为歌单列表，中栏仍按 m3u8 顺序平铺、右栏歌词与退档宽度阈值不变；`help_items` 的歌单作用域返回专门一组歌单操作提示：`空格 播/停`、`m 模式`、`↑↓ 选曲`、`np 切歌`、`x 移出`、`[] 换歌单`、`Esc 回曲库`、`b 管理歌单`、`a 加入歌单`、`/ 搜索`、`? 提示`（新建/改名/删除/导入仍在 `b` 面板；`<> ←→ +- e l r q` 仍可用但不在该提示条里）；`app.rs::dir_step` 在歌单作用域改为调用新 `cycle_playlist(step)`（`(cur+step).rem_euclid(n)` 循环 → `activate_playlist`，保留 `dir_filter`、清搜索、提示 `歌单「X」：N 首`）。测试：`tests/playlists.rs` 新增 `scope_sidebar_lists_playlists_and_brackets_switch_between_them`，并更新旧断言（不再期待「不能切分类」；改为检查 `[] 换歌单`、`x 移出`、`b 管理歌单`、`a 加入歌单`、`Esc 回曲库` 与 `]` 重新进入当前歌单）；`cargo test` **116 passed / 0 failed**（69 lib + 20 app_behaviour + 11 args_and_keys + 1 golden + 4 oneshot_config + 6 playlists + 2 remote_app + 3 remote_http；WSL 115/0）；fmt/clippy 通过；`--selftest --ao null` 6.78s 全过、`--rendertest --ao null` 28 组 0 超宽；PTY（140×40、临时 config+playlists、`--ao null`，真实 224 首库）实测：曲库左栏分类树 → `b` 面板 → Enter 进「深夜」（左栏 `歌单 2 个`、`深夜 2 首` 高亮、`通勤 3 首`；三列；底栏整组歌单提示且不含「分类/倍速」）→ `]` 切「通勤」（标题/歌曲/高亮跟随）→ `[` 回「深夜」→ `b` 仍打开管理面板（`歌单 2 个`、`Esc 关闭`、`i 导入 m3u8`）→ Esc 回曲库（分类树与曲库提示恢复）→ q 退出 0。文档同步（README 功能/按键表/歌单章节/界面段，rust/README、PARITY、交接）。（注：按用户 21:51 的澄清，改为「b 面板直接住进左栏、[] 恢复切分类、不新设换歌单映射」，见下一条；本条描述的 [] 换歌单 / 专门底栏已撤销。）
- 歌单左栏改版：b 面板住进左栏，[] 恢复切分类（2026-12-30 晚，仍未提交）：用户澄清「按 B 不是有个单独界面嘛，就改成对左侧的文件夹目录的树的替换，然后切换逻辑啥的就不用变了」并确认「常驻吧」。改法：`render_playlist_panel_sidebar` 取代旧 `render_playlist_panel`，把歌单面板画在左栏（`playlist_window` 与常驻列表共用预算/开窗；Manage 行 `▶` 选中亮青加粗、AddSong 标题 `＋ 添加到歌单 [歌名]` 按栏宽截断），中栏歌曲 / 右栏歌词保持原样，不再有整页模态面板；`render_lines` 不再单独派发面板，改为 `view_mode == "list" || playlist_panel.is_some()` 走列表版式（歌词视图里按 b 也临时显示左栏面板，关面板自动回歌词视图）；`render_list` 左栏按「b 面板 > 歌单视图常驻歌单列表 > 曲库分类树」三选一；`app.rs` 删除 `cycle_playlist`，`dir_step` 恢复「歌单里不能切分类（按 Esc 回曲库）」；`help_items` 歌单视图（面板关闭）恢复旧版：常规播放提示 + x 移出 / b 歌单 / / 搜索 / +- 音量 / e 均衡 / Esc 回曲库 / ? 提示；删除旧 `render_playlist_panel`。测试：`tests/playlists.rs` 重写为 `b_panel_lives_in_left_sidebar_and_keeps_old_panel_keys`、`b_in_lyrics_view_uses_list_layout_then_returns_to_lyrics`、`sidebar_playlist_panel_and_scope_render_sane_across_widths`，旧断言恢复 `[]` 不能切分类；`cargo test` **118 passed / 0 failed**（69 lib + 20 app_behaviour + 11 args_and_keys + 1 golden + 4 oneshot_config + 8 playlists + 2 remote_app + 3 remote_http；WSL 117/0）；fmt/clippy 通过；`--selftest --ao null` 6.78s 全过、`--rendertest --ao null` 28 组 0 超宽；真实 PTY（140×40、临时 config+playlists、真实 224 首库）实测：列表视图分类树+曲库提示 → b（左栏 `歌单 2 个` / `▶ 深夜 2 首` / `通勤 3 首`，中栏歌曲+右栏歌词仍在，底栏原面板提示含 ↑↓选择/Enter播放/n新建/Esc关闭/r改名/d删除/i导入 m3u8）→ ↓ 到通勤 → Enter 进歌单（面板关闭；左栏常驻 `深夜 2 首` / `通勤 3 首` 当前高亮；标题 `歌单 · 通勤 · 3 首`；底栏 `空格 播/停 … x 移出 … b 歌单 … Esc 回曲库`）→ b（面板重开、预选当前）→ Esc（只关面板，留在歌单）→ ]（不换歌单，提示不能切分类）→ Esc（回曲库：分类树+曲库提示恢复）→ a（左栏 `＋ 添加到歌单`，歌曲可见，底栏 AddSong 提示）→ Esc → l（歌词视图无左栏）→ b（临时列表版式带左栏面板）→ Esc（回歌词）→ q 退出 0。文档同步（README 功能/按键表/歌单章节/界面段，rust/README、PARITY、交接）。

- 2026-12-30 晚用户试用反馈三连修（仍未提交）：(1)「从歌单退出再进入时会显示曲库」= 在歌单里按 `q` 退出后重开没记住歌单（同会话 Esc 后再进 PTY 复测正常）：`config::play_state_record` 增 `playlist_scope` 参数写 `playlist`（字符串或 `null`），`save_play_state` 传 `state.playlist_scope.as_deref()`；新增 `App::restore_playlist_scope(name)`（找不到该歌单返回 false 留在曲库；找到即 `activate_playlist` + 提示 `已恢复上次的歌单「X」：N 首`）；`run_main` 在 `rescan(false)` 之后、resume 目标计算之前用 `map["playlist"]` 恢复；`Esc` 回曲库 / 歌单被删后写 `null`。(2)「提示隐藏后连显示提示的按钮也没了」：`render_lines` 隐藏时不再留空行，改 push `hint_toggle_line(cols)` —— 只画 ` ? 提示 ` 小开关（同款亮青键名 + 深灰底，宽不够返回空串）；默认全提示时 golden 不变；再按 `?` 恢复。(3)「有时候退出以后进度条会在终端显示」是真 bug，不是终端问题：`quit()` 只设 `exit_code`，但 start_tui 主循环在 `handle_key` 后仍可能走进 50ms tick（q 恰好落在 tick 窗口时），`tick` → `render_frame` 在 `cleanup()` 已发 `LEAVE_ALT` 之后又写一帧，进度条落在主屏（原始终端抓包：`\x1b[?25h\x1b[?1049l` 后紧跟 `\x1b[6;1H … 进度条`）。修法：`tick()` 开头 `if self.cleaned || self.exit_code.is_some() { return; }`，`render_frame` 开头 `if self.cleaned { return; }`，主循环按键处理完 `if self.exit_code.is_some() { break; }`。回归：`app_behaviour::tick_after_quit_does_not_render_or_touch_state`、`playlists::playlist_scope_is_remembered_across_restarts_until_esc`、`render::tests::hints_can_be_hidden_but_contextual_help_stays` 更新（隐藏后末行 `? 提示`）；`test-terminal.py` 新增第 4 项「q while playing：LEAVE_ALT 之后 trailing-bytes=0」→ 4/4。`cargo test` **120 passed / 0 failed**（69 lib + 21 app_behaviour + 11 args_and_keys + 1 golden + 4 oneshot_config + 9 playlists + 2 remote_app + 3 remote_http；WSL 119/0）；fmt/clippy 通过；真实 PTY 端到端 `%TEMP%\fix_verify_3.py` 21 项 PASS（歌单内播放→q→`config.playlist=常听`；重启直接回歌单；`?` 隐藏后底栏仅 `? 提示`→再按恢复；Esc 回曲库并清 playlist；重启回曲库；b+Enter 再入正常；每次退出 LEAVE_ALT 后无字节）；release 重建 5,373,952 B；`--selftest` 全过。

- 歌单再改版：纯外部只读 `.m3u8` + 左栏同屏（2027-01-01，仍未提交）：用户「我想还是转为.m3u8歌单吧，就不在程序搞了，在程序外单独配置歌单。这样程序可以简洁些。然后歌单就在文件夹那一列和文件夹一起显示选择，只是分为上下两个部分」，并确认用 `[` `]` 一路循环。改动：`state.rs` 删除 `PlaylistPanelMode`/`PlaylistPromptKind`/`PlaylistPrompt` 与 `playlist_panel/playlist_panel_mode/playlist_add_label/playlist_prompt/playlist_confirm_delete`，只留 `State.playlists`/`playlist_scope`；`playlists.rs` 只读（删 `entry_for`/`format_m3u8`/`write_file`/`sanitize_name`/`Resolved.entry_indices`，保留 `parse_m3u8`/`decode_text`/`resolve`/`load_all`/`percent_encode/decode`，模块注释改为只读外部维护）；`app.rs` 删除 `open_playlist_panel`/`close_playlist_panel`/`append_to_playlist`/`remove_selected_from_playlist`/`playlist_delete_confirm`/`handle_playlist_panel_key`/`handle_playlist_prompt_key`/`submit_playlist_prompt`/`dir_step` 及 `b`/`a`/`x` 键位、面板/提示输入分支；`App` 去掉 `playlist_map`/`playlist_add_song`；新增 `App::cycle_sidebar(step)`：`[` `]` 在 `全部 → state.dirs 各节点 → state.playlists…` 一路循环回绕，落分类 = 设 `dir_filter` + `apply_filter`（在歌单里先 `exit_playlist_scope(false)`），落歌单 = `activate_playlist`，每次先 `refresh_playlists()` 重读（外部修改/新增/删除即时生效；当前歌单被删则安静退出作用域继续），最后 `save_play_state(true)`；`Esc` 仍回曲库，`config.playlist` 重启恢复逻辑不变；`handle_key`/`handle_action_key`/`render_frame` 光标条件清理。`render.rs`：删 `playlist_window`/`render_playlist_tree`/`render_playlist_panel_sidebar`；新增 `render_playlist_section(state, cols, budget)` 画左栏下半（空行 + ` 歌单 N 个` + ` 名字 N 首` + 当前 `dir_chip` 高亮；预算不足围绕当前开窗、标题 `· cur+1/N`；长名截断）；`render_dir_tree` / `render_dir_bar` 在歌单作用域不高亮分类；`render_list` 把上半分类树与下半歌单拼进同一列 `tree_lines`（`sidebar_avail = rows-5` 截断；分类太多走单行导航条时歌单区仍占 `(rows-12).clamp(2,10)` 行）；`render_lines` 去掉 `playlist_panel`/`playlist_prompt` 分支；`help_items` 删 b/a/x 与面板分支，`[]` 在有歌单时写 `分类/歌单`（无歌单仍 `分类`，27 帧 golden 不变），歌单作用域尾加 `Esc 回曲库`；空态文案 `（[ ] 换歌单，Esc 回曲库）`；`render_help` 删歌单输入框块。`tests/playlists.rs` 重写为 6 项：`sidebar_shows_folder_tree_and_playlists_together`、`bracket_keys_cycle_category_tree_then_playlists_and_wrap`、`external_edits_are_reloaded_on_cycle_and_deleted_scope_falls_back`、`playlist_scope_is_remembered_across_restarts_until_esc`、`playlist_entries_missing_remote_and_read_only`、`playlist_sidebar_layout_is_sane_across_widths_and_long_lists`；`playlists.rs` 模块单测改为 6 项（含 `load_all_reads_external_m3u8_files_read_only`）；`song()` 夹具把 `\` 换成 `MAIN_SEPARATOR` 保证 WSL 分类层级一致。验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` **117 passed / 0 failed**（69 lib + 21 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 6 playlists + 2 remote_app + 3 remote_http），WSL **116/0**（68 lib）；release 重建 `tp.exe` 5,301,760 B；真实库 224 首 `--selftest --ao null` 7.26 s 全过（临时配置）、`--rendertest --ao null` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY（`%TEMP%\pl_side_r32.py`，140x40，临时配置 + 真实 常听.m3u8 + 临时 测试.m3u8）：左栏 全部224/分类树在上、`歌单 2 个 / 常听 3 首 / 测试 2 首`在下；`]` 从 中V\眠 → 常听 → 测试 → 全部；`[` 反向；歌单视图分类树照常显示且不亮、当前歌单亮；`Esc 回曲库`；`?` 隐藏后仅 `? 提示`；`b` 无反应；`q` 退出后 `LEAVE_ALT` 后零字节。文档：README 歌单章节/按键表/配置表/目录树/测试数、rust/README 设计块与验证数更新。


- 撤销「`?` 隐藏提示条」（2027-01-01 晚，仍未提交）：用户「关于隐藏提示那部分也感觉不需要了，本来是感觉提示键太多，但不久前才想清楚，还是得保持简单，之后想加功能的话，我还是仔细想想吧」。完全回退 R31 三修中的第 (2) 项（`?` 提示开关；上述 R31/R32 记录里关于 `? 隐藏`/`? 提示` 的内容以此条为准作废）：`state.rs` 删 `show_hints` 字段；`config.rs::play_state_record` 去掉 `show_hints` 参数与 `showHints` 写入；`app.rs` 删 `merge_config_into_opts` 的 `showHints` 读取、`handle_action_key("?")` 分支与 `toggle_hints()`；`render.rs` 删 `help_items` 末尾 `? 提示`、`render_lines` 恢复始终 `render_help(state, cols)`（无常显开关、无隐藏分支）、删 `hint_toggle_line()` 与测试 `hints_can_be_hidden_but_contextual_help_stays`；回退 `tests/golden/list__200x30.txt`、`lyrics__200x30.txt` 两帧末行（去掉 `? 提示`，27 帧重新与 Node 基线一致；`golden_frames.rs` 删相应注释）；`tests/app_behaviour.rs` 的 `question_mark_toggles_hints_and_persists` 换成 `question_mark_is_no_longer_a_hints_toggle`（`?` 不写配置、不产生消息，搜索框里 `?` 仍为普通字符）。旧配置里的 `showHints` 键被忽略（顺手从仓库真实 `config.json` 清掉）。保留 R31 的另外两项（歌单作用域持久化、quit 后不再补画一帧）与 R32 全部歌单改版。验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` **116 passed / 0 failed**（68 lib + 21 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 6 playlists + 2 remote_app + 3 remote_http），WSL **115/0**（67 lib）；release 重建 `tp.exe` 5,300,736 B（sha256 `3F4A043E…E713`）；真实库 224 首 `--selftest --ao null` 6.79 s 全过、`--rendertest --ao null` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `%TEMP%\pl_side_r33.py` 24 项 ALL PASS（左栏两段、`[` `]` 循环、歌单视图底栏含 `e 均衡` 无 `? 提示`、`?` 后仍是长提示条且无消息、临时 config 全程无 `showHints` 键、`b` 无反应、`q` 后零残留字节）。文档同步：README（删按键表 `?` 行与 `showHints` 行、底栏段去掉 `?` 截断优先级与隐藏说明、golden 注）、rust/README（验证数与测试清单）、PLAN/PARITY、交接 02。


- 重构：拆分 `cli.rs` + 渲染改吃 `PlaybackView` 快照（2027-01-01 晚）：用户「先提交再改」——先把 R31/R32/撤销 `?` 的工作区提交（`2b2ccad`，已推 main 与 rust-port），再做两刀。
  - (1) 新增 `rust/src/cli.rs`（676 行）：从 `app.rs` 搬出 `parse_args`（含 `js_parse_int/js_number/js_parse_float`）、`ask_for_dir`、`print_usage_short`、`print_help`、`merge_config_into_opts`、`run_main`（含 `--show-config`/`--set-dir`/`--set-remote`/`--forget`/`--help` 一次性选项与非交互分支）；`find_tool` 从 `app.rs` 移到 `toolsearch.rs`（`toolsearch::find_tool`）；`main.rs` 改调 `tp::cli::run_main`；`lib.rs` 加 `pub mod cli`；测试引用改为 `tp::cli::parse_args`、`tp::cli::merge_config_into_opts`。`app.rs` 从 2,587 行降到 1,917 行，只保留运行时状态机（App/按键/加载/歌词/歌单/持久化/清理）；依赖方向 `cli → app` 单向，`app` 不再含参数解析/配置合并/入口。
  - (2) `state.rs` 新增 `PlaybackView { state, speed, volume, pos, dur }`（`Default` = stopped/1x/0/0/0）；`App::playback_view()` 从 `MpvBackend` 读一次生成快照；`render.rs` 的 `render_lines` / `render_list` / `render_now_playing` / `progress_line` 参数 `Option<&MpvBackend>` → `Option<&PlaybackView>`，`render.rs` 不再 `use crate::backend::MpvBackend`；`selftest.rs`、`golden_frames.rs` 改传快照（golden 用 playing/1.0/80.0/12.3/200.0，逐行输出与基线全等）；render 单测改用 `PlaybackView` 字面量、不再构造 detached backend；新增 `app_behaviour::playback_view_is_a_pure_snapshot_of_backend`（无后端 `None`；有后端五字段正确；值拷贝不受后端后续变化影响；Default=stopped/1x）。未做（留给以后）：`State` 读面收敛、`render_list` 拆函数、app 子模块 keys/playback/library。
  - 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` **117 passed / 0 failed**（68 lib + 22 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 6 playlists + 2 remote_app + 3 remote_http），WSL **116/0**（67 lib）；release 重建 `tp.exe` 5,310,976 B（sha256 `C4D38BD4…BA5B`）；真实库 224 首 `--selftest --ao null` 6.79 s 全过、`--rendertest --ao null` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `%TEMP%\pl_side_r33.py` 24 项 ALL PASS（歌单左栏/`[` `]` 循环/`Esc`/`q` 零残留均不受重构影响）。文档同步：README（目录树、测试数 117/116）、rust/README（模块表、设计取舍、验证数）、PARITY、交接 02。


- 第二轮重构：`render_list` 拆分 + `state.songs` 写入口收敛 + `app` 子模块化（2027-01-01，接 `e690b6f` 之后，仍未提交）：
  - (1) `render.rs`：518 行的 `render_list` 拆为 `list_layout`（三列/两列/堆叠与栏宽）、`list_header_lines`（当前播放两行或空态说明）、`build_list_sidebar`（分类树+歌单区；分类太多退回导航条）、`build_display_rows`（按 relDir 分组 → `disp`/`song_row`/`song_indent`）、`build_list_rows`（滚动居中 + 行渲染/高亮）、`list_heading`、`list_lyric_rows`；`render_list` 只剩编排（约 111 行）；`build_display_rows` 147 行是现在 render 里最长的非渲染辅助。行为/字节输出不变（27 帧 golden、所有渲染断言原样通过）。
  - (2) `app`：`state.songs` 的赋值收拢为唯一入口 `App::sync_lib_songs()`（`lib=remote` 用 `remote_songs`，否则 `local_songs`）；退出歌单、rescan、switch_lib、poll_remote 四处克隆全部改调它；`grep 'state.songs ='` 只剩该函数一处。
  - (3) `src/app.rs` → 目录模块 `src/app/`：`mod.rs`（647 行：App 字段/new/通用/EQ 面板/持久化/主循环/清理退出）、`catalog.rs`（622 行：歌单作用域、曲库重扫与分类过滤、本地/远程切库、元数据队列、歌词加载）、`playback.rs`（438 行：载入/超时重试/并发守卫/切歌/播放模式/seek/倍速）、`keys.rs`（239 行：搜索/全局/导航/动作键分发）；跨子模块私有辅助 `sync_lib_songs`/`reload_scope_songs`/`on_lyrics_fetched`/`poll_events` 改 `pub(super)`；`crate::app::*` 路径与全部测试不变。app 顶层从 1,918 行降到 647 行。
  - 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；`cargo test` **117 passed / 0 failed**（68 lib + 22 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 6 playlists + 2 remote_app + 3 remote_http），WSL **116/0**（67 lib）；release `tp.exe` 5,312,512 B（sha256 `DCAB9EFC…1C1F`）；真实库 224 首 `--selftest --ao null` 6.78 s 全过、`--rendertest --ao null` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `%TEMP%\pl_side_r33.py` 24 项 ALL PASS。文档 README/rust README/PLAN/PARITY/交接同步。
  - 仍留作以后：`render_now_playing` 231 行可再拆；`State` 只收敛了写入口，字段未分组/未拆 ViewModel；`app/mod.rs` 还含 EQ 面板 + 主循环可再分；`build_display_rows` 可再分「分组排序」与「组前缀/展示行」。


- 第三轮重构：`render_now_playing` 拆分 + `app` 再分 `eq_panel.rs` / `tui.rs`（2027-01-01，接 `d3c7341` 之后，仍未提交）：
  - (1) `render.rs`：231 行的 `render_now_playing` 拆成 `push_no_song_empty`（没在播放时的空态说明）、`now_playing_head_lines`（空行+歌名+歌手/专辑/目录标签+音频信息+进度条+分隔线）、`lyrics_area_height`（默认 70% / clamp 3–14 / `--lyrics-lines`）、`lyric_view_lines`（当前句居中滚动+高亮）、`lyrics_placeholder_lines`（无歌词占位/已索引数/空间不够不补），`render_now_playing` 只剩约 72 行编排；输出逐字节不变（27 帧 golden 全过）。
  - (2) `app/mod.rs` 再拆：`app/eq_panel.rs`（84 行：`apply_eq`/`close_eq_panel`/`adjust_eq_item`/`handle_eq_panel_key`）与 `app/tui.rs`（312 行：`tick`/`render_frame`/渲染查询转发/`playback_view`/`cleanup`/`quit`/`start_tui`）。`app/mod.rs` 只剩 268 行：模块常量、`split_keys`、`App` 字段、`new`、通用（`say`/`update_song`/`song_by_path`）、`save_play_state`、`fmt_vol`。子模块共 6 个：`catalog.rs` 622、`playback.rs` 438、`tui.rs` 312、`keys.rs` 239、`eq_panel.rs` 84、`mod.rs` 268。依赖方向不变（子模块 `use super::*` 用父模块的 crate imports；跨模块私有辅助已 `pub(super)`）。
  - 验证：fmt/clippy 通过；`cargo test` **117 passed / 0 failed**（68 lib + 22 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 6 playlists + 2 remote_app + 3 remote_http），WSL **116/0**（67 lib）；release `tp.exe` 5,314,560 B（sha256 `59A65FCF…6A1B`）；真实库 224 首 `--selftest --ao null` 6.78 s 全过、`--rendertest --ao null` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `%TEMP%\pl_side_r33.py` 24 项 ALL PASS。文档 README/rust README/PLAN/PARITY/交接同步。
  - 仍留作以后（收益更小）：`build_display_rows` 147 行可再分「分组排序」与「组前缀/展示行」；`render_eq_panel` 88 / `progress_line` 78 / `list_header_lines` 94 可按需再拆；`State` 字段未分组（只收敛了写入口）；`catalog.rs` 622 行可再拆「歌单作用域」与「库/元数据/歌词」。


- 第四轮重构（小步，2027-01-01，接 `037f7f7` 之后，仍未提交）：
  - (1) `render.rs`：`build_display_rows`（147 行）拆出 `group_view(state)`（按 `relDir` 分桶、按分类树顺序、组名相对当前分类；歌单作用域不分组）、`parent_group`、`group_prefix`；`build_display_rows` 只剩展示行构造（约 64 行）。输出不变。
  - (2) `app/catalog.rs`（622 行）拆出 `app/playlist_scope.rs`（116 行：`refresh_playlists`、`reload_scope_songs`、`activate_playlist`、`exit_playlist_scope`、`restore_playlist_scope`）；`catalog.rs` 剩约 512 行（`[` `]` 循环、`resolve_lyric_dirs`、`rescan`、`sync_lib_songs`、`rebuild_dirs`、`apply_filter`、`cycle_dir`、`load_remote_library`、`switch_lib`、元数据、歌词）。`app/` 共 7 个文件：mod 269 / catalog 512 / playlist_scope 116 / playback 438 / tui 312 / keys 239 / eq_panel 84。
  - 验证：fmt/clippy 通过；`cargo test` **117 passed / 0 failed**（分布同上），WSL **116/0**；release `tp.exe` 5,315,072 B（sha256 `E84C7AD8…48B3`）；真实库 224 首 `--selftest --ao null` 6.78 s 全过、`--rendertest --ao null` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `%TEMP%\pl_side_r33.py` 24 项 ALL PASS。文档 README/rust README/PLAN/PARITY/交接同步。
  - 仍留作以后：`progress_line` 78 / `render_eq_panel` 88 / `list_header_lines` 94 可再拆；`State` 字段未分组；`catalog.rs` 512 行仍可再分「库/远程」与「元数据/歌词」；`app/mod.rs` 里 `split_keys` 可挪进 keys.rs。


- 第五轮重构（小步，2027-01-01，接 `fa1dcca` 之后，仍未提交）：
  - (1) `split_keys` 从 `app/mod.rs` 挪进 `app/keys.rs`；`mod.rs` 用 `pub use keys::split_keys;` 保持 `tp::app::split_keys` 路径（`args_and_keys.rs`/`app_behaviour.rs` 不改）。`app/mod.rs` 269 → 229 行。
  - (2) `catalog.rs` 拆成两个文件：`collection.rs`（约 350 行：`cycle_sidebar`、`resolve_lyric_dirs`、`rescan`、`sync_lib_songs`、`rebuild_dirs`、`apply_filter`、`song_matches`、`in_dir`、`cycle_dir`、`load_remote_library`、`switch_lib`）与 `metadata.rs`（约 168 行：`kick_meta`、`pump_meta`、`rebuild_lyrics_index`、`load_lyrics_for`、`on_lyrics_fetched`）；`catalog.rs` 删除。`app/` 共 8 个文件：mod 229 / collection 350 / metadata 168 / playlist_scope 116 / playback 438 / tui 312 / keys 283 / eq_panel 84。
  - (3) `render.rs` 再拆三个中函数：`progress_line` 拆出 `progress_texts`（返回 `ProgressTexts{time,pct,vol,icon,speed,paused}`，右侧三档文案素材）；`render_eq_panel` 拆出 `eq_panel_head_lines(on)`、`eq_panel_window(n,sel,rows)`、`eq_bar(g,bar_w,mid)`；`list_header_lines` 拆出 `list_empty_text(state)`（空态原因）与 `list_playing_line(cols,s)`（`[目录] 歌名 · 歌手` 一行，各段按宽度截断）。三个函数分别降到约 48/55/47 行；输出逐字节不变（27 帧 golden 全过）。
  - 验证：fmt/clippy 通过；`cargo test` **117 passed / 0 failed**（68 lib + 22 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 6 playlists + 2 remote_app + 3 remote_http），WSL **116/0**（67 lib）；release `tp.exe` 5,316,096 B（sha256 `4CC5A4BD…A448`）；真实库 224 首 `--selftest --ao null` 6.78 s 全过、`--rendertest --ao null` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `%TEMP%\pl_side_r33.py` 24 项 ALL PASS。文档 README/rust README/PLAN/PARITY/交接同步。
  - 当前最长函数：`render_lines` 129、`render_list` 111、`build_list_rows` 105、`render_help` 103；其余 ≤84。`State` 字段未分组；`collection.rs` 350 行已可读。再往下拆收益很小，暂告一段落。


- 发布 `v2027.01.01`（2027-01-01，Latest）：(1) 重新交叉构建 Android aarch64（`pack-android.ps1 -Build`，22.3 s）→ `dist\term-player-android-arm64-20270101.zip` 2,852,560 B（`tp` 6,249,152 B；sha256 `BE34D9FD…6DB09A`）。(2) `rust\scripts\release.ps1 -Tag v2027.01.01 -Title 'term-player Rust 版 v2027.01.01' -NotesFile …` → `cargo build --release` 5.8s → `dist\term-player-rs-20270101.zip` 10,342,797 B（6 文件：tp.exe 5,316,096 B、README 36,397 B、LICENSE、三张截图；sha256 `A1817A7F…36AA3`）→ Release 资产 `term-player-rs-win-x64.zip`、`term-player-android-arm64.zip`、`SHA256SUMS.txt`，tag target `654370c`。(3) 验证：`gh release list` 显示 `v2027.01.01 Latest`；经 `releases/latest/download/...` 实际下载两资产，sha256 与本地一致（win `a1817a7f…36aa3`、android `be34d9fd…6db09a`）。(4) 发布后仅文档提交（README/rust README/PLAN/交接记录本 Release），`main`/`rust-port` 继续同步；代码与 Release 资产一致对应 `654370c`。


- 修复「偶尔出现两行进度条 / 列表错位」残影（2027-01-02；用户截图问「两个进度条是正常还是 BUG」）：
  - 根因：`app/playback.rs::poll_remote` 在启动时静默预取远程库失败（`remote_announce=false`，例如 share-music 没开 / Tailscale 断 → 远程库返回 502）走 `eprintln!("连不上远程库：…")`。此时 TUI 已接管备用屏，裸写 stderr 落在上一帧末尾，换行把整屏顶滚一行；`draw_frame` 的差分重绘仍按旧坐标覆盖 → 旧进度条/旧行残留与新帧混在一起：两行进度条（绿 `■` 停止 + 琥珀 `‖` 暂停）、标题与列表行错位。只在远程请求失败时出现，所以「有时」。
  - 复现：真实 Windows Terminal 窗口（1972×1094，190+ 列）+ 临时配置（远程指向当前不可用的 share-music）运行 `tp` → 第一次就截到与用户截图一致的两行进度条 + 错位列表；`pyte` 回放 raw 输出（任意宽度均可重现）显示首帧正确，随后裸写 `连不上远程库：远程库返回 502\r\n` 触发滚屏。
  - 修复：(1) `poll_remote` 的 Err 分支统一 `self.say("连不上远程库：…", ms)`（announce 5000ms，启动静默预取失败 3000ms），本地库照常可用，顶部消息提示原因。(2) `ui.rs` 增 `TUI_ACTIVE` + `set_tui_active`/`tui_active`/`stderr_warn`；`app/tui.rs` 在 `start_tui` 进备用屏前置真、`cleanup` 离场后置假；`render_frame` 的「渲染出错」改 `stderr_warn`。(3) `config.rs` 4 处 `读配置失败/写配置失败` eprintln 改 `ui::stderr_warn`（TUI 期间静默避免同类顶滚；CLI 路径照常）。(4) 回归测试 `tests/remote_app.rs::silent_remote_failure_is_shown_as_message_not_raw_stderr`（stub 502：预取结束、remote_songs 空、lib 仍 local、message 以「连不上远程库：」开头且含 502、dirty/message_at 已置）。
  - 验证：`cargo test` **118 passed / 0 failed**（68 lib + 22 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 6 playlists + 3 remote_app + 3 remote_http），WSL **117/0**；fmt/clippy 通过；release `tp.exe` 5,321,728 B（sha256 `811E09F1…EB82`）；真实库 225 首 `--selftest --ao null` 6.80 s 全过、`--rendertest --ao null` 28 组 0 超宽；`test-terminal.py` 4/4。修复后真实 Windows Terminal 同场景复测：单行进度条、标题/歌曲/分类树/歌词对齐正常，顶部短暂显示「连不上远程库：远程库返回 502」后消失；PTY/pyte 190 列：`♪ Music 225 首 · 中V … 连不上远程库：远程库返回 502` / `[中V] 中华墨水娘…` / 进度条 / `中V · 139 首` / `全部 225 …` 正确。注：旧 PTY 探针 `pl_side_r33.py` 里硬编码 224 首的断言因曲库增至 225 首而过时（非产品回归）。
  - 后续：是否把此修复发成新 Release 待用户决定（当前 Latest 仍为 `v2027.01.01`）。
