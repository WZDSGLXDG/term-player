# 终端音乐播放器（term-player）

终端里的 TUI 音乐播放器，Rust 单文件可执行（Windows x64；Linux 可源码构建；Android 有 aarch64 / Termux 版）。
播放引擎**只走 mpv**（Windows 命名管道 / 其它平台 Unix socket 的 JSON IPC：暂停、seek、音量、倍速、均衡器全部实时），
元数据走 `ffprobe`，歌词读本地 `.lrc` 或远程库；不需要 Node.js、不需要 npm。

> 2026-12-22 起 `tp` 默认启动 Rust 版；2026-12-23 清理了旧的 Node 实现（`player.js` + `lib/`、Node 测试与回退脚本）。
> Node 版只留在 git 历史（重写前的旧提交）里作参考；2026-12-23 已把 `rust-port` 合并进 `main`，两个分支都是同一份 Rust 单版本实现。

![term-player 列表视图：左列分类树、中间按文件夹分组的歌曲、右列当前歌词](docs/screenshot-list.png)

![term-player 歌词视图：逐行高亮、当前句加粗、进度条与时间在同一行](docs/screenshot-lyrics.png)

![term-player 均衡器面板：前置增益 + 10 段频段 + 低音/高音 + 限幅器](docs/screenshot-eq.png)

> 上面三张是实际运行截图（作者本地曲库 222 首）：列表视图 / 歌词视图 / 均衡器面板。
> 想看自己终端的版式，可以跑 `tp --rendertest`（打印一帧并检查有没有超宽行）。

## 功能

- **歌词**：本地 `.lrc`，逐行高亮 + 自动居中滚动，支持 `[offset:]`、GBK/UTF-16 编码回退、跨目录模糊匹配；自动剥掉开头的歌名/词曲名单行
- **播放控制**：空格暂停/继续、`←→` 快退快进 5 秒、`<>` 倍速、`+-` 音量 —— mpv 后端下全部实时生效
- **均衡器**：按 `e` 打开面板，10 段（31 / 62 / 125 / 250 / 500 / 1k / 2k / 4k / 8k / 16k）+ 前置增益 + 低音/高音架 + 限幅器；增益 ±12 dB，空格总开关，全部实时生效
- **曲库**：递归扫描、按文件夹自动分类、`/` 实时搜索
- **播放模式**：列表循环 / 单曲循环 / 随机洗牌（洗牌不重复自己）
- **歌单（.m3u8 文件，程序只读）**：歌单就是你放在 `<配置目录>/playlists/*.m3u8` 里的文件——新建 / 改名 / 删除 / 增删歌曲都在程序外改文件（记事本或别的播放器都行），程序里不提供管理界面。左栏**上半是分类树、下半是歌单列表**，按 `[` `]` 一路循环：全部 → 各分类 → 各歌单 → 回全部；停在歌单即进入它（切歌 / 随机 / 搜索只在歌单内，`Esc` 回曲库）。进入歌单后按 `q` 退出，下次打开会回到上次那张歌单（见下文「歌单（.m3u8 文件）」）。
- **记忆**：上次听到哪首、第几秒、音量、倍速、视图，下次打开**停在暂停状态**等你按空格
- **实时监视**：曲库增删歌曲自动刷新，歌词文件改动自动重载
- **两种视图**：`l` 在歌词视图与列表视图间切换；列表视图默认三列（分类树 + 歌单 | 歌曲 | 歌词），窄屏自动退成两列、单列
- **远程库**：可选连 `share-music` 服务（Tailscale 内网），把另一台机器的曲库当本地库翻；按 `r` 切换本地/远程
- **单文件可执行**：运行时只需要 `mpv` 与 `ffprobe`；配置、缓存都是普通 JSON，跟着文件夹走

## 依赖

| 需要 | 说明 |
|---|---|
| `mpv` | 必须。Windows 上自动找 PATH、`D:\software\mpv`、`C:\Program Files\mpv`、`D:\software\mpv.net`、`C:\Program Files\mpv.net` 等；也可以用 `--mpv <路径>` 指定。Linux / Termux 上是 PATH 里的 `mpv`（IPC 走 unix socket） |
| `ffmpeg` / `ffprobe` | 读时长、格式、标签等元数据；PATH 上或 `C:\ffmpeg\bin` 里 |
| Rust ≥ 1.99（仅源码构建） | 开发机工具链；直接下载发行 zip 不需要 |

## 第一次使用

1. 装好 **mpv** 和 **ffmpeg**（含 `ffprobe`）。没装 mpv 会直接提示安装命令。
2. 解压发行包（`term-player-rs-<日期>.zip`）后，在解压目录里运行一次，把曲库记进 `config.json`：

   ```powershell
   .\tp.exe "<你的音乐目录>" --set-dir "<你的音乐目录>"
   .\tp.exe
   ```

   或者在仓库里从源码构建：

   ```powershell
   cd rust
   cargo build --release
   .\target\release\tp.exe "<你的音乐目录>" --set-dir "<你的音乐目录>"
   ```

3. 想随时在终端敲 `tp`：在仓库根目录运行一次 `install-tp.cmd`。它把 `tp` 绑到本仓库的 `rust\target\release\tp.exe`（只写 `%USERPROFILE%\.local\bin\tp.cmd`，不改 PATH、不写注册表，并顺手清掉旧版留下的 `tp-node.cmd` / `tp-rs.cmd`）。之后任意终端敲 `tp` 即可。找不到 Rust 构建时它会报错并提示先 `cd rust && cargo build --release`。

> `config.json` 里是你的曲库路径与播放进度，`meta-cache.json` 是本机 ffprobe 缓存；**分发/打包时不要带上它们**（打包脚本本身只装 exe + README + LICENSE + 截图）。
> 配置目录规则：优先环境变量 `TP_CONFIG_DIR`；否则在仓库里开发构建的 exe 会自动向上找到仓库根（含 `rust/Cargo.toml` 的目录）；发行包 / 便携目录 / Termux 则用 exe 所在目录。

## 用法

```powershell
$Music = "<你的音乐目录>"     # ← 换成你自己的曲库目录（下面所有命令都用这个变量）
tp "$Music"                                                    # 递归扫描并播放
tp "$Music" --lyrics "<歌词目录>" --lyrics "<另一个歌词目录>"   # 歌词在别的文件夹
tp "$Music" --no-recursive --volume 60                         # 只看当前层，音量 60
tp "$Music" --start 90                                         # 从第 90 秒开始
tp "$Music" --mode shuffle                                     # 播放模式：all / one / shuffle
tp "$Music" --mpv "<mpv.exe 路径>"                             # 指定 mpv 可执行文件
tp "$Music" --lyrics-lines 8                                   # 歌词固定 8 行
tp --set-dir "$Music"                                          # 记住默认目录（以后直接 tp）
tp                                                             # 直接用默认目录启动
tp --show-config                                               # 看当前保存的配置
tp --help                                                      # 全部参数和按键说明
tp --forget                                                    # 忘掉上次播放进度（其它配置不变）
```

常用选项：

| 选项 | 作用 |
|---|---|
| `--mode <all\|one\|shuffle>` / `-m` | 启动时播放模式（循环 / 单曲 / 随机） |
| `--volume <0-600>` / `-v`、`--volume-max <100-600>` | 音量与上限（100 以上是数字增益，默认上限 200） |
| `--eq on\|off`、`--eq-gains <10 个数>`、`--eq-preamp/--eq-bass/--eq-treble <dB>`、`--eq-limit` | 启动时的均衡器状态；运行中按 `e` 调 |
| `--remote <URL>`、`--remote-token <token>`、`--remote-bitrate <kbps>`、`--no-remote-mp3` | 临时连远程库 / 调码率 / 拉原文件 |
| `--set-remote <URL>` + `--remote-token <token>` | 把远程库记进配置 |
| `--selftest`、`--rendertest` | 非交互自检 / 打印一帧并检查排版 |

**默认音乐目录随时能改，不用重装、不用改代码**：

- `tp --set-dir "<新目录>"` —— 改一次就记住；
- 直接编辑 `config.json` 的 `musicDir`（文件里别的键不影响）；
- 临时换个库：`tp "<另一个库目录>"`，只对这次运行生效，不覆盖默认值。

## 远程库（不下载也能听另一台机器上的曲库）

配合 `share-music` 这类只读点播服务，term-player 可以直接把远端曲库当本地库翻：

```powershell
tp --set-remote https://star.tail055963.ts.net:8443 --remote-token <token>   # 记进配置，以后直接运行 tp
tp --remote https://star.tail055963.ts.net:8443 --remote-token <token>       # 只想临时连一次
```

- 配好之后直接运行 `tp`：**启动不等网络**——本地库立刻出来，远程列表在后台抓；按 `r` 时如果还没抓完，会先显示「正在连接远程库…」，抓完自动切过去（分类树根节点会变成「远程库」）。
- 目录树、搜索都走服务端 `/api/list`；播放时 mpv 直接拉 `/media?...&mp3=1` 的转码流（默认服务端 192k），省流量、起播快，也能拖进度（服务端会先转成完整文件再按 Range 发）。
  第一次播放某首歌时服务端要先把整首转成 mp3，可能要等几秒（客户端远程载入单次等 30 秒，本地文件 4 秒）；同一首再播走缓存，几乎瞬开。
- **慢载入 / 偶发失败**：远程载入 30 秒没等到会自动重发 `loadfile` 重试（同一代最多 3 次，`mpv 无法打开该文件` 这类偶发错误隔 300 毫秒再试）；载入超过 3 秒顶栏会显示 `正在载入…已等 Ns`。
- 远端歌曲没有本地元数据：信息行显示「远程库 · 无本地元数据」，时长列显示文件大小（不逐首探测）。歌词会向服务端 `GET /api/lyrics?path=...` 要一次；有就正常滚动，没有就显示「远程库没有歌词」，同一首只问一次。`l` / 分类 / 搜索 / 随机播放照常。
- 想听无损原文件（费流量）：`--no-remote-mp3`。
- 网络不稳、老是缓冲时：mpv 对网络流会先攒 2 秒、最多读到 30 秒；还不够就降码率 —— `--remote-bitrate 128`（或 `96`），服务端按码率单独转码缓存，192k 那份不受影响。
- 连不上时只在按 `r` 时提示「连不上远程库：…」，本地库照常能用；不想保留远程配置就删掉 `config.json` 里的 `remoteBase` / `remoteToken`。

## 手机 / Termux

Android 版是同一个 Rust 程序的 aarch64 构建（`term-player-android-arm64-<日期>.zip`，含 `tp`、`README.md`、`LICENSE`、`README-termux.txt`），由 `rust/scripts/build-android.ps1` 交叉编译、`rust/scripts/pack-android.ps1` 打包。把 zip 传到手机后在 Termux 里：

```sh
pkg install mpv ffmpeg
mkdir -p ~/.local/bin && cp tp ~/.local/bin/tp && chmod +x ~/.local/bin/tp
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc   # 若 ~/.local/bin 不在 PATH
tp --set-remote https://star.tail055963.ts.net:8443 --remote-token <token>
tp
```

- Android/Termux 下 IPC socket 放 `$PREFIX/tmp`（不可用时退回临时目录）；默认音频输出 `--ao=aaudio,opensles,audiotrack,pulse`（可按需 `--ao`）；IPC 连接重试 90 次（其它平台 50 次）。
- 配置默认存在 `tp` 所在目录（或 `TP_CONFIG_DIR` 指定）；手机只连远程库即可，不需要本地音乐目录。
- 手机要能访问远端：装 Tailscale 的 Android 客户端并登录同一 tailnet（Termux 的流量会跟着 VPN 走），`ping star` / `curl -sI https://star.tail055963.ts.net:8443/api/info` 能通即可。
- 没声音：`mpv --ao=help` 看可用输出，然后用 `--ao aaudio`（或 `opensles`）试。
- 长时间听建议先 `termux-wake-lock`，退出时 `termux-wake-unlock`；窄终端（约 40 列）底部快捷键条按宽度截断。
- 也可在 Termux 内原生构建：`pkg install rust clang mpv ffmpeg` 后 `sh rust/scripts/termux-build.sh`（脚本自动生成带 API 级别的 clang 包装并 `cargo build --release -j 1`，低内存设备建议 `TP_BUILD_JOBS=1`）。

**已验证的平台**（2026-12-20 ~ 12-22）：

- Windows 10（19045）+ Windows Terminal / PowerShell 7：真实 TUI、`--selftest`（真实库 222 首，约 7 秒）、`--rendertest` 28 组尺寸 0 超宽、终端边界（非 TTY / Ctrl+C / resize / 播放中退出无残留）自动化 4/4。
- WSL Ubuntu 24.04 原生构建：`cargo test` 全过、自检 / 渲染 / 远程播放通过。
- Android 模拟器（API 24 x86_64 / API 30 x86_64）与 WSL proot Termux 用户态：交叉与原生构建、`--ao null` 及默认 AO、`--selftest`、渲染、TUI 远程播放通过。
- **真实手机 Termux**（Redmi 2311DRK48C，Android 15 / arm64-v8a）：默认 AO 下 `--selftest` 全过、本地 TUI 播放（`opensles` / `aaudio` 可初始化，AudioTrack 有非零音频数据）、Tailscale 连接后 MagicDNS 解析 `star` 并远程切库 / 播放 / 下一首 / 暂停 / 均衡器 / `q` 退出全部正常；真机 Termux 内离线原生构建 4m08s 通过，原生构建版 `--selftest` 全过。
- 仍未在真机验证的角落：Android 真机的多声道 / 高速率切歌压力测试、非 Tailscale 网络环境。

## 打包分发

```powershell
powershell -ExecutionPolicy Bypass -File rust\scripts\pack-release.ps1          # → dist\term-player-rs-<日期>.zip
powershell -ExecutionPolicy Bypass -File rust\scripts\pack-release.ps1 -NoDocs  # 仅 exe + README/LICENSE
powershell -ExecutionPolicy Bypass -File rust\scripts\pack-android.ps1          # → dist\term-player-android-arm64-<日期>.zip
```

- `-Build` 会先跑 `cargo build --release --locked`（Android 用 `-Build` 调 `build-android.ps1`），否则要求产物已存在。
- 发行包只含 `tp.exe`（或 Android 的 `tp`）、`README.md`、`LICENSE`、`docs/` 截图（`-NoDocs` 不含截图），**不含** `config.json` / `meta-cache.json` / `dist` 等本机数据。
- 发布到 GitHub Releases：`pwsh -File rust\scripts\release.ps1 -Tag v2027.01.01`（自动构建、打包、打 tag、建 Release；资产固定名 `term-player-rs-win-x64.zip` / `term-player-android-arm64.zip` + `SHA256SUMS.txt`）。朋友端 `friend-setup.ps1` 永远从 `releases/latest/download/term-player-rs-win-x64.zip` 取最新版，发新版后他们重跑脚本即可；完整流程见 `rust/README.md`「发布」。当前 Latest = `v2027.01.01`（2027-01-01）。

## 按键

| 键 | 作用 |
|---|---|
| `空格` | 播放 / 暂停（还没开始播时，先从选中这首开始） |
| `←` `→` | 快退 / 快进 5 秒 |
| `↑` `↓` 或 `j` `k` | 列表里移动选中 |
| `Enter` | 播放选中项 |
| `n` / `p` | 下一首 / 上一首（按当前播放模式走） |
| `m` / `M` | 切换播放模式：循环 → 单曲 → 随机（`M` 反向） |
| `l` 或 `Esc` | 歌词视图 ⇄ 列表视图（在歌单里按 `Esc` 是退出歌单回曲库） |
| `r` | 本地库 ⇄ 远程库（配了远程库才出现；切过去后树根显示「远程库」） |
| `+` / `-` | 音量：100% 以下 ±5、以上 ±10；上限由 `volumeMax` 决定（默认 200，可到 600），实时生效 |
| `e` | 打开均衡器面板：`↑↓` 选控件、`←→` 调 ±1 dB（±12；限幅器是开/关）、空格总开关、`e`/Esc 关闭。控件 = 前置增益 + 10 段（31Hz–16kHz）+ 低音/高音 + 限幅器；全部实时生效 |
| `<` / `>`（或 `,` `.`） | 倍速：0.5 → 0.75 → 1 → 1.25 → 1.5 → 2 |
| `/` | 搜索：**底部提示条变成输入框**，边打边过滤；Enter 确认后提示条最前面显示「搜索「关键字」 N 首」，Esc 取消 |
| `g` / `G` | 跳到列表首 / 尾 |
| `[` / `]` | 左栏一路循环：全部 → 各分类 → 各歌单 → 回全部（停在分类 = 曲库对应分类；停在歌单 = 进入该歌单） |
| `PgUp` / `PgDn` | 列表翻页 |
| `q` 或 `Ctrl+C` | 退出 |

## 歌单（.m3u8 文件，程序只读）

歌单直接存成标准 `.m3u8` 文件，放在**配置目录的 `playlists\` 子目录**里（默认即 `term-player\playlists\`；便携 zip 或其它配置目录同理，与 `config.json` 同级；已加进 `.gitignore`，不进仓库）。**文件名（不含 `.m3u8`）就是歌单名**，用别的播放器或记事本也能查看 / 编辑 / 分享。

**歌单完全在程序外维护**：新建、改名、删除、增删歌曲都直接用记事本（或别的播放器）改 `playlists\` 里的 `.m3u8`；程序只负责读取和播放，**不会创建 / 修改 / 删除任何歌单文件**。

### 在左栏里选歌单

- 左栏**上半是分类树、下半是歌单列表**（有歌单时才出现；标题 ` 歌单 N 个`，每个一行如 ` 常听 3 首`），两块一直同屏显示。
- 按 `[` / `]` 在左栏里**一路循环**：`全部 → 分类树各节点 → 歌单 1 → 歌单 2 → … → 全部`（`[` 反向）。每次切换前都会重新读一遍 `playlists\`，所以外面刚改过的歌单 / 新加的 `.m3u8` 立刻生效。
- 停在**分类**上 = 曲库视图（只看该分类，见下文「分类」）；当前分类蓝色高亮，歌单不亮。
- 停在**歌单**上 = 进入歌单作用域：当前歌单蓝色高亮、分类树中的高亮消失；第一行变成 `♪ 歌单  常听 · 3 首`，列表头 `歌单 · 常听 · 3 首`，中栏按 `.m3u8` 里的顺序平铺（不按文件夹分组、无组头），右栏仍是歌词；切歌 / 自动切歌 / 随机 / 搜索都只在这张歌单里。
- 歌单里按 `Esc` 回到曲库（原来的分类过滤保留）；`q` 退出时若正在歌单里，下次打开会直接回到那张歌单（记在 `config.json` 的 `playlist` 字段，提示「已恢复上次的歌单」）；按 `Esc` 回曲库或按 `[` `]` 切到分类后即清掉；歌单文件被删 / 改名时安静地留在曲库。
- `r` 在歌单里会先退出歌单，再按原来的逻辑切本地 / 远程库。
- 歌单多到一屏放不下时自动开小窗（围绕当前歌单），标题显示 ` 歌单 N 个 · 当前/总数`；窄屏同样按两列 / 单列退档（分类树 + 歌单在上，列表在下）。

### 文件格式

```m3u8
#EXTM3U
#EXTINF:-1,洛天依 - 迷鸟
D:\glx\Music\中V\眠\迷鸟 - 洛天依-.mp3
#EXTINF:-1,独角
tp://remote/%E7%BA%AF%E9%9F%B3%E4%B9%90/...
```

- **本地歌**写绝对路径（别的播放器可直接打开）；**远程库的歌**写 `tp://remote/<百分号编码的相对路径>`（不会写带 token 的流地址）。同一个歌单里本地、远程条目可以混放；播放时本地条目在本地曲库里找，远程条目在远程曲库里按相对路径对，对不上就跳过并提示「N 首找不到」，条目原样保留不丢。
- 读取时比较宽容：UTF-8（有 / 无 BOM）、UTF-16LE、相对路径（相对 `playlists\` 或本地曲库根）、旧机器导出的绝对路径（路径变了按唯一文件名兜底找）；`#EXTINF` 的显示名缺失时用文件名。
- 在程序外改完 `.m3u8` 后，按一下 `[` 或 `]`（或重启 `tp`）即会重新读取。
- 删除歌单只要删 `playlists\` 里那个 `.m3u8` 文件，不会删歌。

## 分类（按文件夹）

曲库按**文件夹**自动分类。按 `l` 进**列表视图**：宽屏是**三列**——左列是**分类树**（`全部` 是根，文件夹嵌套就是树枝），中间是按文件夹分组的曲目列表，右列从树顶那一行就开始显示当前歌词：

```
 全部 222
 ├─ 纯音乐 12
 ├─ 其他 9
 ├─ 日V 19
 └─ 中V 139
    └─ 眠 43
```

歌词视图不放树，只在顶栏标出当前分类：`♪ Music  222 首 · 中V\眠`。

树是一行一个分类（纯竖排）：`中V` 下面再建一个小文件夹「眠」，就缩进成 `└─ 眠 43`，而不是把 `中V\眠` 当成一整串路径平铺。选「眠」只放这一个小文件夹里的歌；选「中V」只看**还没分组**、直接放在 `中V` 下的歌——已经放进子文件夹的只在子文件夹里出现（父分类标的数是直属数；歌全挪进子文件夹后父分类显示 0 首，但仍留在树里）。

列表本身也按文件夹分组：每组先画一行组头（`├─ 流行` / `└─ 中V` / `    └─ 眠`，跟顶部树同构），歌挂在组头下面，每深一层多缩两格；行首序号是**这首歌在当前列表里的第几首**（搜过、筛过之后从 1 数），滚动到后面不会重新从 1 数；时长列始终钉在同一列。只剩一个分组时（比如已经选中「眠」）不画组头、也不缩进。

树太高会挤掉列表，所以分类多到放不下时（超过「终端行数 − 11」，最少 2 行、最多 16 行）整棵树退回占满整宽的一行平铺。`[` / `]` 在「全部」和各分类之间循环切换，切过去列表和播放范围都只剩该分类的曲目，当前分类反显；正在播放的歌在信息区带 `[分类]` 标签。分类由扫描结果实时算出，当前分类没了自动退回「全部」。

## 播放模式

按 `m` 在三种模式之间循环（`M` 反向），当前模式显示在底部提示条第 2 项（`m 循环` / `m 单曲` / `m 随机`）。

| 模式 | 一首播完之后 | 手动 `n` |
|---|---|---|
| `循环`（默认） | 回到第一首继续（**范围＝当前列表**：选了某个文件夹就只在这个文件夹里转） | 在最后一首按下会绕回第一首 |
| `单曲` | 重播这一首 | 仍然切到下一首（只有"播完"才重复） |
| `随机` | 从牌堆抽下一首 | 也抽牌堆（往后倒不是上一首，是另一首随机） |

**随机是"洗牌不重复"**：把当前视图（受分类/搜索过滤后）的下标洗一遍，当前这首压到牌堆最底，保证不会立刻重播自己；每播完一首从牌堆弹一张，牌堆空了再重洗；切分类、搜索、曲库增删都会把牌堆作废重洗。模式记进 `config.json` 的 `playMode`，命令行可用 `--mode shuffle`（`all` / `one` / `shuffle`）临时覆盖。

## 记住上次听到哪

每次启动会**回到上次那首歌、那个位置**，并沿用上次的音量、倍速、播放模式和视图。启动后是**暂停状态**：歌已经载入、停在那个位置，但不会自己出声，**按空格（或 Enter 重播当前）才开始放**。顶部会提示一行「上次停在 02:15，从这里接着放」。

| 键 | 含义 |
|---|---|
| `musicDir` | 默认音乐目录（`--set-dir` 改） |
| `playMode` | `all` / `one` / `shuffle` |
| `volume` / `speed` | 音量、倍速（音量上限由 `volumeMax` 决定，默认 200） |
| `volumeMax` | 音量上限，100–600，默认 200；100 以上是数字增益，会连底噪一起放大 |
| `eqOn` / `eqGains` | 均衡器开关与 10 段增益（dB，±12） |
| `eqPreamp` / `eqBass` / `eqTreble` | 前置增益、低音架、高音架（dB，±12） |
| `eqLimit` | 限幅器开关（防大增益削波） |
| `viewMode` | `lyrics` / `list` |
| `playlist` | 上次所在的歌单名（在歌单里按 `q` 退出后，下次打开自动回到这张歌单；`Esc` 回曲库或按 `[` `]` 切到分类后写回 `null`；歌单不存在则自动留在曲库） |
| `dirFilter` | 上次停在哪个分类，下次进来还是它（文件夹被删会自动回到「全部」） |
| `last` | `{ path, position, at }`：上次那首、听到第几秒、什么时候存的 |
| `remoteBase` / `remoteToken` | 远程库地址与 token（`--set-remote` 写；启动后后台抓、按 `r` 切换，不拖慢启动） |
| `remoteBitrate` | 远程转码码率（kbps，64–320）；不写就用服务端的 192k，弱网可设 128 或 96 |

- **写盘时机**：播放中最多每 **10 秒**一次；切歌前、按 `q` 退出时**立刻**写一次。
- **容错**：开头 3 秒内、结尾 5 秒内都记成 `0`（下次从头听）；歌被删/改名了 → 回到第一首，不报错。配置文件损坏或写盘失败时不会拿空配置覆盖原文件。
- **优先级**：`--start 90` 高于上次进度；`--volume` 高于配置里的音量。

## 歌词匹配规则

歌词可以在**任意文件夹**，用 `--lyrics` 传，可以传多次。不给的话自动找这些位置：音乐目录本身；音乐目录下的 `lyrics` / `Lyrics` / `歌词` / `歌詞` / `lrc`；音乐目录**同级**的上述目录。

匹配按优先级打分，取最高分：文件名完全一致 100；归一化后一致 90（去编号 `01.`、去括号内容、去标点空格、忽略大小写；也包括「只要歌名」对上）；命中 LRC 里的 `[ti:标题]` 标签 80；互相包含且长度比例 ≥ 0.6 得 40–60；< 40 视为不匹配。命名规则兼容 `歌名 - 歌手 - 专辑`（`-` / `–` / `—` 处都切，有没有空格都切），同时生成「完整名 / 只要歌名 / 歌名+歌手」三个键去比对。

支持 `[mm:ss.xx]` / `[mm:ss:xx]` / `[mm:ss]` 三种时间格式（一行多个时间戳）、`[offset:+500]`、UTF-8（含 BOM）/ UTF-16 / GB18030 自动识别；只有带时间轴的 `.txt` 才算歌词。

## 文件夹实时更新

用轮询代替 `fs.watch`（跨平台一致，也便于测试）：曲库约每 0.8 秒、歌词索引约每 1.2 秒检查一次。新增歌曲 → 列表立刻多出来；删除文件 → 从列表消失，如果删的正是当前播放的，停止播放并提示；修改歌词文件 → 重新索引并补匹配。当前曲库所在的 `config.json` 与 `meta-cache.json` 永远不被写进发行包。

## 界面：进度条与歌词

**进度条**用实心块铺满：已播部分是实心 `█`（青绿），未播是暗色 `─`，边界那个字符每 350ms 在 `█▓▒` 之间脉动；右侧跟已播百分比、播放状态图标（▶ 播放 / ‖ 暂停 / ■ 停止）、**倍速（始终显示，默认 `1x`）**和当前音量。宽度不够时自动降档：先去掉 `vol 80`，再只留状态图标和倍速；进度条最短保留 4 格，40 列也不超宽。

**歌词高亮**：只高亮**当前正在唱的那一句**（亮青色 + 加粗），上下统一暗灰；翻页时整块以当前句为中心滚动。歌词区默认占可用高度的 70%（最少 3 行、最多 14 行），可用 `--lyrics-lines` 固定。

**列表视图三列**（终端宽度 ≥ 76 列）：左列上半是分类树、下半是歌单列表（见「歌单」），中间按文件夹分组的曲目列表（可滚动、当前曲带 ▶、回车播放），右列同步显示正在播放那首歌的歌词。宽度不够时依次退档：56–75 列两列（左栏 | 歌曲），< 56 列单列（左栏在上、列表在下）。列表上方始终保留「当前曲目 · 歌手」和进度条两行。**在歌单里**：左栏照旧上半分类树（不高亮）、下半歌单列表（当前歌单蓝色高亮）；中栏按 `.m3u8` 顺序平铺，退档规则相同。

**列表每行**：只有「标记 序号 名称」，时长钉在最右 7 列右对齐（`--:--` 与 `03:18` 尾部对齐）；歌手只显示在正在播放那一行（最多 12 列）。**底部操作提示条**贴最后一行、深灰底，按键名亮青加粗；窄屏按优先级截断（空格 → m → ↑↓ → np → <> → ←→ → q → l → r → [] → +- → / → e → Esc），第 2 项 `m 循环` 随模式变成 `m 单曲` / `m 随机`。`[]` 的说明在有歌单时是 `分类/歌单`、没有歌单时与旧版一样只写 `分类`；底栏没有 `b` / `a` / `x` 这些管理键了，在歌单里只多一项 `Esc 回曲库`。提示条始终显示；搜索框和均衡器面板显示各自的上下文提示。

**刷新率**：主循环 20fps（50ms），**差分重绘**——只把和上一帧不同的行写到终端。空闲（暂停、无消息）时直接跳过渲染。

## 资源占用与性能

Rust 版实测（Windows 10 19045，`D:\glx\Music` 221 首，2026-12-20 快照）：

| 项目 | 结果 |
|---|---|
| `--help` 冷启动 | Rust 30.1 ms（Node 版同机 61.8 ms） |
| `--rendertest 100x30` | Rust 75.3 ms（Node 136.1 ms） |
| 峰值 RSS | Rust 约 11 MB（Node 约 72 MB；mpv 是独立进程，另有 30–40 MB） |
| 真实 TUI 首帧（ConPTY 140x40，暖 meta-cache 5 次中位） | Rust 22.1 ms（Node 83.0 ms）；无缓存首启 Rust 137.8 ms（首帧前同步探测可见行） |
| 空闲 CPU | 暂停/画面不动时跳过渲染，≈0% |

`meta-cache.json`（222 首约 80 KB）是 ffprobe 元数据缓存，结构 `{ v: 1, files: { 路径 → { size, mtimeMs, meta } } }`：**删掉不影响使用**，只是下次要重新探；音频文件被改（重新转码、换码率）会因 `size/mtime` 变化自动重探。

## 播放后端（只支持 mpv）

mpv 走 `--input-ipc-server`（Windows 命名管道；其它平台 Unix socket）发 JSON 命令，暂停 / seek / 倍速 / 音量 / 均衡器全部实时，不用重启进程：暂停 0.8 秒内位置漂移 **0.000s**；seek 精确到目标值；2x 倍速 1 秒墙钟位置前进约 2.0 秒；音量 / 均衡器实时改、读回一致。多声道文件会降混成立体声（`--audio-channels=stereo`；否则部分 12 声道 ogg 在 WASAPI 下会让 mpv 崩溃）。

找不到 mpv 时程序不会退到别的播放器，而是直接退出并打印安装命令：

```
Windows:        winget install --id shinchiro.mpv
Debian/Ubuntu:  sudo apt install mpv
Termux:         pkg install mpv
```

**关闭终端不会留下后台 mpv（2026-12-22 修）**：Windows 下 mpv 子进程挂在 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 的 Job Object 上，关 Windows Terminal 窗口、关控制台窗口或强杀 `tp` 时由内核一并终止（修复前 `tp.exe` 消失而 `mpv.exe` 继续在后台播放，新开终端也控制不了）。远程载入失败自动重试与「正在载入…已等 Ns」提示见「远程库」一节。

## 目录结构

```
term-player/
├─ README.md                 用户文档（本文件）
├─ install-tp.cmd            把 "tp" 绑到本仓库的 rust\target\release\tp.exe
├─ LICENSE / CONTRIBUTORS.md
├─ docs/                     三张实际运行截图（README 引用）
├─ dist/                     打包输出（可删；不进 git）
├─ playlists/                歌单 .m3u8（外部维护，程序只读；不进 git）
└─ rust/                     Rust 源码与工具链
   ├─ Cargo.toml / Cargo.lock
   ├─ README.md              开发说明：构建、验证记录、与 Node 版的差异
   ├─ PLAN.md                重写计划与逐里程碑验收记录
   ├─ src/
   │  ├─ main.rs             入口、panic 时恢复终端
   │  ├─ cli.rs              命令行入口：参数解析、配置合并、一次性选项（--set-dir/--set-remote/--show-config/--forget/--help）、启动流程 run_main
   │  ├─ app/                运行时状态机（按职责拆子模块）
   │  │  ├─ mod.rs           App 字段 / new / 通用 / 持久化（约 230 行）
   │  │  ├─ collection.rs    左栏 [ ] 循环、曲库重扫与分类过滤、本地/远程切库（约 350 行）
   │  │  ├─ metadata.rs      元数据队列（ffprobe + 磁盘缓存）与歌词索引/加载
   │  │  ├─ playlist_scope.rs  只读 .m3u8 歌单作用域（重读/解析/进入/退出/恢复）
   │  │  ├─ playback.rs      载入/超时重试/并发守卫、切歌、播放模式、seek、倍速
   │  │  ├─ keys.rs          按键分发（搜索 / 全局 / 导航 / 动作键）+ 输入拆分 split_keys
   │  │  ├─ eq_panel.rs      均衡器面板交互（开关 / 选项 / ±1dB / 限幅）
   │  │  └─ tui.rs           主循环 tick、渲染输出、渲染查询、cleanup/quit、start_tui
   │  ├─ backend.rs          mpv 后端（命名管道 / Unix socket JSON IPC、Windows Job Object）
   │  ├─ render.rs           一帧构造、差分重绘、进度条、歌词区、列表区、均衡器面板、左栏歌单区
   │  ├─ config.rs           配置读写（原子写、损坏保护）、续播记录
   │  ├─ library.rs / paths.rs / probe.rs / lyrics.rs / remote.rs   曲库、路径、元数据、歌词、远程库
   │  ├─ playlists.rs        歌单 .m3u8 只读解析/条目→歌曲（本地绝对路径、远程 tp://remote/…）
   │  ├─ eq.rs / format.rs / state.rs / ui.rs / toolsearch.rs      均衡器、显示名、状态、宽度、找工具
   │  └─ selftest.rs         --selftest / --rendertest
   ├─ tests/                 app_behaviour / args_and_keys / golden_frames / oneshot_config / playlists / remote_app / remote_http
   │  └─ golden/             27 帧逐行快照（重写时从旧版渲染冻结的基线；与 Node 基线逐行一致）
   ├─ examples/              remote_e2e / remote_play_e2e（对真实 share-music 的联调）
   ├─ scripts/               pack-release / pack-android / build-android / termux-build / test-terminal
   └─ target/                构建产物（不进 git）
```

## 移动文件夹 / 换机器

**整个 `term-player` 文件夹可以随意移动、改名，甚至换盘符**。在仓库里运行时 exe 自动向上找仓库根（`rust/Cargo.toml`）放配置；发行包里 exe 旁边的 `config.json` 跟着文件夹走。写死的绝对路径只出现在 mpv 的搜索候选里（`D:\software\mpv`、`C:\Program Files\mpv` 等），找不到就退回 PATH。

搬完只需要重绑一次终端命令：

```powershell
cd <新位置>\term-player
.\install-tp.cmd        # 重写 %USERPROFILE%\.local\bin\tp.cmd，指向新位置
tp                      # 新终端里直接可用
```

不想要这个命令，删掉 `%USERPROFILE%\.local\bin\tp.cmd` 即可（不改 PATH、不写注册表）。**换机器要额外准备**：`mpv`（或 `--mpv` 指定路径）和 `ffprobe`（PATH 上或 `C:\ffmpeg\bin`）。

## 已知限制

- **歌词覆盖率取决于你放了多少 lrc**：早期 199 首 / 188 个歌词文件的库上实测命中 186 首（93.5%；184 精确 + 2 归一化），未命中里多数是纯音乐或库里确实没有对应歌词。
- 需要真实交互终端（Windows Terminal / conhost 均可）；管道或重定向下会拒绝启动，请用 `--selftest`。终端必须支持 ANSI 转义（Windows 10+ 默认支持）。
- 歌词按**文件名/标题**匹配，不做音频指纹；同名歌曲命中第一条。歌词开头的「歌名 - 歌手」「词：某某」「以下歌词翻译由…」噪音会自动剥掉，但只在文件开头 12 行内、剥到第一句真歌词就停；写在中间的名单仍会当歌词滚出来。
- 播放列表是当前目录树的快照，不支持手动排序或拖拽。
- 元数据是**按需探**的：缓存里有的曲目，滚动到附近立即可见真实时长；第一次运行（还没缓存）时每 0.5 秒补 3 首，没轮到的先显示 `--:--`；探测连续失败 3 次会显示「读不出元信息」，不再无限重试。
- **100% 以上是数字增益**：200% 不是「响一倍」，而是把波形整体放大，动态范围小的歌容易削波；300% 以上不建议。需要保险就在均衡器面板里打开限幅器（`alimiter`）。
- **多声道文件会降混成立体声**：mpv 带 `--audio-channels=stereo`；库里的 12 声道 ogg 在 WASAPI 下会崩，强 stereo 后全部可播。
- 远程库的时长列显示文件大小而不是时长（远端不逐首探测）；远程歌词从服务端按名字匹配要一次。
- Android 仅在 Redmi 2311DRK48C（Android 15，Termux）与 x86_64 模拟器上实测过；其它机型 / 音频路由未逐一验证。

## 自检与测试

```powershell
cd rust
cargo test                      # 118 项：68 lib + 22 app_behaviour + 11 args_and_keys + 1 golden(27 帧) + 4 oneshot_config + 6 playlists + 3 remote_app + 3 remote_http
cargo clippy --all-targets -- -D warnings
.\target\release\tp.exe "<你的音乐目录>" --selftest    # 扫描 / 元数据 / 播放 / seek / 暂停 / 倍速 / 文件监视（真的会放约 2 秒，音量 5）
.\target\release\tp.exe "<你的音乐目录>" --rendertest  # 打印一帧并报告有没有超宽行（TP_COLS / TP_ROWS 指定尺寸）
```

`--selftest` 会在音乐目录里临时建一个 `__selftest__.mp3` 验证监视，测完自动删除。Linux / WSL 上 `cargo test` 为 117 项（`job_object_kills_child_when_handle_closes` 是 Windows 专属）。终端边界自动化需要 `pip install pywinpty`：`python rust\scripts\test-terminal.py --library "<你的音乐目录>"`。Android 交叉构建需要 NDK：`powershell -File rust\scripts\build-android.ps1 -Ndk <NDK 目录>`。

## 开发方式

本项目由 **WZDSGLXDG** 与 **AI 编程助手「墨」** 协作完成：作者负责需求与功能取舍、交互设计、验收与发布决策；AI 负责实现、重构、缺陷排查、测试补强与文档整理。2026-12 的 Rust 重写从零实现 `rust/`（lib + bin 同名 `tp`），保留了 27 帧 golden 快照作为界面回归基线；2026-12-23 清理旧 Node 实现后，仓库只维护 Rust 单版本。所有提交经作者审阅后发布；版权与维护责任归作者。

## 许可证

[MIT](LICENSE) © 2026 WZDSGLXDG
