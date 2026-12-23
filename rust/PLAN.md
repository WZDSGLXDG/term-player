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
