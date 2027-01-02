# Node 438 条断言 → Rust 覆盖对照表

Node 基线：`test/run-tests.js`（2026-12-20，438 通过 / 0 失败，32 个断言块）。
状态：✅ 有对应自动测试（快照/单测/集成）；🟡 行为已移植，自动覆盖部分条目或由 golden 帧/自检/手测间接覆盖；⬜ 尚未自动化。
条数是按 `ok(`/`eq(` 行首静态统计（循环内的断言运行时计数更多，总计 438）。

Rust 侧自动测试共 **102 项**（`cargo test`，Windows，2026-12-23 清理 Node 后）：62 lib 单测（含 Windows 专属 `backend::tests::job_object_kills_child_when_handle_closes`）+ **19** `tests/app_behaviour.rs` + 11 `tests/args_and_keys.rs` + 3 `tests/remote_http.rs` + 2 `tests/remote_app.rs` + 4 `tests/oneshot_config.rs` + 1 `tests/golden_frames.rs`（27 帧逐行全等）；Linux/WSL 上 Job 测试不计，为 101 项。
另有手工/端到端验证：`--rendertest` 28 组矩阵 0 超宽；`--selftest` 全过（Windows 真实库 222 首约 7 s；WSL Ubuntu 24.04 原生构建 101/0）；Windows Terminal + pwsh 7 实际 TUI 操作。**2026-12-23 清理 Node 版后**：Node 侧 438 条基线只作历史对照，`tests/golden/` 保留 27 帧冻结快照；`--help` 已改为 `tp` 用法（不再与已删除的 Node 版逐字节比对）；`config.rs` 仓库根标记改为 `rust/Cargo.toml`；`app.rs` 的 meta 队列继续泵送修复见文末。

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
- Android 模拟器 netd DNS（2026-12-20 API 30 `tp30`）：`10.0.2.2.nip.io` 经系统 DNS 解析到宿主 10.0.2.2；原生构建 TUI 切远程库 221 首并远程播放（00:24 / 03:01）、`q` 退出 0。（真机随后已实测通过，见下。）
- Android 交叉构建（Windows + NDK r27c，API 24，2026-12-20）：`cargo check --target aarch64-linux-android` 与 `cargo build --release --target aarch64-linux-android` 通过，产物 `rust/target/aarch64-linux-android/release/tp`（6,187,408 B，ELF64 AArch64 PIE，NEEDED 仅 `libdl.so`/`libc.so`）；`cargo test --no-run --target aarch64-linux-android` 编出全部测试二进制（未在 Android 上运行）；脚本 `rust/scripts/build-android.ps1`。
- Termux 用户态模拟（2026-12-20，WSL proot + qemu-aarch64-static + Termux bootstrap aarch64 + `apt install mpv ffmpeg` 得 mpv 0.42.0 / ffmpeg 9.1）：Android NDK 产物 `tp` 在模拟 Termux 环境内 `--selftest --ao null` 全过（扫描/元数据/歌词/mpv 播放/seek/暂停/倍速/暂停载入/文件监视，12.66–14.57 s）；`--rendertest` 28 组尺寸 0 超宽；PTY TUI：本地 1 首 → `r` 切远程库 221 首（纯音乐 12 / 其他 9 / 日V 19 / 中V 138）→ Enter 远程播放 00:03/03:01 → `q` 退出码 0。仅 `--ao null`（真机随后已实测通过，见下）。
- Android 模拟器（2026-12-20，API 24 x86_64 default 镜像 + Termux x86_64 包）：x86_64 构建 `tp`（6,785,528 B）`--selftest --ao null` 全过（1 首本地 mp3，6.79–6.82 s）；`--rendertest` 28 组 0 超宽；PTY 140x40 TUI：本地 1 首 → `r` 远程库 221 首 → Enter 远程播放 00:03/03:01 成功、`q` 退出码 0。`--ao null`（API 24 镜像里 Android 音频 AO 不可用，非产品问题）；（真机随后已实测通过，见下。）
- Android API 30 模拟器音频验证（2026-12-20，Android 11 x86_64 default 镜像，AVD `tp30`，3072 MB + 4 核，WHPX）：默认 AO 列表下 mpv 成功初始化 `aaudio`（`AO: [aaudio] 44100Hz stereo 2ch float`），`--ao=opensles` 也能初始化（`AO: [opensles] 44100Hz stereo 2ch float`）；`--selftest` 不传 `--ao` 全过（6.94 s）；PTY 140x40 TUI 本地 1 首 → `r` 远程库 221 首 → Enter 远程播放（03:01）后 `q` 退出码 0。Windows `adb.exe` 管道 stdin 单个 `\r` 会挂到下一字节（测试提示，非应用问题）；（真机随后已实测通过，见下。）
- Termux 内原生构建验证（2026-12-20，Android 11 / API 30 x86_64 模拟器 `tp30`（WHPX，5 GB RAM）的 Termux 用户态）：Termux 自带 `rust 1.100.1` / `cargo 1.100.1` / `clang 21.1.8` / GNU Make 4.4.1 + `mpv 0.42.0` / `ffmpeg 9.1`；`cargo vendor` 离线依赖后 `sh rust/scripts/termux-build.sh --offline`（等价 `cargo build --release -j 1`，脚本生成把 `--target=<host>` 改为 `clang -dumpmachine` 版本化三元组的 clang 包装并设 `CC_/AR_` 环境变量；wrapper shebang 用 `#!/system/bin/sh`，脚本为 POSIX sh）构建通过：2m19s，产物 6,783,088 B（ELF64 x86_64 Android 24，同源为 `target/release/tp`）；`--selftest` 默认 AO 列表 6.71–6.75 s 全过、`--ao null` 6.85 s 全过，`--rendertest` 28 组 0 超宽，`--show-config` = `{}`。踩坑：ring 的 cc-rs 找 `<target>-clang` 而 Termux 只有 `clang`（设 `CC_x86_64_linux_android` 指向包装、`AR` 用 `llvm-ar`）；cc-rs 传无 API 级别的 `--target=x86_64-linux-android` 被 Termux bionic 拒（`#error Unversioned target triples are not supported!`），包装脚本改 `--target=$(clang -dumpmachine)`；3 GB RAM 模拟器并行构建时 rustc 被 OOM kill（`-j 1` 成功）。真实手机 Termux 的 aaudio/opensles 音频、netd DNS、真机仍待验证。

- Termux 真机验证（2026-12-20，Redmi 2311DRK48C，Android 15 / API 35，arm64-v8a）：交叉构建 aarch64 `tp`（b7e8808 代码，6,187,392 B）在真机 Termux 上 `--selftest` 默认 AO 7.11 s / `--ao null` 6.81 s 全过；TUI 本地播放、远程库 222 首、远程播放/切歌/暂停/均衡器/`q` 退出均通过（默认 AO 实际走 `opensles`，`--ao=aaudio` 也能初始化，AudioTrack 非零振幅）；Tailscale Android Connected 后 MagicDNS 解析 `star.tail055963.ts.net` → 100.79.107.83，`https://…:8443` 实跑远程播放；真机 Termux 内离线原生构建 `sh scripts/termux-build.sh --offline` 4m08s 成功（6,159,048 B），默认 AO `--selftest` 6.94 s 全过、`--rendertest` 28 组 0 超宽。
- 远程慢载入与流槽泄漏修复（2026-12-22，Rust + share-music）：
  - share-music `server.mjs`：客户端等整首转码期间断开后，转码完成不再 `writeHead`/登记流；`trackStream` 与看门狗清理 `destroyed`/`writableEnded` 记录；stale-at-cap 也清理它们。手机实测连按 `n` ×10 跳冷歌：修前 `/api/info` `streams` 0→4 卡住，下一首 `mpv 无法打开该文件`（60 s 看门狗回收后才恢复 → 「再按一次 Enter 能播」）；修后 `streams` 全程 0，8 个转码缓存正常落盘，下一首新歌成功开播。
  - Rust `backend::load` 超时自动重试：远程 `timeout_ms=30000` 时同一代最多 3 次尝试（重发 `loadfile`、每轮重挂 `file_loaded` 等待者；`mpv 无法打开该文件` 等偶发错误隔 300 ms 再试；本地 4 s 仍单次不重试；换歌/退出后旧代立即 `Ok(())` 退出）。mock 探针：首次连接拖 12 s → 10 s 超时后新连接立即响应，`load -> Ok(())` 10.65 s（`state=playing`）；三次都拖 → 30.17 s 后 `Err("mpv 载入超时")`。
  - 载入耗时提示：`play_song` 记 `load_started_ms/load_note_at`，`tick` 调 `update_load_note`：载入超过 3 s 后顶栏每秒刷新 `正在载入…已等 Ns`（1 s 内不重复），成功清掉该提示、失败由 `播放失败：…` 覆盖；`tick` 渲染条件加入 `state.loading`（载入期间进度条脉动持续刷新）。`tests/app_behaviour.rs::slow_load_shows_elapsed_note_and_clears_on_success` 覆盖；总计 `cargo test` 100/0（Windows；WSL 99/0）、clippy 0 警告、fmt 通过。
  - 真机复测（2026-12-22，aarch64 交叉构建 6,189,472 B）：远程冷歌 `僕が夢を捨てて大人になるまで` 载入时顶栏实拍到 `正在载入…已等 3s`，载入完成后提示消失、播放 `00:03 / 03:35`；快速跳歌后 `streams` 保持 0。

- 关闭终端后 mpv 孤儿修复（2026-12-22，Rust / Windows）：修复前复现 `CREATE_NEW_CONSOLE` 起 `tp.exe` → `AttachConsole` + `PostMessage(WM_CLOSE)` 关窗 → `tp.exe` 消失而 `mpv.exe`（父 pid 已死）仍存活；修复为 `backend.rs::job` Job Object（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`）在 `spawn_once` 挂上 mpv、`kill_child` 置 `s.job=None`。修复后新控制台关窗 / 真实 Windows Terminal 关窗 / `Stop-Process -Force` 强杀 tp 均 0 残留 mpv；`--selftest`（222 首）7.07 s 全过且 config 哈希不变；`test-terminal.py` 3/3；新增 Windows 专属回归测试 `backend::tests::job_object_kills_child_when_handle_closes`（`cmd /c ping -n 30` 模拟子进程，关 Job 句柄后 5 s 内退出）；Windows `cargo test` 100/0，WSL 99/0。


## 2026-12-23：Node 版清理 & 元数据队列修复

- Node 清理：删除 `player.js` / `lib/` / `test/` / `play.cmd` / 根 `pack-release.ps1` / `install-tp-node.cmd` / `install-tp-rs.cmd` / `gen-golden.js` / `bench.ps1` / `bench-firstframe.py`；`install-tp.cmd` 只绑 Rust；帮助文案改 `tp`；仓库根标记改 `rust/Cargo.toml`。旧 Node 断言基线 438 条不再运行，golden 27 帧仍逐行约束渲染。
- 元数据队列停泵修复：`kick_meta` 改为 `added > 0 || !meta_queue.is_empty()` 时都 `pump_meta`；`pump_meta` 每轮最多新起 3 个 ffprobe、缓存命中一次补完（最多 256 步）。新增 `app_behaviour::meta_queue_keeps_pumping_after_first_batch_from_disk_cache`（`cargo test` 102/0：62 lib + 19 + 11 + 1 + 4 + 2 + 3；WSL 101/0）。探针验证：列表可见行 15–38 全部显示真实时长（修复前均 `--:--`，仅 3 行有值）。

## 2026-12-30：歌单（.m3u8 文件 + 面板）

- 新增 `src/playlists.rs` + `tests/playlists.rs`：`.m3u8` 读写/解析/条目→歌曲、面板新建/改名/删除（两段确认）/同名拒绝、`a` 加入歌单写 m3u8、歌单作用域内 `n/p`/自动切歌/随机/搜索且保持 m3u8 顺序、`x` 移出、`Esc` 回曲库、远程条目 `tp://remote/…` 往返、缺失条目保留、导入外部 `.m3u8`（绝对/相对路径规范化、同名拒绝、非 m3u8 拒绝）、20–100 列 × 10/24 行各状态不超宽。
- 测试数：`cargo test` **116 passed / 0 failed**（69 lib + 20 `app_behaviour` + 11 `args_and_keys` + 1 `golden_frames` + 4 `oneshot_config` + 6 `playlists` + 2 `remote_app` + 3 `remote_http`）；WSL/Linux 115/0（Windows 专属 Job Object 测试少 1 个）。
- 真实 PTY（临时 config，`--ao null`）：新建「通勤」→ 加两首 → 面板播放 → `n` 切歌 → `x` 移出 → `Esc` 回曲库 → `q` 退出 0；屏幕回放确认标题/列表/输入框/面板布局正确（修掉过一次「歌单歌单」标题重复）。

## 2026-12-30：帮助条 `?` 显示/隐藏

- 新增 `State.show_hints`（config `showHints`，默认 true；`play_state_record` 写入、`merge_config_into_opts` 读回）；`handle_action_key("?")` → `toggle_hints()`（立即 force 写盘 + 顶部消息提示如何恢复）；`help_items` 普通/歌单作用域末尾加 `? 提示`；`render_lines` 在 `contextual_help || show_hints` 时画提示条，隐藏时底行为空；搜索输入框/歌单输入框/歌单面板/均衡器面板的上下文提示不受影响。
- 测试：`app_behaviour::question_mark_toggles_hints_and_persists`、`render::tests::hints_can_be_hidden_but_contextual_help_stays`；golden 中 200 列宽的 `list__200x30` / `lyrics__200x30` 两帧末行加入 `? 提示` 并更新（其余 25 帧不变）。`cargo test` **116 passed / 0 failed**（69 lib + 20 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 6 playlists + 2 remote_app + 3 remote_http）；WSL 115/0；fmt/clippy 通过；真实 PTY 隐藏/恢复/上下文提示保留全部通过。

## 2026-12-30：歌单模式左栏 + 歌单操作提示

- `render_playlist_tree`：歌单作用域下列表视图左栏由分类树换成歌单列表（` 歌单 N 个` 标题 + 每行 ` 名字 N 首`，当前歌单 `dir_chip` 蓝色高亮；行预算 `(rows-11).clamp(3,16)`，超出时窗口跟随当前、标题显示 `当前/总数`）；三列/两列/堆叠退档规则与曲库模式一致，堆叠时歌单列表在列表上方。
- `help_items` 的歌单作用域改为专门一组歌单操作提示：`空格 播/停`、`m <模式>`、`↑↓ 选曲`、`np 切歌`、`x 移出`、`[] 换歌单`、`Esc 回曲库`、`b 管理歌单`、`a 加入歌单`、`/ 搜索`、`? 提示`；不再混入 `倍速/音量/均衡/分类/r/l/q` 等曲库提示（这些键仍可用）；`b` 面板与 `a` 面板打开时仍是各自的面板提示。
- `app.rs::dir_step` 在歌单作用域改为 `cycle_playlist(step)`：`[`/`]` 在所有歌单里循环换歌单（`activate_playlist`：重解析条目、跟到正在播放的歌、清当前搜索、保留曲库 `dir_filter`、提示 `歌单「X」：N 首`）；曲库模式 `[]` 仍是切换分类；旧提示「歌单里不能切分类」移除。
- 测试：`tests/playlists.rs::scope_sidebar_lists_playlists_and_brackets_switch_between_them`（歌单模式左栏文本、当前高亮 ANSI、三列布局、`]`/`[` 循环与 view/标题/高亮跟随、`dir_filter` 不变、`b` 面板默认选中当前歌单、底栏为歌单提示且不含分类/倍速、回曲库后分类树与曲库提示恢复、100/80/60/40/20 列 × 30/24/10 行不超宽）；更新旧 `add_panel_writes_...` 中 `[]` 的断言。`cargo test` **116 passed / 0 failed**（69 lib + 20 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 6 playlists + 2 remote_app + 3 remote_http）；WSL 115/0；fmt/clippy 通过；真实 PTY 全流程通过（见 PLAN 2026-12-30 条）。

## 2026-12-30：歌单左栏改版——b 面板住进左栏，[] 恢复切分类

- 说明：上一节「歌单模式左栏 + 歌单操作提示」的 `[]` 换歌单 / 专门底栏设计是中间版本，已按用户澄清撤销并以本节为准。
- `render_playlist_panel_sidebar`（取代旧 `render_playlist_panel`）：`b` 管理 / `a` 加入面板画在左栏（取代分类树），中间歌曲 / 右栏歌词保持可见；`playlist_window` 与常驻列表共用行预算/开窗；Manage 选中行 `▶` 亮青加粗，AddSong 标题 `＋ 添加到歌单 [歌名]` 按栏宽截断；按键仍走原 `handle_playlist_panel_key`（↑↓/Enter/n/r/d/i/Esc/b 逻辑和面板提示都不变）。
- `render_list` 左栏三选一：`playlist_panel`（面板）> `playlist_scope`（常驻歌单列表，当前 `dir_chip` 高亮）> 曲库分类树；`render_lines` 在 `playlist_panel.is_some()` 时即使 lyrics 视图也临时按列表版式画（关面板自动回歌词视图）；`dir_step` 恢复「歌单里不能切分类（按 Esc 回曲库）」并删除 `cycle_playlist`；`help_items` 歌单视图（面板关闭）恢复旧版常规播放提示 + x/b/Esc/?，面板打开时仍是面板那组。
- 测试：`tests/playlists.rs` 改为 `b_panel_lives_in_left_sidebar_and_keeps_old_panel_keys`、`b_in_lyrics_view_uses_list_layout_then_returns_to_lyrics`、`sidebar_playlist_panel_and_scope_render_sane_across_widths`，`add_panel_writes_...` 的 `[]` 断言恢复为「不能切分类」。`cargo test` **118 passed / 0 failed**（69 lib + 20 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 8 playlists + 2 remote_app + 3 remote_http）；WSL 117/0；fmt/clippy 通过；`--selftest --ao null` 6.78s 全过、`--rendertest --ao null` 28 组 0 超宽；真实 PTY 全流程通过（见 PLAN 2026-12-30 末条）。

## 2026-12-30 晚：试用反馈三连修（歌单持久化 / 隐藏提示保留 `?` 开关 / 退出后不再渲染）

- 歌单作用域持久化：`config::play_state_record(..., playlist_scope: Option<&str>, ...)` 写 `playlist`（字符串或 `null`）；`save_play_state` 传入 `state.playlist_scope.as_deref()`；`App::restore_playlist_scope(name)` 找到歌单则 `activate_playlist` + 「已恢复上次的歌单…」、找不到返回 false 留在曲库；`run_main` 在 `rescan(false)` 后、`resume_target` 前按 `map["playlist"]` 恢复；`Esc` 回曲库/歌单被删后保存为 `null`。测试 `playlists::playlist_scope_is_remembered_across_restarts_until_esc`、`config::tests::play_state_record_rules`（`playlist` 写入/清空）。
- 隐藏提示后仍可恢复：`render_lines` 在 `show_help == false` 时末行改由 `hint_toggle_line(cols)` 生成——只有 ` ? 提示 ` 开关（亮青键名 + 深灰底；cols 太窄返回空串）；`render::tests::hints_can_be_hidden_but_contextual_help_stays` 断言隐藏后末行 trim == `? 提示`、其余提示（搜索/均衡器/歌单面板）照旧、20–120 列 × 30/24/10 行不超宽。golden 27 帧不受影响（默认显示）。
- 退出后残留进度条根因与修复：`quit()` 设 `exit_code` 后主循环仍会落入 50ms `tick()`，在 `cleanup()` 发出 `LEAVE_ALT` 之后又 `render_frame` 一帧 → 进度条画到主屏。修复：`tick()` 开头 `if self.cleaned || self.exit_code.is_some() { return; }`；`render_frame()` 开头 `if self.cleaned { return; }`；`start_tui` 按键处理之后立即 `if self.exit_code.is_some() { break; }`。回归：`app_behaviour::tick_after_quit_does_not_render_or_touch_state`；`scripts/test-terminal.py` 第 4 项「q while playing」断言 LEAVE_ALT 之后无任何输出 → 4/4。
- 计数：`cargo test` **120 passed / 0 failed** = 69 lib + 21 `app_behaviour` + 11 `args_and_keys` + 1 `golden_frames` + 4 `oneshot_config` + 9 `playlists` + 2 `remote_app` + 3 `remote_http`；WSL/Linux 119/0。

## 2027-01-01：歌单改回纯外部只读 `.m3u8`，左栏上半分类树 + 下半歌单，同屏用 `[` `]` 循环

- 用户决定（2027-01-01）：「还是转为.m3u8歌单吧，就不在程序搞了，在程序外单独配置歌单。这样程序可以简洁些。然后歌单就在文件夹那一列和文件夹一起显示选择，只是分为上下两个部分」；选择方式：`[` `]` 一路循环。
- 程序不再写歌单：`playlists.rs` 删 `entry_for`/`format_m3u8`/`write_file`/`sanitize_name`/`Resolved.entry_indices`（只留解析、`resolve{ songs, missing }`、`load_all`）；`state.rs` 删面板/输入/确认字段与类型；`app.rs` 删全部面板/提示输入/加歌/移出/删除方法及 `b`/`a`/`x` 键位。
- 左栏：`render_list` 里 `tree_lines = render_dir_tree(...) + render_playlist_section(state, tree_cols, sidebar_avail - tree.len())`（`sidebar_avail = rows-5`；有歌单才显示下半；空一行 + ` 歌单 N 个` + ` 名字 N 首`，`dir_chip` 高亮当前歌单；放不下围绕当前开窗、标题 `· cur+1/N`；分类太多退回单行导航条时歌单区仍尽量保留）。歌单作用域时分类树/导航条不高亮任何分类。
- 选择：`App::cycle_sidebar(step)` —— 候选序列 = `全部` + `state.dirs` 各节点 + `state.playlists` 各歌单，`rem_euclid` 回绕；落分类 = （若在歌单里先 `exit_playlist_scope(false)`）设 `dir_filter` + `apply_filter` + 提示 `分类：X（N 首）`；落歌单 = `activate_playlist`（保持 m3u8 顺序、提示 `歌单「X」：N 首`、远程条目按需加载）；每次先 `refresh_playlists()` 重读（外部编辑/新增/删除即时生效；当前歌单被删则安静退回曲库），最后 `save_play_state(true)`；`Esc` 回曲库/`config.playlist` 重启恢复不变。
- `help_items`：无面板分支、无 b/a/x；`[]` 在有歌单时显示 `分类/歌单`（无歌单仍 `分类`，27 帧 golden 不变）；歌单作用域尾追加 `Esc 回曲库`；`?` 隐藏后仍只留 `? 提示`（不变）。
- 测试：`tests/playlists.rs` 重写 6 项（同屏两段+高亮；`[` `]` 全序列/反向/回绕/Esc/`bax` 无副作用/不改写文件；外部编辑/新增/删除即时生效；重启恢复；本地+远程+缺失只读；21 张歌单窄屏窗口化）；`src/playlists.rs` 单测 6 项。`cargo test` **117/0**（69 lib + 21 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 6 playlists + 2 remote_app + 3 remote_http；WSL 116/0）；fmt/clippy 通过；`--selftest --ao null` 7.26 s、`--rendertest` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `pl_side_r32.py` 验证新左栏与 `[` `]` 循环全通过。


## 2027-01-01 晚：撤销 `?` 隐藏提示条（帮助条恢复常显）

- 用户：「关于隐藏提示那部分也感觉不需要了，本来是感觉提示键太多，但不久前才想清楚，还是得保持简单」。此前 2026-12-30「帮助条 `?` 显示/隐藏」与「提示隐藏后保留 `?` 提示 开关」两节的 `?` 相关行为全部作废，其余（歌单持久化、quit 后不补帧、歌单改版）保留。
- 代码：`state.rs` 删 `show_hints`；`config.rs::play_state_record` 去掉 `show_hints` 参数与 `showHints` 写入；`app.rs` 删 `showHints` 读取、`"?" => toggle_hints()` 与 `toggle_hints()`；`render.rs` 删 `help_items` 末尾 `? 提示`、恢复 `render_lines` 始终 `render_help(...)`、删 `hint_toggle_line()`；旧 `showHints` 键被忽略。
- 测试：删 `render::tests::hints_can_be_hidden_but_contextual_help_stays`；`app_behaviour::question_mark_toggles_hints_and_persists` → `question_mark_is_no_longer_a_hints_toggle`（`?` 无消息且不写盘，`showHints` 不再出现在配置里；搜索框内 `?` 仍为普通字符）；`tests/golden/list__200x30.txt`、`lyrics__200x30.txt` 恢复为不含 `? 提示` 的 Node 基线；27 帧 golden 全部通过。
- 计数：`cargo test` Windows **116/0**（68 lib + 21 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 6 playlists + 2 remote_app + 3 remote_http）；WSL **115/0**（67 lib）；fmt/clippy 通过；`--selftest --ao null` 6.79 s、`--rendertest` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `pl_side_r33.py` 24 项 ALL PASS（含歌单左栏/`[` `]` 循环未受影响，`?` 后底栏仍是完整提示条、无消息、配置无 `showHints`）。


## 2027-01-01 晚：重构（`cli.rs` 拆分 + `render` 只依赖 `PlaybackView` 快照）

- 先提交当前功能批（`2b2ccad`：歌单改版 + 撤销 `?` + 歌单持久化/退出不补帧），再做纯结构重构，行为/输出不变。
- `src/cli.rs`（新）：`parse_args`、`js_parse_int/number/parse_float`、`ask_for_dir`、`print_usage_short`、`print_help`、`merge_config_into_opts`、`run_main`；`find_tool` → `toolsearch::find_tool`；`main.rs` 调 `tp::cli::run_main`；`tests/args_and_keys.rs` 改 `use tp::cli::parse_args`，`tests/playlists.rs` 改 `cli::merge_config_into_opts`。`app.rs` 只剩运行时状态机（2,587 → 1,917 行）。
- `PlaybackView`（`state.rs`，`{ state, speed, volume, pos, dur }`）：`App::playback_view()` 每帧从后端读一次；`render_lines/render_list/render_now_playing/progress_line` 改收 `Option<&PlaybackView>`；`render.rs` 不再依赖 `MpvBackend`；`selftest.rs`、`golden_frames.rs`、render 单测改为传快照（golden 值：playing/1.0/80.0/12.3/200.0，27 帧逐行不变）。
- 新增 `app_behaviour::playback_view_is_a_pure_snapshot_of_backend`（`None` 无后端；五字段；值拷贝解耦后续后端变化；Default = stopped/1x）。
- 计数：`cargo test` Windows **117/0**（68 lib + 22 app_behaviour + 11 args_and_keys + 1 golden_frames + 4 oneshot_config + 6 playlists + 2 remote_app + 3 remote_http）；WSL **116/0**（67 lib）；fmt/clippy 通过；`--selftest --ao null` 6.79 s、`--rendertest` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `pl_side_r33.py` 24 项 ALL PASS。


## 2027-01-01 第二轮重构：`render_list` 拆分、`state.songs` 单写入口、`app` 目录模块

- `render.rs`：`render_list`（518 行）拆为 `list_layout` / `list_header_lines` / `build_list_sidebar` / `build_display_rows` / `build_list_rows` / `list_heading` / `list_lyric_rows`，`render_list` 约 111 行只做编排；输出不变（27 帧 golden + 全部渲染断言通过）。
- `app`：`sync_lib_songs()` 成为 `state.songs` 唯一写入口（exit_playlist_scope / rescan / switch_lib / poll_remote 四处改调它）；`app.rs` → `app/{mod,catalog,playback,keys}.rs`（647 / 622 / 438 / 239 行）；跨子模块辅助 `sync_lib_songs`、`reload_scope_songs`、`on_lyrics_fetched`、`poll_events` 为 `pub(super)`。
- 计数不变：Windows **117/0**、WSL **116/0**；fmt/clippy 通过；`--selftest --ao null` 6.78 s、`--rendertest` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `pl_side_r33.py` 24 项 ALL PASS。release `tp.exe` 5,312,512 B（sha256 `DCAB9EFC…1C1F`）。


## 2027-01-01 第三轮重构：`render_now_playing` 拆分、`app/eq_panel.rs`、`app/tui.rs`

- `render.rs`：`render_now_playing`（231 行）拆为 `push_no_song_empty` / `now_playing_head_lines` / `lyrics_area_height` / `lyric_view_lines` / `lyrics_placeholder_lines`，`render_now_playing` 约 72 行只做编排；输出与 27 帧 golden 完全一致。
- `app/`：新增 `eq_panel.rs`（84 行，均衡器面板交互）与 `tui.rs`（312 行，`tick`/`render_frame`/渲染查询/`cleanup`/`quit`/`start_tui`）；`app/mod.rs` 268 行（App 字段/new/通用/持久化）；子模块共 6 个（catalog/playback/tui/keys/eq_panel/mod）。
- 计数不变：Windows **117/0**、WSL **116/0**；fmt/clippy 通过；`--selftest --ao null` 6.78 s、`--rendertest` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `pl_side_r33.py` 24 项 ALL PASS；release `tp.exe` 5,314,560 B（sha256 `59A65FCF…6A1B`）。


## 2027-01-01 第四轮重构（小步）：`group_view` 拆分、`app/playlist_scope.rs`

- `render.rs`：`build_display_rows` 拆出 `group_view`（分桶/排序/相对组名，约 68 行）、`parent_group`、`group_prefix`；本函数只构造展示行（约 64 行）。
- `app/`：从 `catalog.rs` 拆出 `playlist_scope.rs`（116 行，只读 `.m3u8` 歌单作用域：refresh/reload/activate/exit/restore）；`catalog.rs` 约 512 行；`app/` 共 7 个文件。
- 计数不变：Windows **117/0**、WSL **116/0**；fmt/clippy 通过；`--selftest --ao null` 6.78 s、`--rendertest` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `pl_side_r33.py` 24 项 ALL PASS；release `tp.exe` 5,315,072 B（sha256 `E84C7AD8…48B3`）。


## 2027-01-01 第五轮重构（小步）：`split_keys` 归位、`collection.rs`/`metadata.rs`、`render` 三个中函数拆分

- `app/`：`split_keys` → `keys.rs`（`pub use keys::split_keys` 保持路径）；`catalog.rs` → `collection.rs`（约 350 行：左栏循环/重扫/分类过滤/本地·远程切库）+ `metadata.rs`（约 168 行：元数据队列/歌词）；`mod.rs` 229 行；共 8 个文件（mod/collection/metadata/playlist_scope/playback/tui/keys/eq_panel）。
- `render.rs`：`progress_line` → `progress_texts`；`render_eq_panel` → `eq_panel_head_lines`/`eq_panel_window`/`eq_bar`；`list_header_lines` → `list_empty_text`/`list_playing_line`；输出不变（27 帧 golden 通过）。
- 计数不变：Windows **117/0**、WSL **116/0**；fmt/clippy 通过；`--selftest --ao null` 6.78 s、`--rendertest` 28 组 0 超宽；`test-terminal.py` 4/4；真实 PTY `pl_side_r33.py` 24 项 ALL PASS；release `tp.exe` 5,316,096 B（sha256 `4CC5A4BD…A448`）。


## 2027-01-02 修复「两行进度条 / 列表错位」残影（TUI 期间禁止裸写 stderr）

- 根因：远程库启动静默预取失败时 `poll_remote` 用 `eprintln!` 写 stderr（此时已在备用屏）→ 换行顶滚整屏 → 差分重绘按旧坐标覆盖，旧进度条/旧行残留。真实 Windows Terminal 1972×1094 复现（远程 502）；修复后同场景单行进度条、布局正确，顶部短暂显示「连不上远程库：远程库返回 502」。
- 改动：`poll_remote` 错误统一 `say`；`ui.rs` 新增 `TUI_ACTIVE`/`set_tui_active`/`tui_active`/`stderr_warn`；`tui.rs` 在 `start_tui`/`cleanup` 维护标记，渲染错误改 `stderr_warn`；`config.rs` 4 处读写失败 eprintln 改 `stderr_warn`；新增回归 `remote_app::silent_remote_failure_is_shown_as_message_not_raw_stderr`。
- 测试：Windows **118/0**（68 lib + 22 app_behaviour + 11 args_and_keys + 1 golden + 4 oneshot + 6 playlists + 3 remote_app + 3 remote_http）、WSL **117/0**；fmt/clippy 通过；`--selftest --ao null` 6.80 s、`--rendertest` 28 组 0 超宽；`test-terminal.py` 4/4；release `tp.exe` 5,321,728 B（sha256 `811E09F1…EB82`）。
