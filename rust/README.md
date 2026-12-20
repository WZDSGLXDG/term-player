# term-player Rust 版（开发中，`rust-port` 分支）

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

## 已实现（2026-12-20）

- 参数解析与 `--help` / `--show-config` / `--set-dir` / `--set-remote` 等：与 Node 版输出一致（已比对）。
- 本地扫描、多级分类树、三列布局（左树 / 中歌单 / 右歌词）、搜索、分组、滚动、歌词头部剥离。
- 播放后端 mpv（Windows 命名管道 / Unix socket）：加载、暂停、seek、音量、倍速、EQ `af`、事件、超时；Windows 轮询读取避免命名管道同步读写互锁。
- 配置原子写、损坏保护、10 秒节流、`pathKey` 大小写无关续播、`last` 续播。
- 远程库：`/api/list`、`/api/lyrics`、`/media?...&br=`；`r` 切换本地/远程；歌词缓存、懒加载。
- 10 段均衡器 + 前置/低音/高音/限幅，面板实时生效。
- 文件监视：800ms/1200ms 轮询（跨平台一致），自动刷新歌曲与歌词。
- `--rendertest`、`--selftest`、`--show-config`、`--help` 已可用。

## 验证结果

- `cargo test`：54 passed / 0 failed。
- `tp.exe --rendertest` 矩阵（120/100/80/76/70/60/40 × 30/24/20/18）：超宽 0 行。
- `tp.exe "$env:TEMP\tp-rs-music" --selftest`：扫描 / 歌词命中 / 播放 / seek / 暂停 / 倍速 / 暂停载入 / 文件监视全部 OK（约 7 s）。
- 100×30 帧与 Node 版比对：仅进度条播放头脉冲字符随时间相位不同（`█/▓/▒`），静止帧一致。
- `--show-config`、`--help` 与 Node 版逐字节一致。
- Node 原测试仍 431/0 通过。

## 与 PLAN.md 的差异

- 参数解析：手写（不用 clap），为了与 Node 版报错/帮助文字完全一致。
- TUI 绘制：沿用 Node 的 ANSI 渲染算法 + `crossterm` 输入/终端，未引入 ratatui/unicode-width（宽度按 Node 的 `visWidth` 规则移植在 `render.rs` 中）。
- HTTP：`ureq` 用 `native-tls`（Windows 走系统 schannel；rustls 依赖的 aws-lc 需要 C 编译器，本机没有）。
- 文件监视：轮询（未用 notify）。

## 待办

- 真实 TUI 交互（Windows Terminal / PowerShell 5.1）实测与 Termux/Linux 构建。
- 性能基准（首帧、RSS、CPU）。
- 逐条断言对照表（M2 验收项）与 golden 帧测试。
- 切换安装位置（先保留 Node 版一个版本周期）。
