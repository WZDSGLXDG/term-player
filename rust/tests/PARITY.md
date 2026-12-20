# Node 431 条断言 → Rust 覆盖对照表

Node 基线：`test/run-tests.js`（2026-12-20，431 通过 / 0 失败，31 个断言块）。
状态：✅ 有对应自动测试（快照/单测/集成）；🟡 行为已移植，自动覆盖部分条目或由 golden 帧/自检/手测间接覆盖；⬜ 尚未自动化。
条数是按 `ok(`/`eq(` 行首静态统计（循环内的断言运行时计数更多，总计 431）。

Rust 侧自动测试共 64 项（`cargo test`）：54 lib 单测 + 9 `tests/app_behaviour.rs` 集成测试 + 1 `tests/golden_frames.rs`（27 帧逐行全等）。
另有手工/端到端验证：`--rendertest` 28 组矩阵 0 超宽；`--selftest` 全过（约 6.8 s）；`--help`/`--show-config` 与 Node 逐字节一致；Windows Terminal + pwsh 7 实际 TUI 操作。

| # | Node 断言块（条数） | Rust 覆盖 | 状态 |
|---|---|---|---:|
| 1 | 参数解析（7） | `app::parse_args`（`src/app.rs:111`）；`--help`/`--show-config` 输出已与 Node 对照，尚无逐条单测 | 🟡 |
| 2 | 按键序列解析（6） | `app::split_keys`（`src/app.rs:509`）；方向键/空格等已在 TUI 实测；无单测 | 🟡 |
| 3 | 路径规范化（3） | `paths.rs`: `resolve_is_lexical_and_absolute`、`key_normalizes_case_on_windows`、`relative_descendant` | ✅ |
| 4 | 库扫描（2） | `library.rs`: `audio_extensions`、`zh_paths_sorted_like_node` | ✅ |
| 5 | 按键行为（11） | `tests/app_behaviour.rs` 导航/搜索/分类/模式/音量/EQ/切换；`--selftest` 播放控制 | 🟡 |
| 6 | 搜索过滤（6） | `app_behaviour::search_input_filters_and_clears`、`apply_filter` 移植 | 🟡 |
| 7 | 歌词时序（6） | `lyrics.rs`: `parse_multi_timestamp_and_offset`；`render.rs`: `lrc_index_binary_search` | ✅ |
| 8 | 歌词头部噪音（10） | `lyrics.rs`: `parse_basic_with_header_noise`、`norm_strips_numbers_and_brackets` | ✅ |
| 9 | 歌词匹配（3） | `lyrics.rs`: `match_exact_and_fuzzy`、`keys_of_title_artist`；自检命中 score=100 | ✅ |
| 10 | 刷新后光标位置（12） | `render.rs`: `draw_frame_full_and_diff`、`clip_visible_*`、`pad_visible_*`；golden 27 帧 | 🟡 |
| 11 | 分类切换（17） | `app_behaviour::dir_filter_cycles_and_shows_only_direct_children`、`library::dirs_have_ancestors_and_direct_counts`、`numeric_sorting` | 🟡 |
| 12 | 播放模式（20） | `app_behaviour::play_modes_cycle_and_shuffle_deck_keeps_current_last`；`--selftest` | 🟡 |
| 13 | 远程库 song 形状（11） | `remote.rs`: `to_song_builds_urls`；`app.rs` 远程字段移植 | 🟡 |
| 14 | 本地库 / 远程库切换（14） | `app_behaviour::switch_lib_moves_between_local_and_remote` | 🟡 |
| 15 | 元数据磁盘缓存（17） | `probe.rs`: `disk_cache_roundtrip_and_evict`、`parse_probe_json_extracts_meta` | 🟡 |
| 16 | 切歌并发（5） | 逻辑已移植（load_seq 守卫），无并发自动化测试；`--selftest` 只覆盖单路 | ⬜ |
| 17 | 远程歌的载入超时（2） | 已移植（本地 4 s / 远程 30 s），无自动化测试 | ⬜ |
| 18 | 列表显示名（未探测元数据时）（7） | `format.rs`: `display_name_strips_number_and_tail`、`label_prefers_meta_title`、`info_bits_order` | ✅ |
| 19 | 搜索输入框（11） | `app_behaviour::search_input_filters_and_clears`；`render.rs::help_input_box_widths_and_cursor`；golden `list-search` | ✅ |
| 20 | 记忆播放进度（23） | `config.rs`: `resume_rules`、`play_state_record_rules`；`app_behaviour::save_play_state_writes_resume_point_and_eq` | ✅ |
| 21 | 进度条（6） | `render.rs`: `progress_bar_width_and_pulse`、`progress_line_adapts_to_width`、`progress_line_shows_raw_pos_and_pct_like_node` | ✅ |
| 22 | 歌词高亮（只高亮当前句）（6） | `render.rs::lrc_index_binary_search`；golden `lyrics*` 帧 | 🟡 |
| 23 | 歌词索引延迟加载（4） | `src/app.rs` 延迟建索引；golden `list-loading`、`lyrics-loading`；无独立单测 | 🟡 |
| 24 | 远程库没有歌词时别说「没有找到歌词文件」（3） | golden `remote-nolrc`；`render.rs` | 🟡 |
| 25 | 渲染宽度（14） | `render.rs` 三组宽度循环（120/100/84/80/76/70/60/40/20 × 30/24/20/18/10）+ `--rendertest` 矩阵 + golden 帧 | ✅ |
| 26 | 窄屏、长目录名与空列表（回归）（3） | `render.rs::tree_layout_and_selection`、`lyric_view_empty_states`；golden `list__40x20` 等 | ✅ |
| 27 | 差分重绘（3） | `render.rs`: `draw_frame_full_and_diff`、`draw_frame_empty_lines_full_redraw` | ✅ |
| 28 | 渲染宽度：84 列（2） | 宽度循环已含 84 列；`--rendertest` 可另行指定 | ✅ |
| 29 | 分类树（25） | `render.rs`: `tree_layout_and_selection`、`root_bucket_shows_root_dir_label_without_filter`；golden 列表帧 | 🟡 |
| 30 | 列表按文件夹分组（16） | golden 列表帧、`render.rs` 测试；`--rendertest` | 🟡 |
| 31 | 歌词索引增量重建（14） | `lyrics.rs` 索引复用逻辑；`--selftest` 打印「复用 1 个 / 重解析 0 个」 | 🟡 |
| 32 | 均衡器（10 段 + 前置/低音/高音/限幅）与 100% 以上音量（33） | `eq.rs`: `filter_independent_limiter`、`filter_order_matches_node`、`clamp_rounding`、`items_have_14_entries`；`app_behaviour::eq_panel_keys_adjust_and_toggle`、`volume_keys_step_*` | ✅ |
| 33 | 均衡器面板的渲染（13） | `render.rs`: `eq_panel_renders_and_scrolls`、`eq_panel_header_ansi_matches_node`；golden `eq-*` | ✅ |

## 还需补齐的自动化（对应上表 ⬜/🟡 重点）

1. `parse_args` 边界（未知参数、`--remote-bitrate`、`--eq-gains` 等）的 Rust 单测。
2. `split_keys` 转义序列单测（方向键、PageUp/Down、未知 CSI）。
3. 切歌并发（慢载入被后发起的载入覆盖）与远程 30 s 超时（可用参数缩短）。
4. 分类切换/播放模式的逐条断言可继续从 Node 测试对搬。
5. 远程库端到端（`/api/list`、`/api/lyrics`、`/media`）需要 share-music 实例；当前只有 URL 形状单测。

## 其他验证

- 与 Node 对照：`rust/tests/golden_frames.rs` 27 帧逐行相等（去 ANSI）；`--help`、`--show-config` 逐字节相同。
- `--rendertest`：120/100/80/76/70/60/40 × 30/24/20/18 共 28 组，0 超宽。
- `--selftest`：6.82 s，本地 mpv 播放 1.5 s、seek、暂停 0.8 s 漂移 0、恢复、2x 倍速、暂停载入、文件监视全 OK。
- Node `test/run-tests.js` 仍 431 通过 / 0 失败（Node 版未改动）。
