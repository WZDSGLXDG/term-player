# Node 438 条断言 → Rust 覆盖对照表

Node 基线：`test/run-tests.js`（2026-12-20，438 通过 / 0 失败，32 个断言块）。
状态：✅ 有对应自动测试（快照/单测/集成）；🟡 行为已移植，自动覆盖部分条目或由 golden 帧/自检/手测间接覆盖；⬜ 尚未自动化。
条数是按 `ok(`/`eq(` 行首静态统计（循环内的断言运行时计数更多，总计 438）。

Rust 侧自动测试共 98 项（`cargo test`）：60 lib 单测 + 17 `tests/app_behaviour.rs` + 11 `tests/args_and_keys.rs` + 3 `tests/remote_http.rs` + 2 `tests/remote_app.rs` + 4 `tests/oneshot_config.rs` + 1 `tests/golden_frames.rs`（27 帧逐行全等）。
另有手工/端到端验证：`--rendertest` 28 组矩阵 0 超宽；`--selftest` 全过（Windows 约 6.8 s；WSL Ubuntu 24.04 原生构建 98/0，真实库 221 首自检约 8.5–8.8 s）；`--help`/`--show-config` 与 Node 逐字节一致；Windows Terminal + pwsh 7 实际 TUI 操作。

| # | Node 断言块（条数） | Rust 覆盖 | 状态 |
|---|---|---|---:|
| 1 | 参数解析（7） | `tests/args_and_keys.rs`：默认值/目录/歌词/音量上下限/出发时间/模式/远程/均衡器/后端校验共 6 个测试；`--help`/`--show-config` 与 Node 逐字节一致 | ✅ |
| 2 | 按键序列解析（6） | `tests/args_and_keys.rs`：普通字符/方向键/翻页/Home/End/未知 CSI 吞掉/单独 Esc 共 3 个测试 | ✅ |
| 3 | 路径规范化（3） | `paths.rs`: `resolve_is_lexical_and_absolute`、`key_normalizes_case_on_windows`、`relative_descendant` | ✅ |
| 4 | 库扫描（2） | `library.rs`: `audio_extensions`、`zh_paths_sorted_like_node` | ✅ |
| 5 | 按键行为（11） | `tests/app_behaviour.rs::key_actions_toggle_seek_speed_and_views_like_node`（空格播停、左右 ±5s 快进快退、+/- 音量、j/k 与 G/g 选曲、l 切视图、`.`/`,` 倍速）、导航/搜索/分类/模式/音量/EQ/切换；`--selftest` 播放控制 | ✅ |
| 6 | 搜索过滤（6） | `app_behaviour::search_input_filters_and_clears`（输入/退格/Enter/Esc/艺人专辑搜索）、`apply_filter` 移植 | ✅ |
| 7 | 歌词时序（6） | `lyrics.rs`: `parse_multi_timestamp_and_offset`；`render.rs`: `lrc_index_binary_search` | ✅ |
| 8 | 歌词头部噪音（10） | `lyrics.rs`: `parse_basic_with_header_noise`、`norm_strips_numbers_and_brackets` | ✅ |
| 9 | 歌词匹配（3） | `lyrics.rs`: `match_exact_and_fuzzy`、`keys_of_title_artist`；自检命中 score=100 | ✅ |
| 10 | 刷新后光标位置（12） | `app_behaviour::rescan_keeps_cursor_and_does_not_drop_playing_remote_song`（光标跟歌/没变早退/元数据保留/不误停远程歌）；`render.rs` 裁剪与 golden 27 帧 | ✅ |
| 11 | 分类切换（17） | `app_behaviour::dir_filter_cycles_and_shows_only_direct_children`、`dir_filter_keys_multi_level_order_and_empty_parent_like_node`（`]`/`[` 循环、父在子前、直属计数、空父仍保留）、`library::dirs_have_ancestors_and_direct_counts`、`numeric_sorting` | ✅ |
| 12 | 播放模式（20） | `app_behaviour::play_modes_cycle_and_shuffle_deck_keeps_current_last`、`play_modes_table_wrap_and_next_index_directions_like_node`（模式表 all>one>shuffle 与循环、all/one/shuffle 下 next_index 方向与自播规则、refill 后当前歌在末尾）、`shuffle_stays_valid_over_many_picks_and_help_reflects_mode`（40 次洗牌合法性/不原地打转/连续自播 ≤1/提示条 m 项）；`--selftest` | ✅ |
| 13 | 远程库 song 形状（11） | `remote.rs::to_song_builds_urls`；`tests/remote_http.rs`（真实 HTTP 往返：递归 `/api/list`、rel_dir/base/ext/size、`mp3=1&br=&t=` 与歌词 URL、compare_zh 排序）；`tests/remote_app.rs::lazy_remote_load_then_switch_library_and_lyrics`（App 层真扫：4 首远程歌的 url/lyric_url、分类树含 `(根目录)` 桶、多级目录） | ✅ |
| 14 | 本地库 / 远程库切换（14） | `app_behaviour::switch_lib_moves_between_local_and_remote`、`switch_lib_updates_dirs_labels_and_help`（分类树/标题「♪ 远程库」/根节点/help r）；`tests/remote_app.rs`（懒加载：首次 r 只发请求不切库、加载中再按 r 只提示等待、完成后自动切库并提示「已切到远程库（4 首）」、切回本地不触网、再切远程立即生效；无远程配置/缺 token 的提示） | ✅ |
| 15 | 元数据磁盘缓存（17） | `probe.rs`: `disk_cache_roundtrip_and_evict`、`parse_probe_json_extracts_meta`、`disk_cache_hits_stale_forget_and_no_spawn_checks`（size+mtime 命中周期 0 次 spawn / disk_hits=1、内存二次命中 mem_hits=1、size 不符 stale≥1 重新探测、无新数据不写盘、`remember` 忽略失败 meta、`forget` 摘磁盘条目、损坏/缺失缓存 open_disk 返回 0） | ✅ |
| 16 | 切歌并发（5） | `tests/app_behaviour.rs::concurrent_loads_slow_one_loses_like_node`：经 `App.load_stub` 注入慢 40ms/快 5ms 两个并发载入，立刻 `loading=true`，结束后最终停在第二首、后端 file 也是第二首、loading 复位、`follow=false` 光标仍 0、旧载入晚到被丢弃不报错；`tests/args_and_keys.rs::stale_load_result_is_ignored`（旧迟到结果成功/失败均被忽略）；`--selftest` 覆盖单路 | ✅ |
| 17 | 远程歌的载入超时（2） | `tests/args_and_keys.rs::load_timeout_remote_30s_local_4s`（远程 30000 / 本地 4000）；`--selftest` 实测本地超时链路 | ✅ |
| 18 | 列表显示名（未探测元数据时）（7） | `format.rs`: `display_name_strips_number_and_tail`、`label_prefers_meta_title`、`info_bits_order` | ✅ |
| 19 | 搜索输入框（11） | `app_behaviour::search_input_filters_and_clears`；`render.rs::help_input_box_widths_and_cursor`；golden `list-search` | ✅ |
| 20 | 记忆播放进度（23） | `config.rs`: `resume_rules`、`play_state_record_rules`；`app_behaviour::save_play_state_writes_resume_point_and_eq` | ✅ |
| 21 | 进度条（6） | `render.rs`: `progress_bar_width_and_pulse`、`progress_line_adapts_to_width`、`progress_line_shows_raw_pos_and_pct_like_node` | ✅ |
| 22 | 歌词高亮（只高亮当前句）（6） | `render.rs::lyrics_highlight_only_current_line_like_node`（当前句 195 且不带前后句颜色、前后句 241、无 226）、`lrc_index_binary_search`；golden `lyrics*` 帧 | ✅ |
| 23 | 歌词索引延迟加载（4） | `app_behaviour::lyrics_index_builds_lazily_after_first_frame`（未建好显示「歌词加载中…」、不误报找不到、建完命中歌词）；golden `list-loading`、`lyrics-loading` | ✅ |
| 24 | 远程库没有歌词时别说「没有找到歌词文件」（3） | golden `remote-nolrc`；`render.rs`；`tests/remote_app.rs`（404 歌词缓存为 None 后渲染 100×30 帧含「远程库没有歌词」且不含「没有找到歌词文件」） | ✅ |
| 25 | 渲染宽度（14） | `render.rs` 三组宽度循环（120/100/84/80/76/70/60/40/20 × 30/24/20/18/10）+ `--rendertest` 矩阵 + golden 帧 | ✅ |
| 26 | 窄屏、长目录名与空列表（回归）（3） | `render.rs::tree_layout_and_selection`、`lyric_view_empty_states`；golden `list__40x20` 等 | ✅ |
| 27 | 差分重绘（3） | `render.rs`: `draw_frame_full_and_diff`、`draw_frame_empty_lines_full_redraw` | ✅ |
| 28 | 渲染宽度：84 列（2） | 宽度循环已含 84 列；`--rendertest` 可另行指定 | ✅ |
| 29 | 分类树（25） | `render.rs`: `tree_layout_and_selection`、`tree_vertical_lyrics_view_and_columns_like_node`（兄弟各占一行、├─/└─、无父\子平铺、歌词视图不画树且第 1 行带当前分类、宽屏树在左栏、60 列两列单分隔线）、`root_bucket_shows_root_dir_label_without_filter`；golden 列表帧 | ✅ |
| 30 | 列表按文件夹分组（16） | `render.rs::list_groups_songs_by_folder_like_node`（组头顺序与 ├─/└─、子组只写末级名、缩进每层 2、时长列对齐、单组不画组头、滚动到第 31 首序号连续）、golden 列表帧；`--rendertest` | ✅ |
| 31 | 歌词索引增量重建（14） | `lyrics::tests::build_index_reuses_unchanged_and_drops_deleted`（首次全解析/没改零解析/改一只解析 1/删文件缩缓存/force 全解析/空结果负缓存）；`--selftest` 复用统计 | ✅ |
| 32 | 均衡器（10 段 + 前置/低音/高音/限幅）与 100% 以上音量（33） | `eq.rs`: `filter_independent_limiter`、`filter_order_matches_node`、`clamp_rounding`、`items_have_14_entries`；`app_behaviour::eq_panel_keys_adjust_and_toggle`、`volume_keys_step_*` | ✅ |
| 33 | 均衡器面板的渲染（13） | `render.rs`: `eq_panel_renders_and_scrolls`、`eq_panel_header_ansi_matches_node`；golden `eq-*` | ✅ |
| 34 | 一次性配置写入失败退出码（7） | `tests/oneshot_config.rs`：`--set-dir`/`--set-remote`/`--forget` 在读坏的 config.json 上退出码 1、不打印成功提示、不覆盖原配置；全新配置时三条一次性写入成功且字段正确 | ✅ |

## 还需补齐的自动化（对应上表 ⬜/🟡 重点）

1. 第 5 轮已把 分类树 / 列表分组 / 歌词高亮 / 按键行为 / 分类切换 / 播放模式 从 🟡 补上专门断言（`render.rs` 新增 3 个测试、`app_behaviour.rs` 新增 3 个测试），还剩下面两项。
2. 远程库：`tests/remote_http.rs` 已用本地 HTTP stub 覆盖 `/api/list` 递归、坏 token 401、`/api/lyrics` 200/404/500；`tests/remote_app.rs` 覆盖 App 层的懒加载、切库、远程歌词缓存与 404 提示（顺带修了 HTTP stub 在 Windows 上 accept 后继承非阻塞模式的竞态）；`examples/remote_e2e.rs` 对真实 share-music 跑通（221 首，约 190–230 ms，歌词能取到）；`examples/remote_play_e2e.rs` 直接校验 `/media` 字节流（Range 206 + `audio/mpeg` + ID3/MP3 帧头）并驱动真实 mpv 播放远程转码流（载入、seek、暂停、恢复）。
3. 切歌并发已有慢/快桩（`App.load_stub` 只替换 `load` 调用，生产为 None 走真实 mpv），`stale_load_result_is_ignored` 继续覆盖守卫本身；Node 侧 `setBackend` 整体换桩能力暂未复制，如后续需要再抽象后端 trait。

## 其他验证

- 与 Node 对照：`rust/tests/golden_frames.rs` 27 帧逐行相等（去 ANSI）；`--help`、`--show-config` 逐字节相同。
- 真实曲库 `--rendertest`（`D:\glx\Music` 221 首，TP_COLS×TP_ROWS 7 组：100×30、120×30、80×24、76×30、60×22、40×20、200×30）：去 ANSI 后两端长度全等、0 超宽；差异只有两类：① 进度条脉冲字符（按时间闪烁，非确定性）；② 未缓存行的时长——Node `rendertest` 只与 lookahead 同步 `await`，其余靠后台 kickMeta 异步补齐，实测常为 `--:--`；Rust 同步探测把可见行全补齐显示真实时长。属诊断命令的有意差异，不予逐字节对齐。
- `--rendertest`：120/100/80/76/70/60/40 × 30/24/20/18 共 28 组，0 超宽。
- `--selftest`：6.82 s，本地 mpv 播放 1.5 s、seek、暂停 0.8 s 漂移 0、恢复、2x 倍速、暂停载入、文件监视全 OK。
- 远程 HTTPS 实测（`examples/remote_e2e.rs`，真实 `https://star.tail055963.ts.net:8443`）：扫描 221 首 187–226 ms；抽样 12 首取歌词 1 首命中（其余 404 无歌词）。回归测试 `remote.rs::http_client_uses_expected_tls_provider` 守住 ureq 3 必须显式选 provider：Windows 断言 NativeTls，非 Windows 断言 Rustls + 已装 ring provider（不显式选会 panic）。2026-12-20 改 rustls+ring 后 WSL 卸掉 libssl-dev 复测通过，远程 e2e 与 `remote_play_e2e` 均 OK。
- 远程播放实测（`examples/remote_play_e2e.rs`，`TP_AO=null` 静音）：扫描 221 首 183–191 ms；`/media?...&mp3=1&br=96` Range 请求返回 206、`audio/mpeg`、`Content-Range: bytes 0-2047/2208940`、前 2048 字节带 ID3 头；mpv 载入同一 URL 187–208 ms，播放 2.5 s 后 state=playing、pos≈2.50 s、dur≈183.5 s，seek 到 30 s 后 pos≈31.2 s，暂停 0.8 s 漂移 0.000 s，恢复后继续推进（32.01 s）。
- Node `test/run-tests.js` 438 通过 / 0 失败（新增 7 条一次性配置写入断言；Node 与 Rust 同步修复：`--set-dir` / `--set-remote` / `--forget` 写盘失败时退出码 1，不再谎报成功；Rust `tests/oneshot_config.rs` 4 项对应）。
- `tests/remote_app.rs` 连续重跑 15 次稳定通过（0 失败）；`tests/remote_http.rs` 连续 15 次通过。
- 终端边界（`rust/scripts/test-terminal.py`，pywinpty ConPTY，140x40）：非 TTY rc=1 + 提示、无 alt-screen；Ctrl+C 恢复终端并 rc=0；resize 140x40→100x30 重绘到新尺寸（页脚在第 30 行）后 `q` 退出 0；3/3 连续 4 次稳定通过（依赖 `pip install pywinpty`）。
- Android 模拟器 netd DNS（2026-12-20 API 30 `tp30`）：`10.0.2.2.nip.io` 经系统 DNS 解析到宿主 10.0.2.2；原生构建 TUI 切远程库 221 首并远程播放（00:24 / 03:01）、`q` 退出 0。真实手机 Tailscale MagicDNS 仍待验证。
- Android 交叉构建（Windows + NDK r27c，API 24，2026-12-20）：`cargo check --target aarch64-linux-android` 与 `cargo build --release --target aarch64-linux-android` 通过，产物 `rust/target/aarch64-linux-android/release/tp`（6,187,408 B，ELF64 AArch64 PIE，NEEDED 仅 `libdl.so`/`libc.so`）；`cargo test --no-run --target aarch64-linux-android` 编出全部测试二进制（未在 Android 上运行）；脚本 `rust/scripts/build-android.ps1`。
- Termux 用户态模拟（2026-12-20，WSL proot + qemu-aarch64-static + Termux bootstrap aarch64 + `apt install mpv ffmpeg` 得 mpv 0.42.0 / ffmpeg 9.1）：Android NDK 产物 `tp` 在模拟 Termux 环境内 `--selftest --ao null` 全过（扫描/元数据/歌词/mpv 播放/seek/暂停/倍速/暂停载入/文件监视，12.66–14.57 s）；`--rendertest` 28 组尺寸 0 超宽；PTY TUI：本地 1 首 → `r` 切远程库 221 首（纯音乐 12 / 其他 9 / 日V 19 / 中V 138）→ Enter 远程播放 00:03/03:01 → `q` 退出码 0。仅 `--ao null`；真实 Termux 的 aaudio/opensles 音频输出、netd DNS 与真机待验证。
- Android 模拟器（2026-12-20，API 24 x86_64 default 镜像 + Termux x86_64 包）：x86_64 构建 `tp`（6,785,528 B）`--selftest --ao null` 全过（1 首本地 mp3，6.79–6.82 s）；`--rendertest` 28 组 0 超宽；PTY 140x40 TUI：本地 1 首 → `r` 远程库 221 首 → Enter 远程播放 00:03/03:01 成功、`q` 退出码 0。`--ao null`（API 24 镜像里 Android 音频 AO 不可用，非产品问题）；真实 Termux 的 aaudio/opensles 音频、netd DNS、真机仍待验证。
- Android API 30 模拟器音频验证（2026-12-20，Android 11 x86_64 default 镜像，AVD `tp30`，3072 MB + 4 核，WHPX）：默认 AO 列表下 mpv 成功初始化 `aaudio`（`AO: [aaudio] 44100Hz stereo 2ch float`），`--ao=opensles` 也能初始化（`AO: [opensles] 44100Hz stereo 2ch float`）；`--selftest` 不传 `--ao` 全过（6.94 s）；PTY 140x40 TUI 本地 1 首 → `r` 远程库 221 首 → Enter 远程播放（03:01）后 `q` 退出码 0。Windows `adb.exe` 管道 stdin 单个 `\r` 会挂到下一字节（测试提示，非应用问题）；真实 Termux 的 aaudio/opensles 音频、netd DNS、真机仍待验证。
- Termux 内原生构建验证（2026-12-20，Android 11 / API 30 x86_64 模拟器 `tp30`（WHPX，5 GB RAM）的 Termux 用户态）：Termux 自带 `rust 1.100.1` / `cargo 1.100.1` / `clang 21.1.8` / GNU Make 4.4.1 + `mpv 0.42.0` / `ffmpeg 9.1`；`cargo vendor` 离线依赖后 `sh rust/scripts/termux-build.sh --offline`（等价 `cargo build --release -j 1`，脚本生成把 `--target=<host>` 改为 `clang -dumpmachine` 版本化三元组的 clang 包装并设 `CC_/AR_` 环境变量；wrapper shebang 用 `#!/system/bin/sh`，脚本为 POSIX sh）构建通过：2m19s，产物 6,783,088 B（ELF64 x86_64 Android 24，同源为 `target/release/tp`）；`--selftest` 默认 AO 列表 6.71–6.75 s 全过、`--ao null` 6.85 s 全过，`--rendertest` 28 组 0 超宽，`--show-config` = `{}`。踩坑：ring 的 cc-rs 找 `<target>-clang` 而 Termux 只有 `clang`（设 `CC_x86_64_linux_android` 指向包装、`AR` 用 `llvm-ar`）；cc-rs 传无 API 级别的 `--target=x86_64-linux-android` 被 Termux bionic 拒（`#error Unversioned target triples are not supported!`），包装脚本改 `--target=$(clang -dumpmachine)`；3 GB RAM 模拟器并行构建时 rustc 被 OOM kill（`-j 1` 成功）。真实手机 Termux 的 aaudio/opensles 音频、netd DNS、真机仍待验证。
