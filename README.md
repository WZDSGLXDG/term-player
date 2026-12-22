# 终端音乐播放器（term-player）

零 npm 依赖的终端 TUI 播放器，Windows 本地可用。播放引擎默认 **mpv**（命名管道 JSON IPC，暂停 / seek / 音量 / 倍速全实时），
找不到 mpv 会直接提示安装命令，不再回退到其它播放器；元数据走 `ffprobe`，歌词读本地 `.lrc`。

![term-player 列表视图：左列分类树、中间按文件夹分组的歌曲、右列当前歌词](docs/screenshot-list.png)

![term-player 歌词视图：逐行高亮、当前句加粗、进度条与时间在同一行](docs/screenshot-lyrics.png)

> 上面两张是实际运行截图（作者本地曲库）；再往下是 `--rendertest` 打印的示例版式，方便看清每一行的位置。

**歌词视图**（示例曲库；分类树只画在列表视图里，选中分类后顶栏会标出来）：

```
 ♪ demo-library  4 首

 示例一
 [流行] 示例歌手 · 示例专辑
 FLAC · 44.1kHz · 立体声 · 99kbps · 2.2M
 █████████████████████───────────────────────────────────────────── 01:02 / 03:18 ▶  31% 1x  vol 80
 ──────────────────────────────────────────────────────────────────────────────────────────────────


                                          这是一行示例歌词
                                          用来演示逐行高亮
                                         当前这句会亮成青色
                                           其余行保持浅灰
                                         进度条在下方跟着走
                                          按空格暂停或继续
                                        按 n / p 切换上下首
                                        按 / 输入关键字搜索
                                         ↑↓ 或 kj 上下选曲
                                       l 在歌词与列表之间切换
                                           m 循环播放模式
                                        [] 按文件夹切换分类
                                       <> 改倍速（需要 mpv）



 空格 播/停  m 循环  ↑↓ 选曲  np 切歌  <> 倍速  ←→ 5s  q 退出  l 列表  [] 分类  +- 音量  / 搜索
```

**列表视图**（三列：分类树 | 按文件夹分组的歌曲列表 | 当前歌的歌词；用 `[` `]` 切换分类，`l` 切回歌词）：

```
 ♪ demo-library  4 首
 [流行] 示例一 · 示例歌手
 █████████████████████───────────────────────────────────────────── 01:02 / 03:18 ▶  31% 1x  vol 80
 全部 · 4 首
 全部 4            │  ├─ 电子                           │              这是一行示例歌词
 ├─ 电子 1         │        1  电子乐            02:56  │              用来演示逐行高亮
 └─ 流行 3         │  └─ 流行                           │             当前这句会亮成青色
    └─ 民谣 1      │    ▶   2  示例一 示例歌手   03:18  │               其余行保持浅灰
                   │        3  示例二            04:05  │             进度条在下方跟着走
                   │     └─ 民谣                        │              按空格暂停或继续
                   │          4  民谣一          03:34  │            按 n / p 切换上下首
                   │                                    │            按 / 输入关键字搜索
                   │                                    │             ↑↓ 或 kj 上下选曲
                   │                                    │           l 在歌词与列表之间切换
                   │                                    │               m 循环播放模式
                   │                                    │            [] 按文件夹切换分类
                   │                                    │           <> 改倍速（需要 mpv）
                   │                                    │              ←→ 快退快进 5 秒
                   │                                    │
                   │                                    │
                   │                                    │
                   │                                    │
                   │                                    │
                   │                                    │
                   │                                    │
 空格 播/停  m 循环  ↑↓ 选曲  np 切歌  <> 倍速  ←→ 5s  q 退出  l 列表  [] 分类  +- 音量  / 搜索
```

> 上面两帧展示的就是 `--rendertest` 打印的版式（歌名、歌手、歌词都是示例数据）；
> 跑 `--rendertest` 会按当前终端尺寸打印同样的两帧，并报告有没有超宽行。

## 功能

- **歌词**：本地 `.lrc`，逐行高亮 + 自动居中滚动，支持 `[offset:]`、GBK 编码回退、跨目录模糊匹配；自动剥掉开头的歌名/词曲名单行
- **播放控制**：空格暂停/继续、`←→` 快退快进 5 秒、`<>` 倍速、`+-` 音量 —— mpv 后端下全部实时生效
- **均衡器**：按 `e` 打开面板，10 段（31 / 62 / 125 / 250 / 500 / 1k / 2k / 4k / 8k / 16k）+ 前置增益 + 低音/高音架 + 限幅器；增益 ±12 dB，空格总开关，全部实时生效
- **曲库**：递归扫描、按文件夹自动分类、`/` 实时搜索
- **播放模式**：列表循环 / 单曲循环 / 随机洗牌（洗牌不重复自己）
- **记忆**：上次听到哪首、第几秒、音量、倍速、视图，下次打开**停在暂停状态**等你按空格
- **实时监视**：曲库增删歌曲自动刷新，歌词文件改动自动重载
- **两种视图**：`l` 在歌词视图与列表视图间切换；列表视图默认三列（分类树 | 歌曲 | 歌词），窄屏自动退成两列、单列
- **零依赖**：只用 Node 内置模块，不需要 `npm install`

**不需要构建**：没有任何编译步骤，装好 Node.js 直接 `node player.js`。

## 依赖

| 需要                          | 说明                                                                                                                                              |
| --------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Node.js ≥ 16                | 只用内置模块，**不需要 npm install**                                                                                                                      |
| `ffmpeg` / `ffprobe`        | 已在 `C:\ffmpeg\bin` 或 PATH 里（只用来读时长/格式等元数据） |
| `mpv.exe`（推荐）或 `mpvnet.exe` | 自动探测 PATH、`D:\software\mpv`、`C:\Program Files\mpv`、`D:\software\mpv.net`；**纯 mpv 优先**（无窗口、启动 177ms），mpv.net 作回退（426ms、需要藏窗口）。两者暂停/seek/音量/倍速全实时。Linux / Termux 上则是 PATH 里的 `mpv`（IPC 走 unix socket） |

## 第一次使用

1. 装 **Node.js ≥ 16**、**mpv**（或用 `--mpv` 给路径）与 **ffmpeg**（含 `ffprobe`）。都在 PATH 上就会被自动找到；mpv 是必须的，没装会直接提示安装命令。
2. 解压后在本目录跑一次，把曲库记进 `config.json`：

   ```powershell
   node player.js "<你的音乐目录>" --set-dir "<你的音乐目录>"
   ```

   之后双击 `play.cmd`、或者直接 `node player.js` 就能放。
3. 想随时在终端敲 `tp` 启动：跑一次 `install-tp.cmd`。它把 `tp` 绑到本目录的 Rust 构建（`rust\target\release\tp.exe`，需先 `cd rust && cargo build --release`），并写 `tp-node` 作为 Node 回退；还没有 Rust 构建时（例如只拿到 Node 版源码包）自动退回 `node player.js`。只写 `%USERPROFILE%\.local\bin\` 下的几个 `.cmd`，不改 PATH、不写注册表。

打包分发给别人时**不要带 `config.json` 和 `meta-cache.json`**：前者是你的曲库路径与播放进度，后者是本机 ffprobe 缓存。

## 用法

```powershell
cd <解压出来的目录>\term-player

$Music = "<你的音乐目录>"     # ← 换成你自己的曲库目录（下面所有命令都用这个变量）
node player.js "$Music"                                              # 递归扫描并播放
node player.js "$Music" --lyrics "<歌词目录>" --lyrics "<另一个歌词目录>"   # 歌词在别的文件夹
node player.js "$Music" --no-recursive --volume 60                    # 只看当前层，音量 60
node player.js "$Music" --start 90                                    # 从第 90 秒开始
node player.js "$Music" --selftest                                    # 非交互自检
node player.js "$Music" --rendertest                                  # 打印一帧并检查排版
$env:TP_COLS=80; node player.js "$Music" --rendertest                 # 模拟 80x24 终端再看一遍排版
node player.js "$Music" --mode shuffle                                # 播放模式：all/one/shuffle
node test/run-tests.js                                                # 438 项单元测试
node player.js "$Music" --mpv "<mpv.exe 路径>"                       # 指定 mpv 可执行文件
node player.js "$Music" --lyrics-lines 8                              # 歌词固定 8 行
node player.js --set-dir "$Music"                                     # 记住默认目录（以后不用再输）
node player.js                                                        # 直接用默认目录启动
node player.js --show-config                                          # 看当前保存的配置
node player.js --help                                                 # 全部参数和按键说明
```

也可以双击 `play.cmd`，或 `play.cmd "<你的音乐目录>"`。

**默认音乐目录随时能改，不用重装、不用改代码**，三条路任选：

- `node player.js --set-dir "<新目录>"` —— 改一次就记住，之后 `node player.js` / 双击 `play.cmd` 都从那儿起；
- 直接编辑 `config.json` 的 `musicDir`（这一个字段就是「默认曲库」，文件里别的键不影响）；
- 临时换个库：`node player.js "<另一个库目录>"`，只对这次运行生效，不覆盖默认值。

## 远程库（不下载也能听另一台机器上的曲库）

配合 `share-music` 这类只读点播服务，term-player 可以直接把远端曲库当本地库翻：

```powershell
node player.js --set-remote https://star.tail055963.ts.net --remote-token <token>      # 记进配置，以后直接运行 tp
node player.js --remote https://star.tail055963.ts.net --remote-token <token>          # 只想临时连一次
```

- 配好之后直接运行 `tp`：**启动不等网络**——本地库立刻出来，远程列表在后台抓；按 `r` 时如果还没抓完，会先显示「正在连接远程库…」，抓完自动切过去（分类树根节点会变成「远程库」）。
- 目录树、搜索都走服务端 `/api/list`；播放时 mpv 直接拉 `/media?...&mp3=1` 的转码流（默认 192k），省流量、起播快，也能拖进度（服务端会先转成完整文件再按 Range 发）。

  第一次播放某首歌时服务端要先把整首转成 192k mp3，可能要等几秒（客户端最多等 30 秒，本地文件仍是 4 秒）；同一首再播走缓存，几乎瞬开。
- 远端歌曲没有本地元数据：信息行显示「远程库 · 无本地元数据」，时长列显示文件大小（不逐首探测）。歌词会向服务端 `GET /api/lyrics?path=...` 要一次（服务端在「歌词/lyrics」目录里按同名、归一化名字、`歌名 - 歌手` 前段匹配）；有就正常滚动，没有就显示「远程库没有歌词」，同一首只问一次。`l` / 分类 / 搜索 / 随机播放照常。
- 想听无损原文件（费流量）：`--no-remote-mp3`。
- 网络不稳、老是缓冲时：mpv 对网络流会先攒 2 秒、最多读到 30 秒；还不够就降码率 —— `--remote-bitrate 128`（或 `96`），服务端会按码率单独转码缓存，192k 那份不受影响。
- 连不上时只在按 `r` 时提示「连不上远程库：…」，本地库照常能用；不想保留远程配置就删掉 `config.json` 里的 `remoteBase` / `remoteToken`。

## 手机 / Termux

Termux 里跑的是同一个 `player.js`：mpv 的 IPC 从 Windows 命名管道换成 unix socket，音频输出在 Android 上传 `--ao=aaudio,opensles,pulse` 让 mpv 自己挑。手机一般只连远程库，不需要本地音乐目录。

```sh
pkg update
pkg install nodejs-lts mpv ffmpeg git
git clone https://github.com/WZDSGLXDG/term-player.git
cd term-player
node player.js --set-remote https://star.tail055963.ts.net:8443 --remote-token <token>
```

- 手机要能访问远端：装 Tailscale 的 Android 客户端并登录同一个 tailnet（Termux 的流量会跟着 VPN 走），`ping star` / `curl -sI https://star.tail055963.ts.net:8443/api/info` 能通即可。
- 只配了远程库时本地列表为空，启动后会自动进远程库（标题写「远程库」）；按 `r` 在本地/远程之间切。
- Windows 上 `tp` 由 `install-tp.cmd` 绑定（2026-12-22 起默认指向 Rust 构建；`tp-node` 是 Node 回退）。Termux 里若跑 Node 版，自己放一个启动器（放 `$PREFIX/bin`，任何目录都能敲）；Rust 版见下面「Rust 版」小节：
  ```sh
  printf '#!/data/data/com.termux/files/usr/bin/bash\nexec node "$HOME/term-player/player.js" "$@"\n' > "$PREFIX/bin/tp"
  chmod +x "$PREFIX/bin/tp"
  ```
- 没声音：`mpv --ao=help` 看可用输出，然后在 `~/.config/mpv/mpv.conf` 里写 `ao=aaudio`（或 `opensles`）。
- 长时间听建议先 `termux-wake-lock`，退出时 `termux-wake-unlock`。
- 远程歌是 192k 转码流（`--no-remote-mp3` 可拉原文件），没有本地元数据（歌词会从服务端要，没有时才写「远程库没有歌词」）；目录、搜索、随机播放、进度条照常。

### Rust 版（tp，Android aarch64 / Termux）

交叉编译产物由 `rust/scripts/build-android.ps1` 生成，打包用 `rust/scripts/pack-android.ps1` → `dist/term-player-android-arm64-<日期>.zip`（含 `tp`、`README.md`、`LICENSE`、`README-termux.txt`）。把 zip 传到手机后用 Termux 解压：

```sh
pkg install mpv ffmpeg
mkdir -p ~/.local/bin && cp tp ~/.local/bin/tp && chmod +x ~/.local/bin/tp
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc   # 若 ~/.local/bin 不在 PATH
tp --set-remote https://star.tail055963.ts.net:8443 --remote-token <token>
tp
```

- Android/Termux 下 IPC socket 放 `$PREFIX/tmp`（TMPDIR 缺失时兜底）；默认音频输出 `--ao=aaudio,opensles,audiotrack,pulse`；IPC 重试 90 次（其它平台 50 次）。
- 配置默认存在 `tp` 所在目录（或 `TP_CONFIG_DIR` 指定）；手机只连远程库即可，不需要本地音乐目录。
- **Termux 真机验证（2026-12-20，Redmi 2311DRK48C，Android 15 / API 35，arm64-v8a；Termux 自带 mpv 0.42.0 / ffmpeg 9.1）**：aarch64 交叉构建的 `tp`（b7e8808 代码）实测 `--selftest`（默认 Android AO 列表）7.11 s 全过、`--ao null` 6.81 s 全过；TUI 本地库 1 首 → 空格播放 `00:03/03:17`（默认 AO 实际选用 `opensles`；`--ao=aaudio` 也能初始化；logcat AudioTrack `[fine]` `mMaxAmplitude 32565`，有非零音频数据）→ `r` 切远程库 221 首 → Enter 播放《独角》`00:05/03:01` → `n` 切《风屿》`00:03/04:06` → 空格暂停 `00:09` → `e` 均衡器面板渲染正常 → `e` 关闭 → `q` 退出回 shell，无残留 tp/mpv 进程。远程走真实 tailnet：手机 Tailscale Android 登录同 tailnet 并 Connected 后 MagicDNS 解析 `star.tail055963.ts.net` → `100.79.107.83`，Termux 里 `curl https://star.tail055963.ts.net:8443/api/info?t=…` 返回 200，`tp` 的 `remoteBase=https://star.tail055963.ts.net:8443`、`remoteBitrate=96` 实跑通过。注意：该机原本 Clash Meta 占用 VPN 槽位（star 被解析为 fake-IP 198.18.0.4，https 不通），断开 Clash VPN 并在 Tailscale app 里点 Connect 后才通；真机上 Termux 软键盘隐藏时 `input text` 偶尔不达，测试用 `input keyevent` 发字母键；窄终端（约 40 列）底部快捷键提示条按宽度截断。
- **远程慢载入修复（2026-12-22）**：`share-music` 修复客户端等转码期间断开导致的流槽泄漏（`/api/info` 的 `streams` 不再卡在 4 → 不再 429 / `mpv 无法打开该文件`）；Rust 版远程载入 30 s 超时后同一代自动重发 `loadfile` 重试（最多 3 次，`mpv 无法打开该文件` 这类偶发错误隔 300 ms 再试；本地仍单次 4 s 超时），载入超过 3 s 顶栏显示 `正在载入…已等 Ns`。真机实测冷歌载入拍到 `正在载入…已等 3s` 后正常播放（00:03 / 03:35），连按 `n` 快速跳冷歌 `streams` 全程 0、下一首正常开播。**关闭终端不再留后台 mpv（2026-12-22 修）**：Windows 下 mpv 挂在 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 的 Job Object 上，关终端窗口或强杀 `tp` 时由内核一并终止；真实 Windows Terminal 关窗 / 新控制台关窗 / `Stop-Process -Force` 三种关法实测 0 残留（修复前 `tp.exe` 消失而 `mpv.exe` 仍在后台播放）。
- 也可在 Termux 内 `pkg install rust clang mpv ffmpeg` 后原生构建：`sh rust/scripts/termux-build.sh`（等同 `cargo build --release -j 1`；脚本处理 ring 的 cc-rs 调 `<target>-clang` 与无版本三元组问题，自动生成带 API 级别的 clang 包装）。已在 Android 11 / API 30 x86_64 模拟器（AVD `tp30`，WHPX，5 GB RAM）的 Termux 用户态里用 Termux 的 `rust 1.100.1` + `clang 21.1.8` 原生构建通过（2m19s，产物 6,783,088 B，ELF64 x86_64 Android 24）；`--selftest`（默认 AO 列表）6.71–6.75 s 全过、`--ao null` 6.85 s 全过、`--rendertest` 28 组 0 超宽、`--show-config` 为 `{}`。踩坑：直接 `cargo build` 在 Termux 下有两处失败——（1）ring 的 cc-rs 找 `x86_64-linux-android-clang` 不存在（改 `CC_x86_64_linux_android` 指向包装脚本，`AR_x86_64_linux_android=llvm-ar`）；（2）cc-rs 传 `--target=x86_64-linux-android` 无 API 级别，Termux bionic 报 `Unversioned target triples are not supported!`（包装脚本改为 `--target=$(clang -dumpmachine)` 例如 `x86_64-unknown-linux-android24`）；低内存设备要 `-j 1`（3 GB 模拟器并行构建 rustc 被 OOM 杀，5 GB 下 `-j 1` 成功）。已用 WSL + proot + qemu-aarch64-static 模拟 Termux 用户态跑通（mpv 0.42.0 / ffmpeg 9.1）：`--selftest --ao null` 全过（12.66–14.57 s）、`--rendertest` 28 组 0 超宽、PTY 下 TUI 切远程库 221 首并 mpv 远程播放成功（00:03/03:01）。另在 Android API 24 x86_64 模拟器（WHPX + Termux x86_64 包，`build-android.ps1 -Arch x86_64`）实跑通过：`--selftest --ao null` 全过（6.79–6.82 s）、`--rendertest` 28 组 0 超宽、PTY TUI 本地 1 首 → 远程库 221 首 → 远程播放成功；API 24 镜像 Android 音频 AO 不可用，仅 `--ao null` 验证功能。另在 Android 11 / API 30 x86_64 模拟器（AVD `tp30`，3072 MB RAM + 4 核）验证：默认 AO 列表 `aaudio` 初始化成功（`AO: [aaudio] 44100Hz stereo 2ch float`），`--ao=opensles` 也能初始化；`--selftest`（不传 `--ao`，用默认 AO 列表）全过（6.94 s）；PTY 140x40 TUI 远程播放（03:01）后 `q` 退出码 0。**真实手机 Termux（Redmi 2311DRK48C，Android 15 arm64-v8a）已实跑验证**：默认 AO 下 `--selftest` 与 TUI 本地播放通过（`opensles`/`aaudio` 可初始化，AudioTrack 有非零音频数据），Tailscale Android 连接后 MagicDNS 解析 `star` 并从 tailnet `https://star.tail055963.ts.net:8443` 远程切库/播放/下一首/暂停/均衡器面板/`q` 退出全部正常（见上「Termux 真机验证」条），有问题可回退 Node 版（`node player.js`）。真机 Termux 内离线原生构建亦已通过：`sh scripts/termux-build.sh --offline`（rustc 1.100.0 / cargo 1.100.0 / clang 21.1.8）4m08s，产物 6,159,048 B；原生构建版默认 AO 下 `--selftest` 6.94 s 全过、`--rendertest` 28 组 0 超宽。

## 打包分发

```powershell
.\pack-release.ps1          # → dist\term-player-<日期>.zip
```

只装 `player.js` / `lib\` / `test\` / `play.cmd` / `install-tp.cmd` / `README.md` / `LICENSE` /
`CONTRIBUTORS.md` / `docs\`（README 里两张截图的相对路径），
**自动剔除 `config.json`（你的曲库路径与播放进度）和 `meta-cache.json`（本机 ffprobe 缓存）**。
对方装好 Node + mpv（或 ffmpeg）后解压即可用：加上截图整包约 **3.3 MB**，源码部分本身只有约 **60 KB**。

**依赖三样**，都不用装 npm 包：Node.js ≥ 16、mpv、ffmpeg（含 `ffprobe`）。
没装 mpv 也能用，只是没有实时倍速、暂停会多 0.1–0.3 秒静音间隙（见「已知限制」）。

## 按键

| 键 | 作用 |
|---|---|
| `空格` | 播放 / 暂停（还没开始播时，先从选中这首开始） |
| `←` `→` | 快退 / 快进 5 秒 |
| `↑` `↓` 或 `j` `k` | 列表里移动选中 |
| `Enter` | 播放选中项 |
| `n` / `p` | 下一首 / 上一首（按当前播放模式走） |
| `m` / `M` | 切换播放模式：循环 → 单曲 → 随机（`M` 反向） |
| `l` 或 `Esc` | 歌词视图 ⇄ 列表视图 |
| `r` | 本地库 ⇄ 远程库（配了远程库才出现；切过去后树根显示「远程库」） |
| `+` / `-` | 音量：100% 以下 ±5、以上 ±10；上限由 `volumeMax` 决定（默认 200，可到 600），实时生效 |
| `e` | 打开均衡器面板：`↑↓` 选控件、`←→` 调 ±1 dB（±12；限幅器是开/关）、空格总开关、`e`/Esc 关闭。控件 = 前置增益 + 10 段（31Hz–16kHz）+ 低音/高音 + 限幅器；全部实时生效 |
| `<` / `>`（或 `,` `.`） | 倍速：0.5 → 0.75 → 1 → 1.25 → 1.5 → 2 |
| `/` | 搜索：**底部提示条变成输入框**（固定 30 列、光标 `▏`、右侧实时匹配数量），边打边过滤；Enter 确认后提示条最前面仍显示「搜索「关键字」 N 首」，Esc 取消 |
| `g` / `G` | 跳到列表首 / 尾 |
| `PgUp` / `PgDn` | 列表翻页 |
 | `[` / `]` | 切换分类（列表视图**左列**是分类树，歌曲列表按文件夹分组，右列是当前歌词；子文件夹缩进在父分类下面是单独一项） |
 | `q` 或 `Ctrl+C` | 退出 |

## 分类（按文件夹）

曲库按**文件夹**自动分类。按 `l` 进**列表视图**：宽屏是**三列**——左列是**分类树**（`全部` 是根，文件夹嵌套就是树枝），
中间是按文件夹分组的曲目列表，右列从树顶那一行就开始显示当前歌词：

```
 全部 236
 ├─ 纯音乐 42
 ├─ 民谣 44
 ├─ 摇滚 58
 └─ 中V 88
    └─ 眠 4
```

歌词视图不放树（寸土寸金），只在顶栏标出当前分类：`♪ Music  236 首 · 中V\眠`。

树是一行一个分类（纯竖排）：`中V` 下面再建一个小文件夹「眠」，就缩进成 `└─ 眠 4`，而不是把
`中V\眠` 当成一整串路径平铺。兄弟分类依次各占一行，`├─` / `└─` 标出同级里的先后，`│` 连回父分类。选「眠」只放这一个小文件夹里的歌；选「中V」只看**还没分组**、直接放在 `中V` 下的歌——已经放进子文件夹的
只在子文件夹里出现，所以上下选歌不会突然跳进别的目录（父分类标的数是直属数；歌全挪进子文件夹后父分类显示
0 首，但仍留在树里，不会就此消失）。

列表本身也按文件夹分组：每组先画一行组头（`├─ 流行` / `└─ 中V` / `    └─ 眠`，跟顶部树同构），
歌挂在组头下面，每深一层多缩两格；行首序号是**这首歌在当前列表里的第几首**（搜过、筛过之后从 1 数），滚动到后面不会重新从 1 数；时长列始终钉在同一列。
只剩一个分组时（比如已经选中「眠」）不画组头、也不缩进，免得白吃一行。

树太高会挤掉列表，所以分类多到放不下时（超过「终端行数 − 11」，最少 2 行、最多 16 行）
整棵树退回**占满整宽**的一行平铺（只缩在左列里会被截成「全部 236 …」）：

```
  全部 236   ·   纯音乐 42   ·   流行 92   ·   摇滚 58   ·   民谣 44   ·   …
```

`[` / `]` 在「全部」和各分类之间循环切换，切过去列表和播放范围都只剩该分类的曲目，
当前分类反显；正在播放的歌在信息区带 `[分类]` 标签。

分类由扫描结果实时算出，文件夹增删/改名/挪走之后树跟着变；当前分类没了自动退回「全部」。

## 播放模式

按 `m` 在三种模式之间循环（`M` 反向），当前模式显示在底部提示条第 2 项（`m 循环` / `m 单曲` / `m 随机`）。

| 模式 | 一首播完之后 | 手动 `n` |
|---|---|---|
| `循环`（默认） | 回到第一首继续（**范围＝当前列表**：选了某个文件夹就只在这个文件夹里转） | 在最后一首按下会绕回第一首 |
| `单曲` | 重播这一首 | 仍然切到下一首（只有"播完"才重复） |
| `随机` | 从牌堆抽下一首 | 也抽牌堆（往后倒不是上一首，是另一首随机） |

**随机是"洗牌不重复"**，不是每次随机抽一首：

1. 把当前视图（受分类/搜索过滤后）的下标洗一遍，当前这首压到牌堆最底，保证不会立刻重播自己；
2. 每播完一首从牌堆弹一张出来，牌堆空了再重洗 —— 所以一轮之内**不会重复**，158 首就是 158 首不重样；
3. 切分类、搜索、曲库增删都会把牌堆作废重洗（下标已经对不上了）。

模式会记进 `config.json` 的 `playMode`，下次启动沿用；临时改可以用命令行覆盖：

```powershell
node player.js "<你的音乐目录>" --mode shuffle     # 循环 all / 单曲 one / 随机 shuffle
```

## 记住上次听到哪

每次启动会**回到上次那首歌、那个位置**，并沿用上次的音量、倍速、播放模式和视图（歌词 / 列表）。
启动后是**暂停状态**：歌已经载入、停在那个位置，但不会自己出声，**按空格（或 Enter 重播当前）才开始放**。
这样半夜打开不会突然轰一声。顶部会提示一行「上次停在 02:15，从这里接着放」。

这些都存在 `config.json`：

| 键 | 含义 |
|---|---|
| `musicDir` | 默认音乐目录（`--set-dir` 改） |
| `playMode` | `all` / `one` / `shuffle`（旧版本存的 `seq` 会被忽略，自动按 `all` 跑） |
| `volume` / `speed` | 音量、倍速（音量上限由 `volumeMax` 决定，默认 200） |
| `volumeMax` | 音量上限，100–600，默认 200；100 以上是数字增益，会连底噪一起放大 |
| `eqOn` / `eqGains` | 均衡器开关与 10 段增益（dB，±12）；面板里调完自动记住 |
| `eqPreamp` / `eqBass` / `eqTreble` | 前置增益、低音架、高音架（dB，±12） |
| `eqLimit` | 限幅器开关（防大增益削波） |
| `viewMode` | `lyrics` / `list` |
| `dirFilter` | 上次停在哪个分类，下次进来还是它（文件夹被删会自动回到「全部」） |
| `last` | `{ path, position, at }`：上次那首、听到第几秒、什么时候存的 |
| `remoteBase` / `remoteToken` | 远程库地址与 token（`--set-remote` 写；启动后后台抓、按 `r` 切换，不拖慢启动） |
| `remoteBitrate` | 远程转码码率（kbps，64–320）；不写就用服务端的 192k，弱网可设 128 或 96 |

- **写盘时机**：播放中最多每 **10 秒**一次；切歌前、按 `q` 退出时**立刻**写一次——正常退出和崩溃都不会丢。
- **容错**：开头 3 秒内、结尾 5 秒内都记成 `0`（下次从头听）；歌被删/改名了 → 回到第一首，不报错。
- **优先级**：`--start 90` 高于上次进度；`--volume` 高于配置里的音量。
- **忘掉进度**：

```powershell
node player.js --forget        # 只清 last，别的配置不动
```

## 歌词匹配规则

歌词可以在**任意文件夹**，用 `--lyrics` 传，可以传多次。不给的话自动找这些位置：

- 音乐目录本身
- 音乐目录下的 `lyrics` / `Lyrics` / `歌词` / `歌詞` / `lrc`
- 音乐目录**同级**的上述目录

匹配按这个优先级打分，取最高分：

| 分数 | 条件 |
|---|---|
| 100 | 文件名完全一致 |
| 90 | 归一化后一致（去编号 `01.`、去括号内容、去标点空格、忽略大小写）；也包括「只要歌名」对上了：`Song Title-Artist One.mp3` → `Song Title - Artist One & Artist Two-album.lrc` |
| 80 | 命中 LRC 里的 `[ti:标题]` 标签 |
| 40–60 | 互相包含且长度比例 ≥ 0.6 |
| < 40 | 视为不匹配，界面显示"没有匹配到歌词" |

命名规则上做了兼容：`歌名 - 歌手 - 专辑` 会在 `-` / `–` / `—` 处切开（**有没有空格都切**），
同时生成"完整名 / 只要歌名 / 歌名+歌手"三个键去比对，所以歌曲和歌词两边的后缀不一致也能对上。

所以 `01. 测试歌曲一.mp3` 能匹配 `测试歌曲一.lrc`，`测试歌曲二 (Live).flac` 能匹配 `测试歌曲二.lrc`。

支持的特性：

- `[mm:ss.xx]` / `[mm:ss:xx]` / `[mm:ss]` 三种时间格式，一行多个时间戳
- `[offset:+500]` 标签（毫秒，正值表示歌词提前）
- **编码自动识别**：UTF-8（含 BOM）/ UTF-16 / GB18030 都能读，老 GBK 歌词不会乱码
- 只有带时间轴的 `.txt` 才算歌词，纯文本会被跳过

## 文件夹实时更新

用 `fs.watch` 递归监视音乐目录和歌词目录，改动后 400ms 去抖重新扫描：

- 新增歌曲 → 列表立刻多出来
- 删除文件 → 从列表消失；如果删的正是当前播放的，停止播放并提示
- 修改歌词文件 → 重新索引，当前歌没匹配到的话会补匹配

## 界面：进度条与歌词
**进度条**用实心块铺满：

```
 ████████████████████▒─────────────────────────────────── 01:23 / 04:26 ▶  31% 1x  vol 80
```

- 已播部分是实心 `█`（青绿），未播是暗色 `─`，边界那个字符每 350ms 在 `█▓▒` 之间脉动
- 右侧跟已播百分比、播放状态图标（▶ 播放 / ‖ 暂停 / ■ 停止）、**倍速（始终显示，默认 `1x`）**和当前音量
- 宽度不够时自动降档：先去掉 `vol 80`，再只留状态图标和倍速；进度条最短保留 4 格，40 列也不超宽
- 总宽度严格等于分配宽度，不随进度抖动

**歌词高亮**：只高亮**当前正在唱的那一句**（亮青色 195 + 加粗），上下的句子统一暗灰——
不提前高亮下一句，也不做逐字填充。翻页时整块歌词以当前句为中心滚动。

**列表视图是三列的**（终端宽度 ≥ 76 列时）：左边是分类树，中间是按文件夹分组的曲目列表（可滚动、当前曲带 ▶、回车播放），
右边同步显示**正在播放那首歌的歌词**，跟着播放进度滚动。宽度不够时依次退档：56–75 列是两列（树 | 歌曲，歌词去歌词视图看），
<56 列是单列（树在上、列表在下）。
**展开列表不会遮掉进度条**：列表上方始终保留「当前曲目 · 歌手」和进度条两行，跟歌词视图一致。

**列表每行的信息量**：只有「标记 序号 名称」，时长钉在右侧最外 7 列（`DUR_W`）**右对齐**——
它的起点只由列表宽度决定，不随名称长短或歌手长度浮动，所以时间永远在同一条竖线上（`--:--` 与 `03:18` 尾部对齐）。
**歌手只显示在正在播放那一行**（最多 12 列，和名称抢空间时名称优先），其余行只有名称，一屏能多看几首。
顶部「当前曲目 · 歌手 + 进度条」两行仍然完整，正在播的那首在两处都能看到完整信息：

>     25  示例歌曲一                                --:--      ← 只有名称 + 对齐的时长
>  ▶  36  示例歌曲二                       某歌手   04:08      ← 播放行额外带歌手，时长位置不变
>     37  示例歌曲三                                --:--

**刚放进来的新歌也守同一条规则**：`songLabel()` 还没拿到 `meta.title` 时，用文件名清洗后的歌名 ——
去掉前导编号 `01.` 和「- 歌手-专辑」后缀（切分规则和歌词匹配的 `keysOf` 一致：`-` / `–` / `—` 都算分隔，
有没有空格都切）。所以新导入的歌不会把「新导入的歌名 - 某歌手 - 某专辑」整串甩进列表；
列表滚到它、0.5 秒探测完成后自动换成文件里的 `title`。

**底部操作提示条**贴在终端**最后一行**（下面不再留空行），整行铺深灰底（`48;5;236`）做成状态条：
按键名亮青加粗（`38;5;117` + bold），说明文字浅灰（`38;5;250`），一眼能和歌词正文区分开。
窄屏放不下时按**优先级**截断（顺序：空格 → m → ↑↓ → np → <> → ←→ → q → l → [] → +- → / → e），
第 2 项 `m 循环` 会随按键变成 `m 单曲` / `m 随机`，既是快捷键提示也是当前模式显示。
所以 80 列下仍然能看到 `q 退出`；再用 `-1` 列余量，避免贴底行写满整行时在部分终端触发换行滚动。

**刷新率与流畅度**：主循环 **20fps（50ms）**，并用**差分重绘**——只把和上一帧不同的行写到终端
（`ESC[n;1H` 定位 + 清行尾），不是整屏重画。实测：

| 场景 | 每帧写入 | 重绘行 |
|---|---|---|
| 首帧 | 2760 字节 | 全部 |
| 进度推进（前进 2 秒） | ~510 字节 | 4 行（进度条 + 3 行歌词） |
| 跳到另一个歌词段 | ~1870 字节 | 15 行 |
| 画面上什么都没变 | 0 字节 | 无 |

### 歌词区大小

歌词区默认占**可用高度的 70%**（最少 3 行、最多 14 行），上下留白均分，跟着终端大小自动变。想固定行数：

```powershell
node player.js "<你的音乐目录>" --lyrics-lines 8     # 固定 8 行
```

终端字体的**字号**是终端自己的设置，程序改不了——想再大就调终端字号（Windows Terminal 里 `Ctrl+加号`），
程序会自动重新排布行列。

## 资源占用

三处独立开销，都实测过（158 首的库）：

| 场景 | 优化前 | 现在 | 做法 |
|---|---|---|---|
| **启动扫元数据** | 158 个 ffprobe / **1360 ms** / CPU 1047 ms | 首次 40 个 / **262 ms** / CPU 188 ms；之后 **0 个 / 5 ms** | 只探「当前播放 + 可见窗口」；ffprobe 结果落盘，用 `size + mtime` 校验新鲜度 |
| **空闲帧**（暂停、画面不动） | 20fps 一直重算整帧 | **直接跳过渲染**，实测 0.00% CPU | tick 里判断「有变化 / 正在播放 / 消息未过期」才重算 |
| **播放中帧** | 0.24 ms/帧 | 0.24 ms/帧（本来就够快） | 差分重绘，20fps 折合 **0.3–0.5% CPU** |

内存 **RSS 45–54 MB**（复测峰值 47 MB）/ heapUsed 7–8 MB，大头是 Node 自己的运行时；曲库 158 首 + 37 个歌词索引的对象不到 1 MB。
mpv 是独立进程，另有 30–40 MB，暂停时它不占 CPU。

`meta-cache.json`（158 首实测 **≈ 54 KB**）就是那份元数据缓存，结构是 `{ v: 1, files: { 路径 → { size, mtimeMs, meta } } }`：
**删掉不影响使用**，只是下次要把看过的再探一遍；音频文件被改了（重新转码、换码率）会因为 `size/mtime` 变化自动重探。

> 注：Windows 的 `process.cpuUsage` 精度是 15.6 ms 一个刻度，所以百分比只到 ±0.2% 的量级，别把小数点后两位当真。

## 播放后端（只支持 mpv）

现在只有一条路：mpv 走 `--input-ipc-server` 命名管道发 JSON 命令，暂停/seek/倍速/音量/均衡器全部实时，不用重启进程。

| 操作 | 结果（mpv v0.41 实测） |
|---|---|
| 暂停 | success，0.8s 内位置漂移 **0.000s**，**不重启进程** |
| seek | 精确到目标值（109s → 110.15s，含正常播放推进） |
| 倍速 2x | success，1 秒墙钟位置前进 **1.74s**（含插值误差） |
| 音量 / 均衡器 | 实时改，读回一致 |

找不到 mpv 时程序**不会**退到别的播放器，而是直接退出并打印安装命令：

```
Windows:        winget install --id shinchiro.mpv
Debian/Ubuntu:  sudo apt install mpv
Termux:         pkg install mpv
```

也可以用 `--mpv <路径>` 指定可执行文件（mpv.net 同样认）。

> 曾经有一个 ffplay 回退后端：位置靠本地时钟推算，暂停/seek 一律「记位置 → 杀进程 → 重启」，
> 能放但没倍速，每次调音量/均衡器都有一次静音间隙，还让文档和测试长期背着两套行为。
> 2026-11-30 起删除，只保留 mpv。

## 目录结构

```
term-player/
├─ player.js          主程序：参数、状态、播放控制、按键、文件监视、主循环
├─ play.cmd           双击启动
├─ install-tp.cmd     把 "tp" 绑到当前文件夹的 Rust 构建（无构建则退回 Node）；写 tp-node 回退
├─ install-tp-node.cmd 回退：把 "tp" 重新绑回 Node 版（player.js）
├─ install-tp-rs.cmd   旧入口：只把 "tp-rs" 绑到 Rust 构建（tp 现由 install-tp.cmd 管）
├─ pack-release.ps1  打一个不含 config / meta-cache 的 zip 到 dist\（给别人用）
├─ meta-cache.json    ffprobe 元数据缓存（可删；删了下次重探）
├─ config.json        曲库目录 / 播放模式 / 音量 / 倍速 / 视图 / 上次进度（跟着文件夹走）
├─ dist/              `pack-release.ps1` 的输出（可删）
├─ lib/
│  ├─ backend-mpv.js  mpv 后端（命名管道 JSON IPC）
│  ├─ library.js      目录扫描
│  ├─ remote.js       远程库客户端（抓 /api/list、生成带 url 的 song）
│  ├─ paths.js        路径规范化（Windows 大小写不敏感比较）
│  ├─ lyrics.js       LRC 解析、编码回退、跨目录匹配
│  ├─ probe.js        ffprobe 元数据（带缓存）
│  ├─ ui.js           ANSI 渲染、中英混排宽度计算
│  ├─ format.js       曲目显示名 / 歌手 / 信息行（纯函数）
│  ├─ render.js       一帧的构造、差分重绘、进度条、歌词区、列表区
│  ├─ config.js       config.json 读写（原子写）+ 记住听到哪
│  ├─ selftest.js     --rendertest / --selftest 两个非交互自检
│  ├─ toolsearch.js   在 PATH 与常见安装位置里找可执行文件（ffprobe / mpv 共用）
│  ├─ hide-window.ps1 把 mpv.net 的 GUI 窗口藏掉（mpv.exe 无窗口，调用无害）
│  └─ check-window.ps1 数一个进程有几个可见窗口（排障用）
└─ test/              438 项零依赖单元测试 + 格式/匹配/窗口自检
```

## 移动文件夹 / 换机器

**整个 `term-player` 文件夹可以随意移动、改名，甚至换盘符**——代码里所有内部路径都用 `__dirname` 定位
（`config.json`、`lib/hide-window.ps1`），写死的绝对路径只出现在 mpv 的**搜索候选**里（`D:\software\mpv`、
`C:\Program Files\mpv` 等），找不到就退回 PATH 上找，不影响搬动。

搬完只需要重绑一次终端命令（1 秒）：

```powershell
cd <新位置>\term-player
.\install-tp.cmd        # 重写 %USERPROFILE%\.local\bin\tp.cmd，指向新位置
tp                      # 新终端里直接可用
```

实测过三种情况：搬到别的盘、搬到**带空格**的
`...\my folder\term player`、以及搬回原处——每次 `tp` 都跟着打印新位置的配置（用一个 `marker` 字段验证），
搬完不重绑则 `tp` 会报找不到 `rust\target\release\tp.exe`（Node 回退 `tp-node` 会报找不到 `player.js`），重绑即恢复。

`config.json` 跟着文件夹走，所以**默认音乐目录和播放模式不会丢**；键表见「记住上次听到哪」
（`musicDir` / `playMode` / `volume` / `speed` / `viewMode` / `last`）。
不想要这些命令，删掉 `%USERPROFILE%\.local\bin\tp.cmd`（以及可选的 `tp-node.cmd` / `tp-rs.cmd`）即可（不改 PATH、不写注册表）。

**换机器要额外准备**：`mpv.exe`（或用 `--mpv` 指定路径）和 `ffprobe`（PATH 上或 `C:\ffmpeg\bin`）。

## 已知限制

- **歌词覆盖率取决于你放了多少 lrc**：在一个 199 首歌、188 个歌词文件的库上实测，命中 186 首（93.5%；
  184 个精确 + 2 个归一化），未命中 13 首里 11 首是纯音乐，其余是库里确实没有对应歌词，不是匹配失败。
  想看自己库上的情况：`node test/match-report.js "<你的音乐目录>"`

- 需要真实交互终端（Windows Terminal / conhost 均可）；管道或重定向下会拒绝启动，请用 `--selftest`
- 终端必须支持 ANSI 转义（Windows 10+ 默认支持）
- 歌词按**文件名/标题**匹配，不做音频指纹；同名歌曲会命中第一条
- 歌词开头的「歌名 - 歌手」「词：某某」「以下歌词翻译由…」这类噪音会自动剥掉，但只在**文件开头 12 行内**、
  且**剥到第一句真歌词就停**；写在中间的名单、或者不带任何标签的整段说明，仍会当歌词滚出来
- 播放列表是当前目录树的快照，不支持手动排序或拖拽
- 元数据是**按需探**的：列表里还没滚动到的曲目时长显示 `--:--`，滚到附近 0.5 秒内补齐（第一次运行如此；之后走缓存，几乎瞬时就有了）。
  探测连续失败 3 次会显示「读不出元信息」，不再无限重试（坏文件不会让 ffprobe 每 0.5 秒起一次）
- **100% 以上是数字增益**：200% 并不等于「响一倍」，而是把波形整体放大，动态范围小的歌容易削波；300% 以上不建议。需要保险就在均衡器面板里打开限幅器（`alimiter`）
- **没接 Windows MCI**：实测 `mciSendString` 对 mp3 的 open/play/pause/seek 全部可用、位置精确到毫秒、
  暂停零漂移，理论上能给 mp3 做到无间隙暂停/seek；但（1）只覆盖 mp3/wav，本库 72 首 flac 用不了，
  （2）`open` 返回 0 不等于能出声（flac 就是 rc=0 但静音），（3）Node 调 `winmm.dll` 需要 FFI，
  得再挂一个常驻 PowerShell 代理进程。权衡后没做——MCI 只覆盖 mp3/wav，而 mpv 的 IPC 已经能做到实时暂停/seek/倍速，收益抵不上多一个常驻进程。

- **多声道文件会降混成立体声**：mpv 启动参数里带了 `--audio-channels=stereo`。
  原因不是偏好，是必须——库里有 `12 声道 / channel_layout=unknown` 的 ogg，
  mpv 的 WASAPI 输出遇到这种布局会**直接崩溃**（`0xC0000005` 访问违例，`--audio-channels=auto-safe` 也拦不住）。
  实测强制 stereo 后：9 个 ogg 全部可播，mp3/flac/m4a 不受影响。

- **mpv.net 的窗口会被自动藏起来**：它是 GUI 程序，`--no-video --force-window=no` 只关视频、不关它自己的主窗口，
  所以启动后会调用 `lib/hide-window.ps1` 用 `ShowWindow(SW_HIDE)` 把它藏掉，切歌后也会再藏一次。
  实测：进程有 10 个顶层窗口，**可见 0 个**，音频照常（位置持续前进）。mpv.exe 本身无窗口，这个调用对它无害。

## 实测数据（一次快照：2026-11 初，当时库 158 首）

> 下表是那一轮的实测记录（含 1 个 m4a，现在的库已换成 199 首 / 无 m4a）。最新复测数字见交接文档 2.4。

| 项目 | 结果 |
|---|---|
| 扫描 | **158 首**（76 mp3 / 72 flac / 9 ogg / 1 m4a，5.29 GiB / 5.68 GB，6 个顶层目录） |
| 歌词库 | 37 个 lrc（放在一个子目录里，命名是 `歌名 - 歌手-专辑.lrc`） |
| 命中 | **39 首**（37 个 100 分精确 + 2 个 90 分归一化），其余 119 首库里没有歌词 |
| 播放 | 从 5s 起播 1.5s 后 6.38s；seek 109s → 110.04s；暂停 0.8s 漂移 **0.000s** |
| 文件监视 | 增删文件 158 → 159 → 158，自动刷新 |
| 排版 | 100/80/60/40 列 × 歌词/列表两种视图 **全部 0 行超宽**，提示条都贴最后一行（中日混排的长歌名正确截断） |
| 播放模式 | 在真库上验证：循环末首 → 回到第 1 首；单曲播完 → 重播自己；随机连抽 3 首 **不重复** |

## 自检

```powershell
node test/run-tests.js              # 438 项：参数解析/按键/歌词时序/匹配/播放模式/进度记忆/元数据缓存/显示名/渲染宽度/提示条/歌词索引增量/多级分类/分类树/列表分组/三列布局/歌词头部剥离/切歌并发/后端竞态/配置保护/窄屏兜底/远程库/本地远程切换/导出面/远程库懒加载/歌词索引延迟加载/均衡器（10 段 / 前置 / 低音高音 / 限幅）与音量上限/一次性配置写入失败退出码
node player.js "<你的音乐目录>" --selftest   # 扫描、匹配、播放、seek、暂停、文件监视
```

`--selftest` 会真的播放 2 秒（音量 5），并在音乐目录里临时建一个 `__selftest__.mp3` 验证监视，测完自动删除。

## Rust 版（`rust-port` 分支；2026-12-22 起 `tp` 默认）

Node 版的 Rust 移植在 `rust/` 目录，目标是与 Node 版行为一致、共用 `config.json` 与 `meta-cache.json`。**2026-12-22 起 `tp` 命令默认启动 Rust 版**；Node 版（`player.js` + `lib/`）原样保留，`tp-node`（或 `node player.js` / `play.cmd`）可随时回退。
截至 2026-12-22：`cargo test` 100 项通过（Windows；含 27 帧 golden 逐行对齐 Node；Linux/WSL 上 99 项，仅 Windows 专属 Job 回归测试不计），`cargo clippy` 0 警告，`--rendertest` 28 组尺寸 0 超宽，`--selftest` 通过，`--help` 与 `--show-config` 输出与 Node 版逐字节一致；已在 Windows Terminal + pwsh 7 实测 TUI，终端边界自动化（`rust/scripts/test-terminal.py`：非 TTY / Ctrl+C / resize，3/3）连续 4 次通过；WSL Ubuntu 24.04 原生构建与自检/渲染/远程播放也已通过；Android 交叉构建（NDK r27c，`aarch64-linux-android`，`rust/scripts/build-android.ps1`）通过，并在 WSL proot 模拟的 Termux 用户态下跑通 `--selftest --ao null`、`--rendertest` 与远程 TUI 播放；Android API 24 x86_64 模拟器（Termux x86_64 包，`build-android.ps1 -Arch x86_64`）实跑通过 selftest、rendertest 与 TUI 远程播放（`--ao null`）；Android API 30 x86_64 模拟器（`tp30`）实跑默认 AO（`aaudio`/`opensles` 初始化成功）下 selftest 通过、TUI 远程播放并 `q` 退出码 0；同一 API 30 模拟器 Termux 用户态内用 `rust 1.100.1` + `clang 21.1.8` 原生 `cargo build --release -j 1` 通过（`sh rust/scripts/termux-build.sh`，2m19s，6,783,088 B），默认 AO 下 `--selftest` 6.71–6.75s 全过、`--rendertest` 28 组 0 超宽。模拟器 API 30 上经 Android netd DNS 解析主机名访问远程库并播放已验证（10.0.2.2.nip.io）；真实手机 Termux（Redmi 2311DRK48C，Android 15 arm64-v8a）已实跑通过：默认 AO 下 `--selftest`、本地 TUI 播放（AudioTrack 有非零音频数据）、Tailscale Android 连接后 MagicDNS 解析 `star` 并经 tailnet `https://star.tail055963.ts.net:8443` 远程切库/播放/下一首/暂停/均衡器面板/`q` 退出全部正常（见上「Termux 真机验证」条）。性能：`--rendertest 100x30` 中位 75.3ms（Node 136.1ms），峰值 RSS 约 11MB（Node 约 72MB）；真实 TUI 首帧（`rust/scripts/bench-firstframe.py`，ConPTY 140x40，暖 meta-cache 5 次中位）Node 83.0ms / Rust 22.1ms，无缓存首启 Node 104.0ms / Rust 137.8ms。断言对照见 [rust/tests/PARITY.md](rust/tests/PARITY.md)。一次性配置写入失败（写盘失败时退出码 1、不打印成功提示）为 Node 与 Rust 同步修复，并各有回归测试。2026-12-22 远程慢载入修复：`share-music` 流槽泄漏（客户端等转码期间断开后 `streams` 卡在 4 → 429 / `mpv 无法打开该文件`）已修；Rust 远程载入 30 s 超时自动重发 `loadfile` 重试最多 3 次，载入超过 3 s 顶栏显示 `正在载入…已等 Ns`（真机实拍通过）。2026-12-22 关闭终端孤儿 mpv 修复：Windows Job Object（KILL_ON_JOB_CLOSE）绑定 mpv，关闭 Windows Terminal 窗口、关闭控制台窗口或 `Stop-Process -Force` 强杀 tp 后均无残留 mpv（修复前 tp 消失而 mpv 继续后台播放）。

```powershell
cd rust
cargo build --release
.\target\release\tp.exe "<你的音乐目录>"
```

切换 / 重绑命令：在仓库根目录运行 `install-tp.cmd`（`tp` → `rust\target\release\tp.exe`，并写 `tp-node` 回退；Rust 尚未构建时自动退回 Node）。只想让 `tp` 暂时用 Node：直接敲 `tp-node`，或运行 `install-tp-node.cmd` 把 `tp` 改回 `node player.js`；`tp-rs` 仍是 Rust 别名（旧的 `install-tp-rs.cmd` 只重绑 `tp-rs`）。打包 Rust 版（单 exe + README/LICENSE + 截图）：

```powershell
powershell -ExecutionPolicy Bypass -File rust\scripts\pack-release.ps1 [-NoDocs] [-Build]
```

详见 [rust/README.md](rust/README.md) 与 [rust/PLAN.md](rust/PLAN.md)。

## 开发方式

本项目由 **WZDSGLXDG** 与 **AI 编程助手「墨」（Claude）** 协作完成。

| 角色 | 负责 |
|---|---|
| **WZDSGLXDG**（作者） | 需求与功能取舍、交互设计、技术约束（零 npm 依赖）、验收标准、发布决策，以及全部代码的审阅 |
| **AI 编程助手「墨」**（实现者） | 代码实现与重构、缺陷排查与修复、测试补强、文档整理 |

具体到开源前的这一轮整理：`player.js` 从 1471 行重构为 871 行（拆出 `lib/render.js`、`lib/config.js`、`lib/selftest.js`、`lib/format.js`、`lib/toolsearch.js`），定位并修复 16 处缺陷（其中 3 处会导致配置丢失、播放器卡死假象或启动即崩），单元测试从 166 项增至 181 项（现已到 343 项），并补齐发布所需的 `.gitignore`、`LICENSE` 与界面预览。

所有提交均经作者审阅后发布；版权与维护责任归作者。

## 许可证

[MIT](LICENSE) © 2026 WZDSGLXDG
