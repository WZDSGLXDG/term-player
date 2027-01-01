//! 终端渲染：一帧的构造、差分重绘、进度条、歌词区、列表区。
//! 逐条对齐 Node 版 lib/render.js：只读 state / playback / opts，不改它们。
//!
//! 与 Node 的差别只在「时间」和「输出」：
//! - Node 里 `Date.now()` 的用途（消息过期、进度条脉冲帧、输入光标）统一用传入的 `now_ms`；
//! - Node 直接写 stdout / 读全局 `lastFrame`，这里拆成纯函数 `render_lines`（返回整帧）和
//!   `draw_frame`（按 `full_redraw` / `last_frame` 做整帧或差分输出）。

use crate::eq::{self, EqKind};
use crate::format::{fmt_info, song_artist, song_label};
use crate::library::{Song, ROOT_DIR_NAME};
use crate::state::{Lrc, Opts, PlaybackView, State};
use crate::ui;
use std::collections::HashMap;
use std::path::MAIN_SEPARATOR;

/// 一帧的渲染结果：`lines` 恰好是整屏 `rows` 行（已按 `cols` 裁到可见宽度）；
/// `cursor_col` 是输入模式下硬件光标应放的 1-based 列号，0 表示不显示光标。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderFrame {
    pub lines: Vec<String>,
    pub cursor_col: usize,
}

/// 兼容别名：渲染模块内部与最初约定里叫 `Frame`，app.rs 里叫 `RenderFrame`。
pub type Frame = RenderFrame;

// ---------------- 小工具 ----------------

/// JS `Math.round`：.5 向正无穷取整（Rust 的 f64::round 是远离零，负数会差一格）。
fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// JS 的真值判断（0 / NaN 为假；Infinity 为真）。
fn truthy_num(v: f64) -> Option<f64> {
    if v != 0.0 && !v.is_nan() {
        Some(v)
    } else {
        None
    }
}

fn spaces(n: isize) -> String {
    " ".repeat(n.max(0) as usize)
}

/// `state.dirFilter` 的「真值」视图：Rust 侧用 `None` 表示「全部」，空串也当成没选。
fn eff_dir_filter(state: &State) -> Option<&str> {
    state.dir_filter.as_deref().filter(|s| !s.is_empty())
}

fn root_name(state: &State) -> &'static str {
    if state.lib == "remote" {
        "远程库"
    } else {
        "全部"
    }
}

/// 播放模式 id -> 帮助条上显示的标签（对应 Node `PLAY_MODES` / `playModeInfo()`）。
fn play_mode_label(id: &str) -> &'static str {
    match id {
        "all" => "循环",
        "one" => "单曲",
        "shuffle" => "随机",
        _ => "循环",
    }
}

/// 把带颜色的串补空格到指定显示宽度。`ui::width` 会把 ESC 序列的字符也算进去，
/// 所以先剥颜色再量，否则右栏会被推走几列（并排三栏全靠它对齐）。
fn pad_visible(s: &str, w: isize) -> String {
    let cur = ui::width(&ui::strip_ansi(s)) as isize;
    if cur >= w {
        s.to_string()
    } else {
        format!("{}{}", s, " ".repeat((w - cur) as usize))
    }
}

/// 兜底裁到可见宽度：保留转义序列（不占列），按显示宽度累计到 max 就停。
/// 用在最上面那行「标题 + 提示」和进度条——它们由固定字串拼出来，极端窄屏/超长消息
/// 仍可能超宽，不能靠调用方逐处算预算。
fn clip_visible(s: &str, max: isize) -> String {
    if s.is_empty() || max <= 0 {
        return String::new();
    }
    let max = max as usize;
    let bytes = s.as_bytes();
    let mut out = String::new();
    let mut w = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            // CSI 序列整体照抄：从 ESC [ 到第一个 ASCII 字母（含）为止，不占宽度。
            let mut j = i + 2;
            while j < bytes.len() && !bytes[j].is_ascii_alphabetic() {
                j += 1;
            }
            j = (j + 1).min(bytes.len());
            out.push_str(&s[i..j]);
            i = j;
            continue;
        }
        let ch = s[i..].chars().next().unwrap();
        // Node 的 `U.width(s[i])` 对 '\t' 会先展开成 4 个空格，这里保持一致。
        let cw = if ch == '\t' {
            ui::TAB_WIDTH
        } else {
            ui::char_width(ch as u32)
        };
        if w + cw > max {
            out.push_str(ui::RESET);
            return out;
        }
        out.push(ch);
        w += cw;
        i += ch.len_utf8();
    }
    out
}

// ---------------- 歌词索引 ----------------

pub fn current_lrc_index(lrc: Option<&Lrc>, pos: f64) -> i32 {
    let Some(lrc) = lrc else {
        return -1;
    };
    let lines = &lrc.lines;
    if lines.is_empty() {
        return -1;
    }
    let mut lo: isize = 0;
    let mut hi: isize = lines.len() as isize - 1;
    let mut ans: i32 = -1;
    while lo <= hi {
        let mid = (lo + hi) >> 1;
        if lines[mid as usize].t <= pos {
            ans = mid as i32;
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    ans
}

// ---------------- 进度条 ----------------

/// 进度条：实心块 + 脉动播放头，比细线显眼。宽度恰好 `max(4, w)` 列。
pub fn progress_bar(pos: f64, dur: f64, w: usize, now_ms: u64) -> String {
    let r = if dur > 0.0 { pos / dur } else { 0.0 };
    let ratio = r.clamp(0.0, 1.0);
    let width = w.max(4) as isize;
    let filled = js_round(ratio * width as f64) as isize;
    let pulse: &str = ["█", "▓", "▒"][((now_ms / 350) % 3) as usize];
    let mut s = String::new();
    if filled > 0 {
        s.push_str(&ui::fg(44));
        s.push_str(&"█".repeat((filled - 1).max(0) as usize));
        s.push_str(ui::BOLD);
        s.push_str(&ui::fg(51));
        s.push_str(if dur > 0.0 { pulse } else { "█" });
        s.push_str(ui::RESET);
        if filled < width {
            s.push_str(&ui::fg(236));
            s.push_str(&"─".repeat((width - filled).max(0) as usize));
            s.push_str(ui::RESET);
        }
    } else {
        // 0% 时播放头占用 1 列，剩余必须减 1，否则整条会宽一格
        s.push_str(&ui::fg(52));
        s.push_str(if dur > 0.0 { pulse } else { "▏" });
        s.push_str(ui::RESET);
        s.push_str(&ui::fg(236));
        s.push_str(&"─".repeat((width - 1).max(0) as usize));
        s.push_str(ui::RESET);
    }
    s
}

/// 进度行右侧三档文案的素材：时间、状态图标+百分比+倍速、音量。
struct ProgressTexts {
    time: String,
    pct: String,
    vol: String,
    icon: &'static str,
    speed: String,
    paused: bool,
}

/// 从播放快照取进度行要显示的文字（图标：▶ 播放 / ‖ 暂停 / ■ 停止；倍速非法时按 1x）。
fn progress_texts(playback: Option<&PlaybackView>, pos: f64, dur: f64) -> ProgressTexts {
    let st: String = match playback {
        Some(p) => p.state.clone(),
        None => "stopped".to_string(),
    };
    let icon: &'static str = if st == "playing" {
        "▶"
    } else if st == "paused" {
        "‖"
    } else {
        "■"
    };
    let pct: i64 = if dur > 0.0 {
        js_round((pos / dur) * 100.0) as i64
    } else {
        0
    };
    let time = format!("{} / {}", ui::fmt_time(pos), ui::fmt_time(dur));
    let spd: f64 = match playback {
        Some(p) => {
            let v = p.speed;
            if v != 0.0 && !v.is_nan() {
                v
            } else {
                1.0
            }
        }
        None => 1.0,
    };
    let speed = format!("{}x", if spd > 0.0 { spd } else { 1.0 });
    let vol = match playback {
        Some(p) => format!("vol {}", p.volume),
        None => String::new(),
    };
    let pct = format!("{} {:>3}% {}", icon, pct, speed);
    ProgressTexts {
        time,
        pct,
        vol,
        icon,
        speed,
        paused: st == "paused",
    }
}

/// 进度条那一行：列表视图和歌词视图共用，保证两种视图都能看到进度。
/// 右侧信息按可用宽度分三档：完整 → 去掉音量 → 只留状态和倍速。
pub fn progress_line(
    _state: &State,
    playback: Option<&PlaybackView>,
    _opts: &Opts,
    cols: usize,
    pos: f64,
    dur: f64,
    now_ms: u64,
) -> String {
    let cols_i = cols as isize;
    let t = progress_texts(playback, pos, dur);
    let fixed: isize = 1 + 1 + ui::width(&t.time) as isize + 1; // 前导空格 + 条与时间之间的空格 + 时间 + 空格
    let mut right_txt = if !t.vol.is_empty() {
        format!("{}  {}", t.pct, t.vol)
    } else {
        t.pct.clone()
    };
    let mut bar_w: isize = cols_i - 1 - fixed - ui::width(&right_txt) as isize;
    if bar_w < 12 && !t.vol.is_empty() {
        right_txt = t.pct.clone();
        bar_w = cols_i - 1 - fixed - ui::width(&right_txt) as isize;
    }
    if bar_w < 10 {
        right_txt = format!("{} {}", t.icon, t.speed);
        bar_w = cols_i - 1 - fixed - ui::width(&right_txt) as isize;
    }
    let bar_w = bar_w.max(4) as usize;
    // 固定字串（时间/倍速/音量）在 20 列这种极限宽度下仍然放不下，最后按可见列硬裁一次
    let mut line = String::from(" ");
    line.push_str(&progress_bar(pos, dur, bar_w, now_ms));
    line.push(' ');
    line.push_str(&ui::fg(252));
    line.push_str(&t.time);
    line.push_str(ui::RESET);
    line.push(' ');
    line.push_str(&ui::fg(if t.paused { 214 } else { 114 }));
    line.push_str(&right_txt);
    line.push_str(ui::RESET);
    clip_visible(&line, cols_i)
}

// ---------------- 分类树 / 导航条 ----------------

/// 分类项的选中态（平铺条和树共用）：选中反显，其余灰色。
fn dir_chip(plain: &str, active: bool) -> String {
    if active {
        format!(
            "{}{}{}{}{}",
            ui::bg(24),
            ui::BOLD,
            ui::fg(195),
            plain,
            ui::RESET
        )
    } else {
        format!("{}{}{}", ui::fg(245), plain, ui::RESET)
    }
}

/// 分类导航条（平铺）：全部 · 流行 96 · 摇滚 58 …，当前分类反显。
/// 只在分类多到树放不下时退回用它；正常走下面的 renderDirTree。
fn render_dir_bar(state: &State, cols: usize) -> String {
    let mut items: Vec<(Option<&str>, usize)> = vec![(None, state.songs.len())];
    for d in &state.dirs {
        items.push((Some(d.name.as_str()), d.count));
    }
    let mut line = String::from(" ");
    let mut used: isize = 1;
    let sep_plain = "  ·  ";
    let sep_w = ui::width(sep_plain) as isize;
    let eff = eff_dir_filter(state);
    for (i, (name, count)) in items.iter().enumerate() {
        let label = match name {
            None => format!("{} {}", root_name(state), count),
            Some(n) => format!("{} {}", n, count),
        };
        let plain = format!(" {} ", label);
        let plain_w = ui::width(&plain) as isize;
        let need = plain_w + if i > 0 { sep_w } else { 0 };
        if used + need > cols as isize - 2 && i > 0 {
            line.push_str(&ui::fg(238));
            line.push_str(" …");
            line.push_str(ui::RESET);
            break;
        }
        if i > 0 {
            line.push_str(&ui::fg(238));
            line.push_str(sep_plain);
            line.push_str(ui::RESET);
            used += sep_w;
        }
        let active = state.playlist_scope.is_none()
            && match name {
                None => eff.is_none(),
                Some(n) => eff == Some(*n),
            };
        line.push_str(&dir_chip(&plain, active));
        used += plain_w;
    }
    line
}

struct DirTreeItem {
    name: Option<String>,
    #[allow(dead_code)]
    count: usize,
    prefix: String,
    label: String,
}

fn parent_dir(n: &str) -> Option<String> {
    n.rfind(MAIN_SEPARATOR).map(|i| n[..i].to_string())
}

/// 分类树的数据：全部 → 一级文件夹 → 二级文件夹 …
/// 分类本身就是一串路径（中V\眠），按树排：父分类在上、子分类缩进，├─/└─ 表示同级里的先后。
/// `last_child` 用来决定最后一个孩子画 └─，以及每层祖先前缀画「│」还是空格；
/// `state.dirs` 已是 DFS 序，所以「同一父下的最后一个」= 该父后面第一个不同父之前的那一个。
fn dir_tree_items(state: &State) -> Vec<DirTreeItem> {
    let mut items = vec![DirTreeItem {
        name: None,
        count: state.songs.len(),
        prefix: String::new(),
        label: format!("{} {}", root_name(state), state.songs.len()),
    }];
    let mut last_child: HashMap<Option<String>, String> = HashMap::new();
    for d in &state.dirs {
        last_child.insert(parent_dir(&d.name), d.name.clone());
    }
    let sep = MAIN_SEPARATOR.to_string();
    for d in &state.dirs {
        let segs: Vec<&str> = d.name.split(MAIN_SEPARATOR).collect();
        let mut prefix = String::new();
        for i in 1..segs.len() {
            let anc = segs[..i].join(&sep);
            let is_last =
                last_child.get(&parent_dir(&anc)).map(|s| s.as_str()) == Some(anc.as_str());
            prefix.push_str(if is_last { "   " } else { "│  " });
        }
        let is_last =
            last_child.get(&parent_dir(&d.name)).map(|s| s.as_str()) == Some(d.name.as_str());
        prefix.push_str(if is_last { "└─" } else { "├─" });
        items.push(DirTreeItem {
            name: Some(d.name.clone()),
            count: d.count,
            prefix,
            label: format!("{} {}", segs[segs.len() - 1], d.count),
        });
    }
    items
}

/// 树形分类区：一行一个分类，纯竖排。宽度由调用方给（列表视图里它只占左栏），
/// 所以长名字按左栏宽度截断；层数深到窄屏放不下时，树线自己先让位（只留省略号）。
/// 分类多到会被正文挤没时返回 None，由调用方退回单行导航条：树再好看也不能吃掉正文。
fn render_dir_tree(
    state: &State,
    items: &[DirTreeItem],
    cols: isize,
    rows: usize,
) -> Option<Vec<String>> {
    // 预算按屏高给：上面有标题/正在播放/进度条，下面有提示条，列表本身至少留 6 行，
    // 所以树最多占 rows-11 行、且最多 16 行；再小就整个退回单行，把高度留给列表。
    let budget = (rows as isize - 11).clamp(2, 16);
    if items.len() as isize > budget {
        return None;
    }
    let eff = eff_dir_filter(state);
    let in_playlist = state.playlist_scope.is_some();
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        let lead: isize = if it.prefix.is_empty() { 0 } else { 1 }; // 根节点（全部）不再多缩一格
        let mut prefix = it.prefix.clone();
        let mut pw = ui::width(&prefix) as isize;
        if lead + pw + 6 > cols {
            let chars: Vec<char> = prefix.chars().collect();
            let tail: String = chars[chars.len().saturating_sub(2)..].iter().collect();
            prefix = format!("…{}", tail);
            pw = 3;
        }
        let label_max = (cols - 3 - lead - pw).max(4) as usize;
        let label = ui::trunc(&it.label, label_max);
        let active = !in_playlist
            && ((it.name.is_none() && eff.is_none())
                || (it.name.is_some() && it.name.as_deref() == eff));
        out.push(format!(
            "{}{}{}{}{}",
            spaces(lead),
            ui::fg(238),
            prefix,
            ui::RESET,
            dir_chip(&format!(" {} ", label), active)
        ));
    }
    Some(out)
}

// ---------------- 左栏下半部分：歌单（外部维护的 .m3u8，只读） ----------------

/// 左栏下半部分的歌单区：空行 + 标题（` 歌单 N 个`）+ 一行一个 ` 歌单名 N 首`，当前歌单高亮。
/// `budget` 是这块最多占几行（含空行与标题）；放不下时围绕当前歌单开小窗。
/// 程序不提供新建/改名/删除/加歌——这些直接在 `playlists/` 里改 `.m3u8` 文件。
fn render_playlist_section(state: &State, cols: isize, budget: usize) -> Vec<String> {
    let n = state.playlists.len();
    let cols = cols.max(8);
    if n == 0 || budget < 2 {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    let mut room = budget;
    if room >= 3 {
        out.push(String::new()); // 与上半部分分类树之间空一行，分成上下两块
        room -= 1;
    }
    let cur = state
        .playlist_scope
        .as_deref()
        .and_then(|s| state.playlists.iter().position(|p| p.name == s));
    let show = (room - 1).min(n);
    let top = match cur {
        Some(c) if n > show => c.saturating_sub(show / 2).min(n - show),
        _ => 0,
    };
    let title = match cur {
        Some(c) if n > show => format!(" 歌单 {} 个 · {}/{}", n, c + 1, n),
        _ if n > show => format!(" 歌单 {} 个 · 1-{}/{}", n, show, n),
        _ => format!(" 歌单 {} 个", n),
    };
    out.push(format!(
        "{}{}{}",
        ui::fg(238),
        ui::trunc(&title, cols as usize),
        ui::RESET
    ));
    for i in top..(top + show).min(n) {
        let p = &state.playlists[i];
        let active = cur == Some(i);
        let suffix = format!(" {} 首", p.entries.len());
        let name_max = (cols - 4 - ui::width(&suffix) as isize).max(2) as usize;
        let label = format!("{}{}", ui::trunc(&p.name, name_max), suffix);
        // 与分类树同一套 chip 样式：选中 = 蓝底亮青加粗；其余灰色
        let line = format!("  {}", dir_chip(&format!(" {} ", label), active));
        out.push(clip_visible(&line, cols));
    }
    out
}

// ---------------- 均衡器面板 ----------------

/// 均衡器面板：占据正文区，一行一个控件（前置 / 10 段 / 低音 / 高音 / 限幅）。
/// 终端不高时用 sel 驱动一个小窗口滚动；条形以 0 dB 为中心（│），两侧最多 ±12 dB（● 是当前值）。
/// 均衡器面板标题块：空行 + `均衡器  开/关    e / Esc 关闭` + 空行。
fn eq_panel_head_lines(on: bool) -> Vec<String> {
    let mut out = Vec::new();
    out.push(String::new());
    // Node: '  ' + bold + '均衡器' + reset + '  ' + (on ? bold + fg(81) + '开' + reset : fg(245) + '关' + reset)
    //         + fg(239) + '    e / Esc 关闭' + reset
    out.push(format!(
        "  {}{}{}  {}{}{}{}    e / Esc 关闭{}",
        ui::BOLD,
        "均衡器",
        ui::RESET,
        if on {
            format!("{}{}", ui::BOLD, ui::fg(81))
        } else {
            ui::fg(245)
        },
        if on { "开" } else { "关" },
        ui::RESET,
        ui::fg(239),
        ui::RESET
    ));
    out.push(String::new());
    out
}

/// 均衡器面板的可见窗口：以选中项为中心、至少 3 项、随高度收缩；返回 (top, show)。
fn eq_panel_window(n: isize, sel: isize, rows: usize) -> (isize, isize) {
    let r = if rows == 0 { 24 } else { rows } as isize;
    let show = 3isize.max(n.min(r - 6));
    let top = 0isize.max((sel - show / 2).min(n - show));
    (top, show)
}

/// 一个频段的滑条：`●` 在当前位置（0 dB 时不画点），`│` 在中线，其余 `─`。
fn eq_bar(g: i32, bar_w: isize, mid: isize) -> String {
    let pos = 0isize.max(
        (bar_w - 1).min(mid + js_round((g as f64 / eq::MAX_GAIN as f64) * mid as f64) as isize),
    );
    let mut bar = String::new();
    for k in 0..bar_w {
        if k == pos && g != 0 {
            bar.push('●');
        } else if k == mid {
            bar.push('│');
        } else {
            bar.push('─');
        }
    }
    bar
}

fn render_eq_panel(out: &mut Vec<String>, state: &State, cols: usize, rows: usize) {
    let cols_i = cols as isize;
    out.extend(eq_panel_head_lines(state.eq.on));
    // 给标签(8) + dB(7) + 缩进留够，剩下的都给条；太窄时条至少 9 列
    let bar_w = (cols_i - 26).clamp(9, 31);
    let mid = bar_w / 2;
    let items = eq::items();
    let n = items.len() as isize;
    let sel = (state.eq_panel.unwrap_or(0) as isize).clamp(0, n - 1);
    // 以选中项为中心开窗；渲染只读 state，不在这里回写滚动位置
    let (top, show) = eq_panel_window(n, sel, rows);
    for i in top..(top + show).min(n) {
        let idx = i as usize;
        let it = &items[idx];
        let active = i == sel;
        let head = if active {
            format!("{}{} ▶ {}", ui::fg(195), ui::BOLD, ui::RESET)
        } else {
            format!("{}   {}", ui::fg(238), ui::RESET)
        };
        let body = if active {
            format!("{}{}", ui::BOLD, ui::fg(195))
        } else {
            ui::fg(245)
        };
        let label = format!("{} ", ui::pad_end(&it.label, 8));
        if it.kind == EqKind::Limit {
            let v = if state.eq.limit { "开" } else { "关" };
            let line = format!("{}{}{}{}{}{}", head, body, label, ui::RESET, body, v);
            out.push(clip_visible(&line, cols_i));
            continue;
        }
        let g = state.eq.value_of(it);
        let bar = eq_bar(g, bar_w, mid);
        let db = format!("{}{} dB", if g > 0 { "+" } else { "" }, g);
        let line = format!(
            "{}{}{}{}{}{}{} {}",
            head,
            body,
            label,
            ui::RESET,
            body,
            bar,
            ui::RESET,
            ui::pad_start(&db, 7)
        );
        out.push(clip_visible(&line, cols_i));
    }
}

// ---------------- 帮助条 ----------------

/// 按键提示：整行深灰底做成状态条，按键名亮青加粗、说明浅灰。
/// 顺序＝截断优先级：窄屏放不下时先丢掉后面几项，所以常用键放前面；
/// `m` 那一项的说明就是当前播放模式，顺手当状态显示。
pub fn help_items(state: &State) -> Vec<(String, String)> {
    if state.eq_panel.is_some() {
        return vec![
            (
                "空格".to_string(),
                if state.eq.on { "关" } else { "开" }.to_string(),
            ),
            ("↑↓".to_string(), "选项".to_string()),
            ("←→".to_string(), "±1dB".to_string()),
            ("e".to_string(), "关闭".to_string()),
        ];
    }
    let mut items: Vec<(String, String)> = vec![
        ("空格".to_string(), "播/停".to_string()),
        (
            "m".to_string(),
            play_mode_label(&state.play_mode).to_string(),
        ),
        ("↑↓".to_string(), "选曲".to_string()),
        ("np".to_string(), "切歌".to_string()),
        ("<>".to_string(), "倍速".to_string()),
        ("←→".to_string(), "5s".to_string()),
        ("q".to_string(), "退出".to_string()),
        ("l".to_string(), "列表".to_string()),
    ];
    // 只有配了远程库才提示 r：没配的人看到这个键只会困惑
    if !state.remote_songs.is_empty() {
        items.push((
            "r".to_string(),
            if state.lib == "remote" {
                "本地"
            } else {
                "远程"
            }
            .to_string(),
        ));
    }
    // `[]` 在左栏里一路循环：全部 → 分类 → 歌单；没有歌单时与旧版一样只写「分类」
    items.push((
        "[]".to_string(),
        if state.playlists.is_empty() {
            "分类".to_string()
        } else {
            "分类/歌单".to_string()
        },
    ));
    items.push(("+-".to_string(), "音量".to_string()));
    items.push(("/".to_string(), "搜索".to_string()));
    items.push(("e".to_string(), "均衡".to_string()));
    if state.playlist_scope.is_some() {
        items.push(("Esc".to_string(), "回曲库".to_string()));
    }
    items
}

/// 底部按键提示 / 搜索输入框。返回 `(整行, 光标列)`；光标列是 1-based，0 表示不显示光标。
/// 输入框连「退化的一行纯文本」都放不下时没有框内位置，光标列返回 0。
pub fn render_help(state: &State, cols: usize) -> (String, usize) {
    let limit: isize = (cols as isize - 1).max(1); // 留 1 列：贴底行写满整行在部分终端会触发换行滚动
    if state.input_mode {
        // 输入框：固定宽度（最多 30 列），右边留白——框窄一点，「框里就是输入区」才一眼看得出来
        let head = " 搜索 ";
        let cnt = if !state.filter.is_empty() {
            format!("  {} 首", state.view.len())
        } else {
            String::new()
        };
        let mut tail = "  Enter 确认 · Esc 取消".to_string();
        let mut box_w =
            limit - ui::width(head) as isize - ui::width(&cnt) as isize - ui::width(&tail) as isize;
        if box_w < 6 {
            tail = String::new(); // 太窄就先丢说明文字
            box_w = limit - ui::width(head) as isize - ui::width(&cnt) as isize;
        }
        box_w = box_w.clamp(1, 30);
        // 连输入框都放不下时，退化成一行纯文本：宁可不好看，也不能把提示条顶出屏幕
        if limit < ui::width(head) as isize + box_w + ui::width(&cnt) as isize {
            let plain = format!("{}{}{}", head, state.filter, cnt);
            return (
                format!(
                    "{}{}{}{}{}",
                    ui::bg(236),
                    ui::fg(117),
                    ui::BOLD,
                    ui::trunc(&plain, limit.max(0) as usize),
                    ui::RESET
                ),
                0,
            );
        }
        let typed = ui::trunc(&state.filter, (box_w - 1).max(1) as usize);
        let boxed = ui::pad_end(&format!("{}▏", typed), box_w.max(0) as usize); // ▏ 是兜底光标（硬件光标会盖住它）
        let cursor_col = ui::width(head) + ui::width(&typed) + 1; // 1-based 列号
                                                                  // 不高亮：标签沿用按键名那套亮青，输入内容用正常前景色，只靠 ▏ 标位置
        let used =
            ui::width(head) as isize + box_w + ui::width(&cnt) as isize + ui::width(&tail) as isize;
        let s = format!(
            "{}{}{}{}{}{}{}{}{}{}{}{}{}{}",
            ui::bg(236),
            ui::fg(117),
            ui::BOLD,
            head,
            ui::RESET,
            ui::bg(236),
            ui::fg(252),
            boxed,
            ui::fg(214),
            cnt,
            ui::fg(250),
            tail,
            " ".repeat((limit - used).max(0) as usize),
            ui::RESET
        );
        return (s, cursor_col);
    }
    let mut line = String::new();
    let mut used: isize = 0;
    // 搜索生效（已按 Enter 确认、不在输入状态）时，把过滤条件摆在提示条最前面：
    // 顶部那行是淡灰小字，一眼看不到；这里只用一个浅暖色标出来，不额外铺背景
    if !state.filter.is_empty() {
        let tag = format!(" 搜索「{}」 {} 首 ", state.filter, state.view.len());
        let w = ui::width(&tag) as isize;
        if w <= limit {
            line.push_str(&ui::fg(215));
            line.push_str(&tag);
            used += w;
        }
    }
    for (key, desc) in help_items(state) {
        let key_txt = format!(" {} ", key);
        let desc_txt = format!("{} ", desc);
        let w = (ui::width(&key_txt) + ui::width(&desc_txt)) as isize;
        if used + w > limit {
            break;
        }
        // 按键名亮青加粗，说明浅灰；整行铺深灰底做成状态条，一眼能看出是操作提示
        line.push_str(&ui::fg(117));
        line.push_str(ui::BOLD);
        line.push_str(&key_txt);
        line.push_str(ui::RESET);
        line.push_str(&ui::bg(236));
        line.push_str(&ui::fg(250));
        line.push_str(&desc_txt);
        used += w;
    }
    let s = format!(
        "{}{}{}{}",
        ui::bg(236),
        line,
        " ".repeat((limit - used).max(0) as usize),
        ui::RESET
    );
    (s, 0)
}

// ---------------- 歌词视图（正在播放） ----------------

#[allow(clippy::too_many_arguments)]
/// 歌词视图没在播放时的一屏：一行空行 + 居中的「为什么没歌」+ 补到提示条上一行。
/// 原因分场景：库是空的 / 被搜索或分类筛掉了 / 只是还没开始播。
fn push_no_song_empty(out: &mut Vec<String>, state: &State, cols: usize, bottom: isize) {
    out.push(String::new());
    let mut why = "库里没有音频文件，或目录为空".to_string();
    if !state.view.is_empty() {
        why = "未在播放（Enter 或空格开始）".to_string();
    } else if state.playlist_scope.is_some() {
        why = if !state.filter.is_empty() {
            "歌单里没有匹配的歌（按 Esc 清掉搜索）".to_string()
        } else {
            "歌单里没有可播放的歌（[ ] 换歌单，Esc 回曲库）".to_string()
        };
    } else if !state.songs.is_empty() {
        why = if !state.filter.is_empty() {
            "没有匹配的歌（按 Esc 清掉搜索）".to_string()
        } else {
            format!("「{}」下没有歌", eff_dir_filter(state).unwrap_or("全部"))
        };
    }
    out.push(format!(
        "{}{}{}",
        ui::fg(245),
        ui::center(&why, cols),
        ui::RESET
    ));
    // 补到提示条上面一行（不是固定第 4 行起）：否则最后一行永远空着
    while (out.len() as isize) < bottom {
        out.push(String::new());
    }
}

/// 歌词视图顶部：空行 + 歌名 + 歌手/专辑（可带 [目录] 标签）+ 音频信息 + 进度条 + 分隔线。
#[allow(clippy::too_many_arguments)]
fn now_playing_head_lines(
    state: &State,
    playback: Option<&PlaybackView>,
    opts: &Opts,
    cols: usize,
    s: &Song,
    pos: f64,
    dur: f64,
    now_ms: u64,
) -> Vec<String> {
    let cols_i = cols as isize;
    let mut out: Vec<String> = Vec::new();
    out.push(String::new());
    out.push(format!(
        " {}{}{}{}",
        ui::BOLD,
        ui::fg(81),
        ui::trunc(&song_label(s), (cols_i - 2).max(0) as usize),
        ui::RESET
    ));

    let artist = song_artist(s);
    let album = s.meta.as_ref().map(|m| m.album.clone()).unwrap_or_default();
    // 目录标签要按「纯文本」宽度算预算：U.width 会把颜色转义也数进去，
    // 否则带颜色的 [relDir] 会白吃掉十几列，副标题被提前截短。
    let rel_txt = if !s.rel_dir.is_empty() {
        ui::trunc(&s.rel_dir, (cols_i - 10).max(1) as usize)
    } else {
        String::new()
    };
    let mut dir_tag = String::new();
    let dir_tag_w: isize = if !rel_txt.is_empty() {
        dir_tag = format!("{}[{}]{} ", ui::fg(238), rel_txt, ui::RESET);
        ui::width(&rel_txt) as isize + 3
    } else {
        0
    };
    let line2 = [artist.as_str(), album.as_str()]
        .iter()
        .filter(|x| !x.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" · ");
    let line2_or_name = if !line2.is_empty() {
        line2
    } else {
        s.name.clone()
    };
    out.push(format!(
        " {}{}{}{}",
        dir_tag,
        ui::fg(250),
        ui::trunc(&line2_or_name, (cols_i - 2 - dir_tag_w).max(1) as usize),
        ui::RESET
    ));
    // 三态：有数据 / 还没探到 / 探过但失败（后者不能一直写「读取中…」骗人）
    let info = fmt_info(s);
    let info_txt = if !info.is_empty() {
        info
    } else if s.url.is_some() {
        "远程库 · 无本地元数据".to_string()
    } else if s.meta_fail >= 3 {
        "读不出元信息".to_string()
    } else {
        "读取中…".to_string()
    };
    out.push(format!(
        " {}{}{}",
        ui::fg(244),
        ui::trunc(&info_txt, (cols_i - 2).max(0) as usize),
        ui::RESET
    ));

    out.push(progress_line(state, playback, opts, cols, pos, dur, now_ms));
    out.push(format!(
        " {}{}{}",
        ui::fg(237),
        "─".repeat((cols_i - 2).max(0) as usize),
        ui::RESET
    ));
    out
}

/// 歌词区高度：默认占可用高度的 70%（最少 3 行、最多 14 行），可用 `--lyrics-lines` 固定。
fn lyrics_area_height(avail: usize, lyrics_lines: usize) -> usize {
    if lyrics_lines > 0 {
        avail.min(lyrics_lines)
    } else {
        let target = js_round(avail as f64 * 0.7) as isize;
        let clamped = target.clamp(3, 14) as usize;
        avail.min(clamped)
    }
}

/// 有歌词时的行：上下留白居中、以当前句为中心滚动；当前句 195 高亮，其余 241。
fn lyric_view_lines(lrc: &Lrc, pos: f64, cols_i: isize, area: usize) -> Vec<String> {
    let idx = current_lrc_index(Some(lrc), pos);
    let lines = &lrc.lines;
    let pad_top = if lines.len() < area {
        (area - lines.len()) / 2
    } else {
        0
    };
    let mut out: Vec<String> = Vec::new();
    for _ in 0..pad_top {
        out.push(String::new());
    }
    let vis_area = area - pad_top;
    let half = vis_area / 2;
    let start = 0isize
        .max((idx as isize - half as isize).min(lines.len() as isize - vis_area as isize))
        as usize;
    for i in 0..vis_area {
        let li = start + i;
        match lines.get(li) {
            None => out.push(String::new()),
            Some(l) => {
                let txt = ui::center(
                    &ui::trunc(&l.text, (cols_i - 4).max(0) as usize),
                    (cols_i - 2).max(0) as usize,
                );
                if li as i32 == idx {
                    out.push(format!(" {}{}{}{}", ui::BOLD, ui::fg(195), txt, ui::RESET));
                } else {
                    out.push(format!(" {}{}{}", ui::fg(241), txt, ui::RESET));
                }
            }
        }
    }
    out
}

/// 没歌词时的占位行（空间不够时一条都不补：宁可这屏空着，也不能把底部提示条顶出屏幕）。
fn lyrics_placeholder_lines(
    state: &State,
    s: &Song,
    cols: usize,
    out_len: isize,
    bottom: isize,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if out_len + 1 < bottom {
        let why = if !state.lyrics_ready {
            "歌词加载中…"
        } else if s.url.is_some() {
            "远程库没有歌词"
        } else if state.lyrics_index.is_empty() {
            "没有找到歌词文件"
        } else {
            "这首歌没有匹配到歌词"
        };
        out.push(String::new());
        out.push(format!(
            "{}{}{}",
            ui::fg(242),
            ui::center(why, cols),
            ui::RESET
        ));
        if state.lyrics_ready
            && !state.lyrics_index.is_empty()
            && out_len + (out.len() as isize) < bottom
        {
            out.push(format!(
                "{}{}{}",
                ui::fg(238),
                ui::center(
                    &format!("已索引 {} 个歌词文件", state.lyrics_index.len()),
                    cols
                ),
                ui::RESET
            ));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn render_now_playing(
    out: &mut Vec<String>,
    state: &State,
    playback: Option<&PlaybackView>,
    opts: &Opts,
    cols: usize,
    rows: usize,
    s: Option<&Song>,
    pos: f64,
    dur: f64,
    now_ms: u64,
) {
    let cols_i = cols as isize;
    let bottom = rows as isize - 1; // 提示行贴最后一行，下面不再留空
    let Some(s) = s else {
        push_no_song_empty(out, state, cols, bottom);
        return;
    };
    out.extend(now_playing_head_lines(
        state, playback, opts, cols, s, pos, dur, now_ms,
    ));

    // 歌词区：剩余空间上下均分，让歌词块整体居中
    let top = out.len() as isize;
    let avail = (bottom - top).max(0) as usize;
    let area = lyrics_area_height(avail, opts.lyrics_lines);
    let margin = (avail - area) / 2;
    for _ in 0..margin {
        out.push(String::new());
    }
    if let Some(lrc) = state.lrc.as_ref() {
        out.extend(lyric_view_lines(lrc, pos, cols_i, area));
    } else {
        out.extend(lyrics_placeholder_lines(
            state,
            s,
            cols,
            out.len() as isize,
            bottom,
        ));
    }
    // 补齐到 bottom，保证提示行永远贴在最后一行
    while (out.len() as isize) < bottom {
        out.push(String::new());
    }
}

// ---------------- 列表视图 ----------------

struct Group {
    rel: String,
    idxs: Vec<usize>,
}

enum Disp {
    Group(String),
    Song { idx: usize, depth: usize, no: usize },
}

/// 版式参数：分类树 | 歌曲 | 歌词 三列，宽度不够先丢歌词（两列），再不够退回单列（树在上、列表在下）。
struct ListLayout {
    cols_i: isize,
    tree_w: isize,
    tree_w2: isize,
    mid_w: isize,
    lyric_w: isize,
    three_col: bool,
    two_col: bool,
    stacked: bool,
    tree_cols: isize,
}

fn list_layout(cols: usize) -> ListLayout {
    let cols_i = cols as isize;
    let tree_w = 26isize.min(16isize.max(js_round(cols as f64 * 0.18) as isize));
    let mid_w = 50isize.min(30isize.max(js_round(cols as f64 * 0.34) as isize));
    let lyric_w = cols_i - tree_w - mid_w - 6; // 两条 ' │ ' 各 3 列
    let three_col = cols >= 76 && lyric_w >= 24;
    let tree_w2 = 30isize.min(18isize.max(js_round(cols as f64 * 0.3) as isize));
    let two_col = !three_col && cols >= 56;
    let stacked = !three_col && !two_col;
    let tree_cols = if three_col {
        tree_w
    } else if two_col {
        tree_w2
    } else {
        cols_i - 2
    };
    ListLayout {
        cols_i,
        tree_w,
        tree_w2,
        mid_w,
        lyric_w,
        three_col,
        two_col,
        stacked,
        tree_cols,
    }
}

/// 列表视图没在播放时，头部那一行要说明「为什么空」：
/// 整个目录没歌 / 被分类或搜索筛掉 / 歌单为空，各自说清楚，别只留一片空白。
fn list_empty_text(state: &State) -> String {
    let mut empty = "未在播放（↑↓ 选曲，Enter 或空格开始）".to_string();
    if state.view.is_empty() {
        empty = if state.playlist_scope.is_some() {
            if !state.filter.is_empty() {
                "歌单里没有匹配的歌（按 Esc 清掉搜索）".to_string()
            } else {
                "歌单里没有可播放的歌（[ ] 换歌单，Esc 回曲库）".to_string()
            }
        } else if state.songs.is_empty() {
            "这个目录里没有音频文件".to_string()
        } else if !state.filter.is_empty() {
            "没有匹配的歌（按 Esc 清掉搜索）".to_string()
        } else {
            format!("「{}」下没有歌", eff_dir_filter(state).unwrap_or("全部"))
        };
    }
    empty
}

/// 列表视图顶部的当前曲信息行：` [目录] 歌名 · 歌手`（各段按可用宽度截断，永不顶出右栏）。
fn list_playing_line(cols: usize, s: &Song) -> String {
    let cols_i = cols as isize;
    let rel_max = (cols as f64 * 0.5).floor() as isize;
    let rel_txt = if !s.rel_dir.is_empty() {
        ui::trunc(&s.rel_dir, rel_max.max(1) as usize)
    } else {
        String::new()
    };
    let dir_tag_w: isize = if !rel_txt.is_empty() {
        ui::width(&rel_txt) as isize + 3 // 纯文本宽度，别把颜色转义算进去
    } else {
        0
    };
    // 歌手名可能很长（"双笙 (陈元汐)&樊棋&易言&南久" 有 24 列），不截断会把整行顶出窄屏。
    // 给它最多 45% 的剩余宽度，剩下的留给歌名。
    let room = (cols_i - 2 - dir_tag_w).max(4);
    let artist_max = ((room as f64) * 0.45).floor() as isize;
    let artist = song_artist(s);
    let artist_txt = if !artist.is_empty() && artist_max > 3 {
        ui::trunc(&artist, artist_max as usize)
    } else {
        String::new()
    };
    let tail = if !artist_txt.is_empty() {
        format!(" · {}", artist_txt)
    } else {
        String::new()
    };
    let budget = (cols_i - 2 - dir_tag_w - ui::width(&tail) as isize).max(1) as usize;
    let mut line = String::from(" ");
    if !rel_txt.is_empty() {
        line.push_str(&ui::fg(238));
        line.push('[');
        line.push_str(&rel_txt);
        line.push(']');
        line.push_str(ui::RESET);
        line.push(' ');
    }
    line.push_str(ui::BOLD);
    line.push_str(&ui::fg(81));
    line.push_str(&ui::trunc(&song_label(s), budget));
    line.push_str(ui::RESET);
    line.push_str(&ui::fg(250));
    line.push_str(&tail);
    line.push_str(ui::RESET);
    line
}

/// 列表视图顶部：正在播放时是「当前曲信息行 + 进度行」两行；没在播放时是一行空态说明。
/// 当前播放 + 进度条在列表展开时也不遮挡（和歌词视图一样始终能看到）。
fn list_header_lines(
    state: &State,
    playback: Option<&PlaybackView>,
    opts: &Opts,
    cols: usize,
    now_ms: u64,
) -> Vec<String> {
    let cols_i = cols as isize;
    let Some(s) = state.playing.as_ref() else {
        let empty = list_empty_text(state);
        return vec![format!(
            " {}{}{}",
            ui::fg(240),
            ui::trunc(&empty, (cols_i - 2).max(0) as usize),
            ui::RESET
        )];
    };
    let pos = playback.map(|p| p.pos).unwrap_or(0.0);
    let dur = s
        .meta
        .as_ref()
        .and_then(|m| truthy_num(m.duration))
        .or_else(|| playback.and_then(|p| truthy_num(p.dur)))
        .unwrap_or(0.0);
    vec![
        list_playing_line(cols, s),
        progress_line(state, playback, opts, cols, pos, dur, now_ms),
    ]
}

/// 左栏：上半部分永远是分类树，下半部分是歌单（有歌单时）；两块同屏显示、共用 `[` `]` 循环选择。
/// 分类太多放不下时退回单行导航条（直接写进 `out`）并把 `stacked` 置真；歌单区仍尽量保留。
fn build_list_sidebar(
    state: &State,
    layout: &ListLayout,
    cols: usize,
    rows: usize,
    out: &mut Vec<String>,
) -> (Vec<String>, bool) {
    let mut stacked = layout.stacked;
    // 这一列最多能占的行数（和歌曲列表共用高度）：rows - 1(标题) - 1(当前曲/进度) - 1(列表头) - 1(提示条)
    let sidebar_avail = (rows as isize - 5).max(3) as usize;
    let tree_items = dir_tree_items(state);
    let mut tree_lines: Vec<String> =
        match render_dir_tree(state, &tree_items, layout.tree_cols, rows) {
            Some(mut v) => {
                if !state.playlists.is_empty() && v.len() < sidebar_avail {
                    let sec =
                        render_playlist_section(state, layout.tree_cols, sidebar_avail - v.len());
                    v.extend(sec);
                }
                v
            }
            None => {
                out.push(render_dir_bar(state, cols));
                stacked = true;
                let room = ((rows as isize - 12).clamp(2, 10)) as usize;
                render_playlist_section(state, layout.tree_cols, room)
            }
        };
    if tree_lines.len() > sidebar_avail && !stacked {
        tree_lines.truncate(sidebar_avail);
    }
    (tree_lines, stacked)
}

/// 展示行与滚动要用的派生数据：`disp` 是「组头 + 歌」的展示顺序，`song_row[歌下标]` 是它在展示行里的行号。
struct DisplayRows {
    disp: Vec<Disp>,
    song_row: Vec<Option<usize>>,
    song_indent: isize,
}

/// 把 `state.view` 按 `relDir` 分桶：桶的顺序跟分类树（`state.dirs`）一致；歌单作用域不分组（保持 m3u8 顺序）。
/// 组名 `rel` 已相对当前分类：选中「中V」时，它自己的歌显示成「(本目录)」，子文件夹只写「眠」。
fn group_view(state: &State) -> Vec<Group> {
    let playlist_mode = state.playlist_scope.is_some();
    let mut by_dir: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, it) in state.view.iter().enumerate() {
        let k = it.rel_dir.clone();
        if let Some(e) = by_dir.iter_mut().find(|(kk, _)| *kk == k) {
            e.1.push(i);
        } else {
            by_dir.push((k, vec![i]));
        }
    }
    let mut order: Vec<String> = Vec::new();
    // rebuildDirs 里根目录叫「(根目录)」，这里的桶键是空串，得对一下名字
    for d in &state.dirs {
        let k = if d.name == ROOT_DIR_NAME {
            ""
        } else {
            d.name.as_str()
        };
        if let Some((kk, _)) = by_dir.iter().find(|(kk, _)| kk == k) {
            if !order.iter().any(|o| o == kk) {
                order.push(kk.clone());
            }
        }
    }
    for (k, _) in &by_dir {
        if !order.iter().any(|o| o == k) {
            order.push(k.clone());
        }
    }
    if playlist_mode {
        return vec![Group {
            rel: String::new(),
            idxs: (0..state.view.len()).collect(),
        }];
    }

    let eff = eff_dir_filter(state);
    let rel_key = |k: &str| -> String {
        match eff {
            None => k.to_string(),
            Some(f) => {
                if k == f {
                    return String::new();
                }
                let mut pref = String::from(f);
                pref.push(MAIN_SEPARATOR);
                match k.strip_prefix(&pref) {
                    Some(rest) => rest.to_string(),
                    None => k.to_string(),
                }
            }
        }
    };
    order
        .iter()
        .map(|k| Group {
            rel: rel_key(k),
            idxs: by_dir
                .iter()
                .find(|(kk, _)| kk == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_default(),
        })
        .collect()
}

/// 组名上一级（`relDir` 是相对路径，按平台分隔符切）。
fn parent_group(rel: &str) -> Option<String> {
    rel.rfind(MAIN_SEPARATOR).map(|i| rel[..i].to_string())
}

/// 组头前缀（├─ / └─ + 祖父级的竖线）：DFS 序保证父组先出现，照着「谁是不是同级最后一个」推。
fn group_prefix(rel: &str, last_rel: &HashMap<Option<String>, String>) -> String {
    let sep_s = MAIN_SEPARATOR.to_string();
    let segs: Vec<&str> = if rel.is_empty() {
        Vec::new()
    } else {
        rel.split(MAIN_SEPARATOR).collect()
    };
    let mut prefix = String::new();
    for i in 1..segs.len() {
        let anc = segs[..i].join(&sep_s);
        let is_last = last_rel.get(&parent_group(&anc)).map(|s| s.as_str()) == Some(anc.as_str());
        prefix.push_str(if is_last { "   " } else { "│  " });
    }
    let is_last = last_rel.get(&parent_group(rel)).map(|s| s.as_str()) == Some(rel);
    prefix.push_str(if is_last { "└─" } else { "├─" });
    prefix
}

/// 把 `group_view` 的结果展开成展示行（组头 + 歌）并记录歌下标 → 展示行号；只有一组时不画组头。
fn build_display_rows(state: &State, song_col_w: isize) -> DisplayRows {
    let groups = group_view(state);
    let eff = eff_dir_filter(state);
    let mut last_rel: HashMap<Option<String>, String> = HashMap::new();
    for g in &groups {
        last_rel.insert(parent_group(&g.rel), g.rel.clone());
    }

    let song_indent: isize = if groups.len() > 1 { 2 } else { 0 }; // 歌比组头多缩两格，层级一眼可见；只有一组就别缩了
    let mut disp: Vec<Disp> = Vec::new(); // 展示行：组头 + 歌
    let mut song_row: Vec<Option<usize>> = vec![None; state.view.len()]; // 歌下标 → 展示行号（滚动要按它对齐）
    let mut song_no = 0usize; // 歌在整张列表里的序号：按展示顺序 1..N，滚动/重排都不变
    for g in &groups {
        if groups.len() > 1 {
            let segs: Vec<&str> = if g.rel.is_empty() {
                Vec::new()
            } else {
                g.rel.split(MAIN_SEPARATOR).collect()
            };
            let label: &str = if !segs.is_empty() {
                segs[segs.len() - 1]
            } else if eff.is_some() {
                "(本目录)"
            } else {
                "(根目录)"
            };
            let gp = group_prefix(&g.rel, &last_rel);
            // 组头必须在中栏宽度内截断：只拼不截会让整行顶穿右栏
            let label_w = (song_col_w - 3 - ui::width(&gp) as isize).max(1) as usize;
            let text = format!(
                " {}{}{} {}{}{}",
                ui::fg(238),
                gp,
                ui::RESET,
                ui::fg(245),
                ui::trunc(label, label_w),
                ui::RESET
            );
            disp.push(Disp::Group(text));
        }
        let depth: usize = if g.rel.is_empty() {
            0
        } else {
            g.rel.split(MAIN_SEPARATOR).count() - 1
        };
        for &i in &g.idxs {
            song_row[i] = Some(disp.len());
            song_no += 1;
            disp.push(Disp::Song {
                idx: i,
                depth,
                no: song_no,
            });
        }
    }
    DisplayRows {
        disp,
        song_row,
        song_indent,
    }
}

/// 滚动 + 中栏列表行：每行只有「标记 序号 名称」，正在播放那行额外带「歌手」，时长钉在最右 DUR_W 列右对齐。
/// 滚动按「选中那首在展示行里的位置」定窗口，组头也跟着滚，不会把选中的歌挡住。
fn build_list_rows(
    state: &State,
    disp: &[Disp],
    song_row: &[Option<usize>],
    height: usize,
    song_col_w: isize,
    song_indent: isize,
) -> Vec<String> {
    const HEAD: isize = 8; // ' ' mark ' ' 序号(3) '  '
    const DUR_W: isize = 7; // '03:18' / '--:--' / '1:02:33'
    let dur_start = song_col_w - 1 - DUR_W; // 时长起点（固定，右边留 1 列避免贴边）
    let name_area = (dur_start - HEAD - 1 - song_indent).max(6);

    let sel_row = song_row.get(state.sel).and_then(|x| *x).unwrap_or(0) as isize;
    let mut top = 0isize.max(sel_row - height as isize / 2);
    if top + height as isize > disp.len() as isize {
        top = 0isize.max(disp.len() as isize - height as isize);
    }
    let top = top as usize;

    let mut list_rows: Vec<String> = Vec::with_capacity(height);
    for i in 0..height {
        let d = match disp.get(top + i) {
            None => {
                list_rows.push(String::new());
                continue;
            }
            Some(d) => d,
        };
        let (si, depth, no) = match d {
            Disp::Group(text) => {
                list_rows.push(text.clone());
                continue;
            }
            Disp::Song { idx, depth, no } => (*idx, *depth, *no),
        };
        let it = &state.view[si];
        let is_cur = state
            .playing
            .as_ref()
            .map(|p| p.path == it.path)
            .unwrap_or(false);
        let is_sel = si == state.sel;
        let mark = if is_cur { "▶" } else { " " };
        // 远程歌不探元数据（每首都要走网络），用文件大小占位；本地照旧显示时长
        let dur_txt: String = match it.meta.as_ref().and_then(|m| truthy_num(m.duration)) {
            Some(d) => ui::trunc(&ui::fmt_time(d), DUR_W as usize),
            None => {
                if it.url.is_some() && it.size != 0 {
                    ui::trunc(&ui::fmt_size(it.size as f64), DUR_W as usize)
                } else {
                    "--:--".to_string()
                }
            }
        };

        // 歌手只给正在播放那首，最多 12 列；再窄就把歌手让掉，名称优先
        let ind = song_indent + 2 * depth as isize; // 歌比组头再缩两格/层
        let area = (name_area - 2 * depth as isize).max(1); // 缩进吃掉多少，可用宽度就少多少
        let artist_raw = song_artist(it);
        let mut artist_w: isize = if is_cur {
            12isize.min(ui::width(&artist_raw) as isize)
        } else {
            0
        };
        artist_w = artist_w.min((area - 4).max(0));
        // 行宽恒等式：ind + 16 + nameW + artist ≤ songColW（16 = 缩进后的标记/序号/间隔/时长）
        let name_w = 1isize
            .max(area.min(song_col_w - ind - 16 - if artist_w > 0 { artist_w + 1 } else { 0 }));

        let mut mid = ui::pad_end(
            &ui::trunc(&song_label(it), name_w.max(1) as usize),
            name_w.max(0) as usize,
        );
        if artist_w > 0 {
            mid.push(' ');
            mid.push_str(&ui::pad_end(
                &ui::trunc(&artist_raw, artist_w as usize),
                artist_w as usize,
            ));
        }
        let mut row = format!(
            "{} {} {:>3}  {} {}",
            spaces(ind),
            mark,
            no,
            mid,
            ui::pad_start(&dur_txt, DUR_W as usize)
        );
        if is_sel {
            row = format!(
                "{}{}{}",
                ui::REV,
                ui::pad_end(&row, song_col_w.max(0) as usize),
                ui::RESET
            );
        } else if is_cur {
            row = format!("{}{}{}", ui::fg(114), row, ui::RESET);
        }
        list_rows.push(row);
    }
    list_rows
}

/// 列表头：` 分类/歌单 · N 首（搜索：xxx）`。
fn list_heading(state: &State, cols: usize) -> String {
    let eff = eff_dir_filter(state);
    let scope = if let Some(ps) = &state.playlist_scope {
        format!("歌单 · {}", ps)
    } else {
        eff.map(|s| s.to_string())
            .unwrap_or_else(|| root_name(state).to_string())
    };
    let head_txt = format!(
        " {} · {} 首{}",
        scope,
        state.view.len(),
        if !state.filter.is_empty() {
            format!("（搜索：{}）", state.filter)
        } else {
            String::new()
        }
    );
    format!("{}{}{}", ui::fg(244), ui::trunc(&head_txt, cols), ui::RESET)
}

/// 三列视图右栏：歌词以当前行为中心滚动，跟中栏同高；没歌词时给一行居中的状态说明。
fn list_lyric_rows(state: &State, height: usize, lyric_w: isize, pos: f64) -> Vec<String> {
    let ps = state.playing.as_ref();
    let mut lyric_rows: Vec<String> = Vec::new();
    let lrc_lines: Option<&Vec<crate::lyrics::LrcLine>> = state
        .lrc
        .as_ref()
        .map(|l| &l.lines)
        .filter(|lines| ps.is_some() && !lines.is_empty());
    if let Some(lines) = lrc_lines {
        let lrc = state.lrc.as_ref().unwrap();
        let idx = current_lrc_index(Some(lrc), pos);
        let half = height as isize / 2;
        let ls =
            0isize.max((idx as isize - half).min(lines.len() as isize - height as isize)) as usize;
        for i in 0..height {
            match lines.get(ls + i) {
                None => lyric_rows.push(String::new()),
                Some(l) => {
                    let t = ui::center(
                        &ui::trunc(&l.text, (lyric_w - 2).max(4) as usize),
                        lyric_w.max(0) as usize,
                    );
                    if (ls + i) as i32 == idx {
                        lyric_rows.push(format!("{}{}{}{}", ui::BOLD, ui::fg(195), t, ui::RESET));
                    } else {
                        lyric_rows.push(format!("{}{}{}", ui::fg(241), t, ui::RESET));
                    }
                }
            }
        }
    } else {
        let remote_song = ps.map(|p| p.url.is_some()).unwrap_or(false);
        let txt = if !state.lyrics_ready {
            "歌词加载中…"
        } else if remote_song {
            "远程库没有歌词"
        } else if ps.is_some() {
            "这首歌没有歌词"
        } else {
            "没有在播放"
        };
        lyric_rows.push(format!(
            "{}{}{}",
            ui::fg(240),
            ui::center(txt, lyric_w.max(0) as usize),
            ui::RESET
        ));
    }
    lyric_rows
}

#[allow(clippy::too_many_arguments)]
fn render_list(
    out: &mut Vec<String>,
    state: &State,
    playback: Option<&PlaybackView>,
    opts: &Opts,
    cols: usize,
    rows: usize,
    now_ms: u64,
) {
    let list_bottom = rows as isize - 1;
    // 顶部：当前播放两行（或空态说明）
    out.extend(list_header_lines(state, playback, opts, cols, now_ms));

    let layout = list_layout(cols);
    let cols_i = layout.cols_i;
    let (tree_lines, stacked) = build_list_sidebar(state, &layout, cols, rows, out);
    let song_col_w = if stacked {
        cols_i - 2
    } else if layout.three_col {
        layout.mid_w
    } else {
        cols_i - layout.tree_w2 - 3
    };
    let height = 1isize.max(
        list_bottom
            - (out.len() as isize
                + if stacked {
                    tree_lines.len() as isize
                } else {
                    0
                }
                + 1),
    ) as usize;

    // 中栏：列表（按文件夹分组）
    let rows_data = build_display_rows(state, song_col_w);
    let list_rows = build_list_rows(
        state,
        &rows_data.disp,
        &rows_data.song_row,
        height,
        song_col_w,
        rows_data.song_indent,
    );
    let head_line = list_heading(state, cols);

    // 单列：树在上、表头、列表在下
    if stacked {
        for t in &tree_lines {
            out.push(t.clone());
        }
        // 同样要截断：搜索词长一点这行就整条溢出
        out.push(head_line);
        for r in &list_rows {
            out.push(r.clone());
        }
        while (out.len() as isize) < list_bottom {
            out.push(String::new());
        }
        return;
    }

    out.push(head_line);
    let sep = format!("{} │ {}", ui::fg(237), ui::RESET);

    // 两列：树 | 歌曲（终端不够宽放歌词时，歌词去 `l` 视图看）
    if layout.two_col {
        for i in 0..height {
            let t = match tree_lines.get(i) {
                Some(t) if !t.is_empty() => pad_visible(t, layout.tree_w2),
                _ => spaces(layout.tree_w2),
            };
            let song_cell = match list_rows.get(i) {
                Some(r) if !r.is_empty() => pad_visible(r, song_col_w),
                _ => spaces(song_col_w),
            };
            out.push(format!("{}{}{}", t, sep, song_cell));
        }
        while (out.len() as isize) < list_bottom {
            out.push(String::new());
        }
        return;
    }

    // 三列：右栏歌词以当前行为中心滚动，跟中间那列同高
    let pos = playback.map(|p| p.pos).unwrap_or(0.0);
    let lyric_rows = list_lyric_rows(state, height, layout.lyric_w, pos);
    for i in 0..height {
        let t = match tree_lines.get(i) {
            Some(t) if !t.is_empty() => pad_visible(t, layout.tree_w),
            _ => spaces(layout.tree_w),
        };
        let song_cell = match list_rows.get(i) {
            Some(r) if !r.is_empty() => pad_visible(r, song_col_w),
            _ => spaces(song_col_w),
        };
        let lyr = match lyric_rows.get(i) {
            Some(l) if !l.is_empty() => l.clone(),
            _ => spaces(layout.lyric_w),
        };
        out.push(format!("{}{}{}{}{}", t, sep, song_cell, sep, lyr));
    }
    while (out.len() as isize) < list_bottom {
        out.push(String::new());
    }
}

// ---------------- 整帧 ----------------

/// 构造一整帧：等价 Node `render()` 中 `out` 的构造 + 补行到 `rows` + 截断 + 每行 `clipVisible` 到 `cols`。
/// 不写 stdout、不改 state；`cursor_col` 仅当 `state.input_mode` 时由输入框得到（1-based 列）。
pub fn render_lines(
    state: &State,
    playback: Option<&PlaybackView>,
    opts: &Opts,
    cols: usize,
    rows: usize,
    now_ms: u64,
) -> RenderFrame {
    let mut out: Vec<String> = Vec::new();
    let s = state.playing.as_ref();
    let pos = playback.map(|p| p.pos).unwrap_or(0.0);
    let dur = s
        .and_then(|s| s.meta.as_ref())
        .and_then(|m| truthy_num(m.duration))
        .or_else(|| playback.and_then(|p| truthy_num(p.dur)))
        .unwrap_or(0.0);

    // 第 1 行：曲库概况 / 歌单作用域 + 当前分类 + 临时消息
    let msg = if !state.message.is_empty() && now_ms < state.message_at {
        state.message.clone()
    } else {
        String::new()
    };
    // 搜索词、目录名、临时消息都可能很长，这行曾经直接把整屏顶出去（40 列实测 90 宽）。
    // 先给消息设上限，左边再吃剩下的，两边都截断——绝不是 padEnd 补空格就完事。
    let msg_max = (cols as isize - 16).max(0) as usize;
    let msg_txt = if !msg.is_empty() && ui::width(&msg) > msg_max {
        ui::trunc(&msg, msg_max)
    } else {
        msg
    };
    let left_w = (cols as isize - ui::width(&msg_txt) as isize - 2).max(8) as usize;
    let left_txt: String = if let Some(scope) = &state.playlist_scope {
        // 歌单作用域：第一行报歌单名与（过滤后的）首数
        format!(
            " ♪ 歌单  {} · {} 首{}",
            scope,
            state.view.len(),
            if !state.filter.is_empty() {
                format!(" · 搜索 \"{}\"", state.filter)
            } else {
                String::new()
            }
        )
    } else {
        let scope_txt = match eff_dir_filter(state) {
            Some(d) => format!(" · {}", d),
            None => String::new(),
        };
        let lib_line = format!(
            "{} 首{}{}",
            state.songs.len(),
            scope_txt,
            if !state.filter.is_empty() {
                format!(" · 搜索 \"{}\"", state.filter)
            } else {
                String::new()
            }
        );
        // 本地库显示音乐目录名；远程库 / 没指定目录显示「远程库」
        let lib_name: String = if state.lib == "remote" {
            "远程库".to_string()
        } else {
            match opts.dir.as_deref().filter(|d| !d.is_empty()) {
                None => "远程库".to_string(),
                Some(dir) => crate::paths::resolve(dir)
                    .file_name()
                    .map(|x| x.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            }
        };
        format!(
            " ♪ {}  {}{}",
            lib_name,
            lib_line,
            if state.scanning { " 扫描中…" } else { "" }
        )
    };
    let mut line1 = String::new();
    line1.push_str(&ui::fg(240));
    line1.push_str(&ui::pad_end(&ui::trunc(&left_txt, left_w), left_w));
    line1.push_str(ui::RESET);
    if !msg_txt.is_empty() {
        line1.push_str(&ui::fg(214));
        line1.push_str(&msg_txt);
        line1.push_str(ui::RESET);
    }
    line1.push(' ');
    out.push(clip_visible(&line1, cols as isize));

    // 分类树 / 歌单左栏只画在列表视图里（左栏顶部，见 render_list）；
    // 歌词视图寸土寸金，分类靠第 1 行的 `· 中V\眠` 提示。
    // b / a 面板已经住进左栏：即使在歌词视图里打开，也临时按列表版式画（面板可见，歌词仍在右栏）；
    // 关掉面板后若还在歌词视图，自动回到歌词画面。
    if state.eq_panel.is_some() {
        render_eq_panel(&mut out, state, cols, rows);
    } else if state.view_mode == "list" {
        render_list(&mut out, state, playback, opts, cols, rows, now_ms);
    } else {
        render_now_playing(
            &mut out, state, playback, opts, cols, rows, s, pos, dur, now_ms,
        );
    }

    // 底部按键提示（贴底，按键名高亮）始终显示；搜索输入框和均衡器面板显示各自的上下文提示。
    let (help_line, help_cursor) = render_help(state, cols);
    out.push(help_line);

    while out.len() < rows {
        out.push(String::new());
    }
    // 最后一道保险：任何一行都不许超过终端宽度（宁可裁掉，也不能让终端折行把整屏顶乱）
    out.truncate(rows);
    let lines: Vec<String> = out
        .into_iter()
        .map(|l| clip_visible(&l, cols as isize))
        .collect();
    RenderFrame {
        lines,
        cursor_col: if state.input_mode { help_cursor } else { 0 },
    }
}

// ---------------- 差分重绘 ----------------

/// 把一帧写到 `out`。
/// `full_redraw = true`：输出 HOME + 每行 `line + RESET + ESC[K`，行间 `\r\n`（没有末尾换行）。
/// 否则只写与 `last_frame` 不同的行：先比长度，不等则 CLEAR + HOME 并清空 `last_frame`；
/// 逐行不同则写 `ESC[{i+1};1H{line}{RESET}ESC[K`；最后 `last_frame = lines`。
pub fn draw_frame<W: std::io::Write + ?Sized>(
    out: &mut W,
    lines: &[String],
    full_redraw: bool,
    last_frame: &mut Vec<String>,
) -> std::io::Result<()> {
    if full_redraw {
        let mut buf = String::from(ui::HOME);
        for (i, l) in lines.iter().enumerate() {
            if i > 0 {
                buf.push_str("\r\n");
            }
            buf.push_str(l);
            buf.push_str(ui::RESET);
            buf.push_str("\x1b[K");
        }
        out.write_all(buf.as_bytes())?;
        *last_frame = lines.to_vec();
        return Ok(());
    }
    let mut buf = String::new();
    if last_frame.len() != lines.len() {
        buf.push_str(ui::CLEAR);
        buf.push_str(ui::HOME);
        last_frame.clear();
    }
    for (i, l) in lines.iter().enumerate() {
        let same = last_frame.get(i).map(|s| s == l).unwrap_or(false);
        if !same {
            buf.push_str(&format!("\x1b[{};1H{}{}\x1b[K", i + 1, l, ui::RESET));
        }
    }
    if !buf.is_empty() {
        out.write_all(buf.as_bytes())?;
    }
    *last_frame = lines.to_vec();
    Ok(())
}

// ---------------- 测试 ----------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{DirCount, Meta};
    use crate::lyrics::LrcLine;
    use crate::state::Opts;

    fn plain(s: &str) -> String {
        ui::strip_ansi(s)
    }

    fn song(path: &str, rel_dir: &str, title: &str) -> Song {
        let base = path.rsplit('/').next().unwrap_or(path).to_string();
        let name = format!("{}.flac", base);
        Song {
            path: path.to_string(),
            base: base.clone(),
            name,
            ext: ".flac".to_string(),
            rel_dir: rel_dir.to_string(),
            rel_path: if rel_dir.is_empty() {
                base
            } else {
                format!("{}/{}", rel_dir, base)
            },
            size: 3 * 1024 * 1024,
            mtime: 0.0,
            meta: Some(Meta {
                ok: true,
                codec: "flac".into(),
                sample_rate: 44100.0,
                channels: 2.0,
                duration: 200.0,
                bitrate: 999000.0,
                title: title.to_string(),
                artist: "歌手".to_string(),
                album: "专辑".to_string(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn base_state() -> State {
        let nest = ["中V", "眠"].join(std::path::MAIN_SEPARATOR_STR);
        let songs = vec![
            song("X:/m/中V/眠/a", &nest, "第一首"),
            song("X:/m/中V/眠/b", &nest, "第二首歌曲名字比较长"),
            song("X:/m/中V/c", "中V", "第三首"),
            song("X:/m/日V/d", "日V", "第四首"),
        ];
        let dirs = vec![
            DirCount {
                name: "日V".into(),
                count: 1,
            },
            DirCount {
                name: "中V".into(),
                count: 1,
            },
            DirCount {
                name: nest.clone(),
                count: 2,
            },
        ];
        State {
            songs: songs.clone(),
            local_songs: songs.clone(),
            view: songs,
            dirs,
            sel: 1,
            playing: Some(song("X:/m/中V/眠/a", &nest, "第一首")),
            view_mode: "lyrics".into(),
            ..Default::default()
        }
    }

    fn assert_frame_sane(frame: &Frame, cols: usize, rows: usize) {
        assert_eq!(
            frame.lines.len(),
            rows,
            "frame should have exactly rows lines"
        );
        for (i, l) in frame.lines.iter().enumerate() {
            let w = ui::width(&plain(l));
            assert!(
                w <= cols,
                "line {} width {} > cols {}: {:?}",
                i,
                w,
                cols,
                plain(l)
            );
        }
        let last = plain(frame.lines.last().unwrap());
        assert!(
            last.contains("空格"),
            "help bar should sit on the last row: {:?}",
            last
        );
    }

    #[test]
    fn lrc_index_binary_search() {
        let lrc = Lrc {
            lines: vec![
                LrcLine {
                    t: 1.0,
                    text: "a".into(),
                },
                LrcLine {
                    t: 5.5,
                    text: "b".into(),
                },
                LrcLine {
                    t: 9.0,
                    text: "c".into(),
                },
            ],
            ..Default::default()
        };
        assert_eq!(current_lrc_index(None, 3.0), -1);
        assert_eq!(current_lrc_index(Some(&Lrc::default()), 3.0), -1);
        assert_eq!(current_lrc_index(Some(&lrc), 0.0), -1);
        assert_eq!(current_lrc_index(Some(&lrc), 1.0), 0);
        assert_eq!(current_lrc_index(Some(&lrc), 5.499), 0);
        assert_eq!(current_lrc_index(Some(&lrc), 5.5), 1);
        assert_eq!(current_lrc_index(Some(&lrc), 100.0), 2);
    }

    #[test]
    fn progress_bar_width_and_pulse() {
        for pos in [0.0, 50.0, 100.0, 33.3] {
            for w in [4usize, 10, 20, 37] {
                let b = progress_bar(pos, 100.0, w, 0);
                assert_eq!(ui::width(&plain(&b)), w, "width for pos={} w={}", pos, w);
            }
        }
        assert!(progress_bar(0.0, 100.0, 20, 0).contains('█'));
        assert!(progress_bar(0.0, 100.0, 20, 350).contains('▓'));
        assert!(progress_bar(0.0, 100.0, 20, 700).contains('▒'));
        assert!(progress_bar(0.0, 100.0, 20, 1050).contains('█'));
        // dur=0: 0% 时用 ▏，没有脉冲
        let b0 = progress_bar(0.0, 0.0, 20, 350);
        assert!(plain(&b0).starts_with("▏"));
        assert!(!plain(&b0).contains('▓'));
        // 颜色
        let b50 = progress_bar(50.0, 100.0, 20, 0);
        assert!(b50.contains("\x1b[38;5;44m"));
        assert!(b50.contains("\x1b[38;5;236m"));
    }

    #[test]
    fn help_input_box_widths_and_cursor() {
        let mut st = State {
            input_mode: true,
            filter: String::new(),
            view: vec![Song::default(), Song::default(), Song::default()],
            ..Default::default()
        };
        let (line, cursor) = render_help(&st, 60);
        assert_eq!(ui::width(&plain(&line)), 59);
        assert!(plain(&line).contains('▏'));
        assert!(plain(&line).contains("Enter 确认"));
        assert_eq!(cursor, ui::width(" 搜索 ") + 1);

        st.filter = "晴天".into();
        st.view = vec![Song::default(), Song::default()];
        let (line, cursor) = render_help(&st, 60);
        assert!(plain(&line).contains("晴天"));
        assert!(plain(&line).contains("2 首"));
        assert_eq!(ui::width(&plain(&line)), 59);
        assert_eq!(cursor, ui::width(" 搜索 ") + ui::width("晴天") + 1);

        // 20 列：恰好还放得下（limit 19 == 6+7+6），不退化、光标仍在框里
        st.filter = "很长很长的关键字一二三四五六七八九十".into();
        let (line, cursor) = render_help(&st, 20);
        assert_eq!(ui::width(&plain(&line)), 19);
        assert_eq!(
            cursor,
            ui::width(" 搜索 ") + ui::width(&ui::trunc(&st.filter, 6)) + 1
        );
        // 12 列连输入框都放不下 → 退化成一行纯文本，光标列 0
        let (line, cursor) = render_help(&st, 12);
        assert_eq!(cursor, 0);
        assert!(ui::width(&plain(&line)) <= 11);
        assert!(plain(&line).contains("搜索"));

        // 未输入：搜索条件 + 数量在最前
        st.input_mode = false;
        st.filter = "我的".into();
        st.view = vec![Song::default(), Song::default(), Song::default()];
        let (line, cursor) = render_help(&st, 100);
        assert_eq!(cursor, 0);
        assert!(plain(&line).contains("搜索「我的」"));
        assert!(plain(&line).contains("3 首"));
        assert_eq!(ui::width(&plain(&line)), 99);

        st.filter = "很长很长的关键字一二三四五六七八九十".into();
        let (line, _) = render_help(&st, 40);
        assert_eq!(ui::width(&plain(&line)), 39);
    }

    #[test]
    fn help_items_reflect_mode_and_eq() {
        let mut st = base_state();
        st.play_mode = "shuffle".into();
        let items = help_items(&st);
        assert_eq!(items.iter().find(|(k, _)| k == "m").unwrap().1, "随机");
        st.play_mode = "one".into();
        assert_eq!(
            help_items(&st).iter().find(|(k, _)| k == "m").unwrap().1,
            "单曲"
        );
        assert!(!help_items(&st).iter().any(|(k, _)| k == "r"));
        st.remote_songs = vec![Song::default()];
        st.lib = "remote".into();
        assert_eq!(
            help_items(&st).iter().find(|(k, _)| k == "r").unwrap().1,
            "本地"
        );
        st.eq_panel = Some(0);
        let items = help_items(&st);
        assert_eq!(items[0], ("空格".to_string(), "开".to_string()));
        st.eq.on = true;
        assert_eq!(help_items(&st)[0].1, "关");
        assert_eq!(help_items(&st).len(), 4);
    }

    #[test]
    fn lyric_view_frame_is_sane_across_widths() {
        let mut st = base_state();
        st.lrc = Some(Lrc {
            lines: (0..20)
                .map(|i| LrcLine {
                    t: i as f64 * 5.0,
                    text: format!("第{}句歌词，有一点长", i + 1),
                })
                .collect(),
            ..Default::default()
        });
        let opts = Opts::default();
        for cols in [120usize, 100, 84, 80, 76, 70, 60, 40, 20] {
            for rows in [30usize, 24, 20, 18, 10] {
                let f = render_lines(&st, None, &opts, cols, rows, 0);
                assert_frame_sane(&f, cols, rows);
                assert_eq!(f.cursor_col, 0);
            }
        }
        // 当前句高亮 195、其他句 241
        let f = render_lines(&st, None, &opts, 80, 24, 0);
        let joined = f.lines.join("\n");
        assert!(joined.contains("第1句歌词"));
        assert!(joined.contains("\x1b[38;5;195m"));
        assert!(joined.contains("\x1b[38;5;241m"));
    }

    #[test]
    fn lyric_view_empty_states() {
        let mut st = base_state();
        let opts = Opts::default();
        st.playing = None;
        let f = render_lines(&st, None, &opts, 80, 24, 0);
        let text = f
            .lines
            .iter()
            .map(|l| plain(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("未在播放（Enter 或空格开始）"));
        assert_frame_sane(&f, 80, 24);
        // 被筛空 / 整个库为空
        st.view.clear();
        let text = render_lines(&st, None, &opts, 80, 24, 0)
            .lines
            .iter()
            .map(|l| plain(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("「全部」下没有歌"));
        st.songs.clear();
        let text = render_lines(&st, None, &opts, 80, 24, 0)
            .lines
            .iter()
            .map(|l| plain(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("库里没有音频文件，或目录为空"));

        // 加载中 / 远程无歌词 / 没有找到歌词文件
        st = base_state();
        st.lyrics_ready = false;
        let text = render_lines(&st, None, &opts, 100, 24, 0)
            .lines
            .iter()
            .map(|l| plain(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("歌词加载中…"));
        assert!(!text.contains("没有找到歌词文件"));

        st = base_state();
        st.playing.as_mut().unwrap().url = Some("https://example.invalid/a.mp3".into());
        st.lyrics_index.clear();
        let text = render_lines(&st, None, &opts, 100, 24, 0)
            .lines
            .iter()
            .map(|l| plain(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("远程库没有歌词"));
        assert!(!text.contains("没有找到歌词文件"));

        st = base_state();
        st.lrc = None;
        let text = render_lines(&st, None, &opts, 100, 24, 0)
            .lines
            .iter()
            .map(|l| plain(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("没有找到歌词文件"));
    }

    #[test]
    fn list_view_frame_is_sane_across_widths() {
        let mut st = base_state();
        st.view_mode = "list".into();
        st.lrc = Some(Lrc {
            lines: (0..20)
                .map(|i| LrcLine {
                    t: i as f64 * 5.0,
                    text: format!("第{}句歌词", i + 1),
                })
                .collect(),
            ..Default::default()
        });
        let opts = Opts::default();
        for cols in [120usize, 100, 84, 80, 76, 70, 60, 40, 20] {
            for rows in [30usize, 24, 20, 18, 10] {
                let f = render_lines(&st, None, &opts, cols, rows, 0);
                assert_frame_sane(&f, cols, rows);
            }
        }
        // 三列（100 列）：树在左、歌曲在中、歌词在右，两条分隔线
        let f = render_lines(&st, None, &opts, 100, 24, 0);
        let row = f
            .lines
            .iter()
            .find(|l| plain(l).contains("全部 4"))
            .unwrap();
        let p = plain(row);
        assert!(p.contains(" │ "));
        assert!(
            p.matches(" │ ").count() == 2,
            "three columns need two separators: {:?}",
            p
        );
        // 同一条分割线每一行都在同一（显示）列：树栏宽度固定
        let sep_col = |s: &str| ui::width(&s[..s.find(" │ ").unwrap()]);
        let first_col = sep_col(&p);
        let mut seen = 0;
        for l in &f.lines {
            let pp = plain(l);
            if pp.contains(" │ ") {
                seen += 1;
                assert_eq!(sep_col(&pp), first_col, "separator column fixed: {:?}", pp);
            }
        }
        assert!(seen >= 3, "several rows carry the tree column");
        // 选中行反显，当前播放行有 ▶ 标记
        let sel = f
            .lines
            .iter()
            .find(|l| l.contains("\x1b[7m"))
            .expect("selected row uses reverse");
        // 歌名在 34 列的歌曲栏里按 nameW 截断，但选中行确实是第二首
        assert!(plain(sel).contains("第二首歌"), "{:?}", plain(sel));
        let joined = f
            .lines
            .iter()
            .map(|l| plain(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains('▶'));
        assert!(joined.contains("├─"));
        assert!(joined.contains("└─"));
        // 两列（60 列）：只有一条分隔线
        let f = render_lines(&st, None, &opts, 60, 24, 0);
        let row = f
            .lines
            .iter()
            .find(|l| plain(l).contains("全部 4"))
            .unwrap();
        let p = plain(row);
        assert_eq!(p.matches(" │ ").count(), 1, "two columns: {:?}", p);
        // 单列（40 列）：树在上、表头、列表在下，没有分隔线
        let f = render_lines(&st, None, &opts, 40, 24, 0);
        let row = f.lines.iter().find(|l| plain(l).contains("├─")).unwrap();
        assert!(!plain(row).contains(" │ "));
        let rows40: Vec<String> = f.lines.iter().map(|l| plain(l)).collect();
        let i_head = rows40
            .iter()
            .position(|l| l.contains("全部 · 4 首"))
            .expect("list head");
        assert!(
            rows40.iter().any(|l| l.contains("├─ 日V 1")),
            "tree bucket rows are present"
        );
        assert!(
            rows40
                .iter()
                .any(|l| l.contains("├─ 日V") && !l.contains("日V 1")),
            "list group header (no count) is present"
        );
        assert!(
            rows40.iter().position(|l| l.contains("├─ 日V 1")).unwrap() < i_head,
            "tree sits above the list when stacked"
        );
        assert!(rows40[i_head + 1..]
            .iter()
            .any(|l| l.contains("├─ 日V") && !l.contains("日V 1")));
    }

    #[test]
    fn tree_layout_and_selection() {
        let mut st = base_state();
        st.view_mode = "list".into();
        let sep = std::path::MAIN_SEPARATOR_STR;
        let small = ["大分类", "小分类"].join(sep);
        st.dirs = vec![
            DirCount {
                name: "大分类".into(),
                count: 2,
            },
            DirCount {
                name: small.clone(),
                count: 1,
            },
            DirCount {
                name: "另一个分类名字很长很长很长很长".into(),
                count: 5,
            },
        ];
        st.dir_filter = Some(small.clone());
        let opts = Opts::default();
        let f = render_lines(&st, None, &opts, 60, 30, 0);
        let pl: Vec<String> = f.lines.iter().map(|l| plain(l)).collect();
        let idx_of = |t: &str| pl.iter().position(|l| l.contains(t));
        let root = format!("全部 {}", st.songs.len());
        let i_root = idx_of(&root).expect("root");
        let i_big = idx_of("大分类 2").expect("big");
        let i_small = idx_of("小分类 1").expect("small");
        let i_other = idx_of("另一个分类").expect("other");
        assert!(
            i_root < i_big && i_big < i_small,
            "tree order root -> 大分类 -> 小分类"
        );
        assert!(pl[i_big].contains("├─"));
        assert!(pl[i_other].contains("└─"));
        assert!(pl[i_small].contains("└─ 小分类 1"));
        assert!(
            f.lines[i_small].contains("\x1b[48;5;24m"),
            "current dir highlighted"
        );
        assert!(!f.lines[i_other].contains("\x1b[48;5;24m"));
        assert!(f.lines.iter().all(|l| ui::width(&plain(l)) <= 60));
        assert_eq!(f.lines.len(), 30);

        // 深目录在 40 列下不超宽
        st.dir_filter = None;
        st.dirs = vec![DirCount {
            name: ["一层", "二层", "三层", "四层", "五层", "六层"].join(sep),
            count: 1,
        }];
        let f = render_lines(&st, None, &opts, 40, 24, 0);
        assert_frame_sane(&f, 40, 24);
        assert!(f.lines.iter().any(|l| plain(l).contains('…')));

        // 分类太多 → 单行导航条
        st.dirs = (0..80)
            .map(|i| DirCount {
                name: format!("分类{}", i),
                count: i + 1,
            })
            .collect();
        let f = render_lines(&st, None, &opts, 100, 24, 0);
        let pl: Vec<String> = f.lines.iter().map(|l| plain(l)).collect();
        // 导航条：全部 + 分类挤在同一行，用 ' · ' 分隔；树被整个弃用（不会再有带计数的树行）
        let bar = pl.iter().find(|l| l.contains("分类0 1")).expect("dir bar");
        assert!(bar.contains("全部 4"), "bar: {:?}", bar);
        assert!(bar.contains("·"), "bar: {:?}", bar);
        assert!(pl.iter().filter(|l| l.contains("分类0 1")).count() == 1);
        assert!(!pl
            .iter()
            .any(|l| l.contains("├─ 分类") || l.contains("└─ 分类")));
        assert_frame_sane(&f, 100, 24);
    }

    #[test]
    fn root_bucket_shows_root_dir_label_without_filter() {
        let mut st = base_state();
        st.view_mode = "list".into();
        // 根目录直属歌曲：rel_dir 为空
        let root_song = song("X:/m/e", "", "根目录歌曲");
        st.view.push(root_song.clone());
        st.songs.push(root_song);
        st.dirs.insert(
            0,
            DirCount {
                name: "(根目录)".into(),
                count: 1,
            },
        );
        let opts = Opts::default();
        let f = render_lines(&st, None, &opts, 120, 30, 0);
        let joined = f
            .lines
            .iter()
            .map(|l| plain(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("(根目录)"));
        assert_frame_sane(&f, 120, 30);
    }

    #[test]
    fn eq_panel_renders_and_scrolls() {
        let mut st = base_state();
        st.eq_panel = Some(2);
        st.eq.on = true;
        st.eq.gains[1] = 6;
        st.eq.limit = true;
        let opts = Opts::default();
        let f = render_lines(&st, None, &opts, 100, 24, 0);
        let joined = f
            .lines
            .iter()
            .map(|l| plain(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("均衡器"));
        assert!(joined.contains("开"));
        assert!(joined.contains("▶"));
        assert!(joined.contains("62 Hz"));
        assert!(joined.contains("+6 dB"));
        assert!(joined.contains('●'));
        assert!(joined.contains('│'));
        assert!(joined.contains("限幅器"));
        assert!(f.lines.iter().all(|l| ui::width(&plain(l)) <= 100));
        // 选中项是 62 Hz：● 在 0dB 中心右侧 8 格（round(6/12*15)=8）
        let row = f.lines.iter().find(|l| plain(l).contains("62 Hz")).unwrap();
        let p = plain(row);
        let bar: Vec<char> = p
            .chars()
            .skip_while(|c| *c != '─' && *c != '│' && *c != '●')
            .take_while(|c| *c == '─' || *c == '│' || *c == '●')
            .collect();
        assert_eq!(bar.len(), 31);
        assert_eq!(bar.iter().position(|c| *c == '│'), Some(15));
        assert_eq!(bar.iter().position(|c| *c == '●'), Some(23));
        // 小终端：窗口滚动到选中项附近，不越界
        st.eq_panel = Some(13);
        let f = render_lines(&st, None, &opts, 80, 10, 0);
        let joined = f
            .lines
            .iter()
            .map(|l| plain(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("限幅器"));
        assert!(f.lines.iter().all(|l| ui::width(&plain(l)) <= 80));
        assert!(joined.contains("选项"));
        // 与 Node 一致：EQ 面板只画控件行，帮助条紧跟在面板之后（不强行贴底），再补空行到 rows
        assert!(
            plain(&f.lines[8]).contains("选项"),
            "rows=10: help follows the panel: {:?}",
            plain(&f.lines[8])
        );
        assert!(f.lines[9].is_empty());
        assert_eq!(help_items(&st)[0].0, "空格");
    }

    #[test]
    fn header_message_expires_and_truncates() {
        let mut st = base_state();
        st.message = "一条很长的提示消息".into();
        st.message_at = 1000;
        let opts = Opts::default();
        let before = render_lines(&st, None, &opts, 80, 24, 999);
        assert!(before.lines[0].contains("一条很长的提示消息"));
        let after = render_lines(&st, None, &opts, 80, 24, 1000);
        assert!(!after.lines[0].contains("一条很长的提示消息"));
        // 窄屏下不超宽
        let narrow = render_lines(&st, None, &opts, 24, 24, 999);
        assert!(narrow.lines.iter().all(|l| ui::width(&plain(l)) <= 24));
    }

    #[test]
    fn list_row_duration_and_remote_size() {
        let mut st = base_state();
        st.view_mode = "list".into();
        // 远程歌：没有本地元数据 → 用文件大小占位
        let remote = Song {
            path: "remote:/中V/歌.mp3".into(),
            base: "歌".into(),
            name: "歌.mp3".into(),
            ext: ".mp3".into(),
            rel_dir: "中V".into(),
            rel_path: "中V/歌.mp3".into(),
            size: 2 * 1024 * 1024,
            url: Some("https://example.invalid/media?path=a".into()),
            ..Default::default()
        };
        st.view.insert(0, remote);
        st.dirs.insert(
            0,
            DirCount {
                name: "中V".into(),
                count: 2,
            },
        );
        let opts = Opts::default();
        let f = render_lines(&st, None, &opts, 100, 24, 0);
        let joined = f
            .lines
            .iter()
            .map(|l| plain(l))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("2.0M"));
        assert!(joined.contains("03:20"));
        assert_frame_sane(&f, 100, 24);
    }

    #[test]
    fn draw_frame_full_and_diff() {
        let lines = vec!["a".to_string(), "b".to_string()];
        let mut last: Vec<String> = Vec::new();
        let mut buf: Vec<u8> = Vec::new();
        draw_frame(&mut buf, &lines, true, &mut last).unwrap();
        assert_eq!(
            String::from_utf8(buf).unwrap(),
            format!("\x1b[H{0}\x1b[0m\x1b[K\r\n{1}\x1b[0m\x1b[K", "a", "b").replace("{0}", "a")
        );
        assert_eq!(last, lines);

        // 同样的帧，差分输出为空
        let mut buf: Vec<u8> = Vec::new();
        draw_frame(&mut buf, &lines, false, &mut last).unwrap();
        assert!(buf.is_empty());

        // 只改一行
        let lines2 = vec!["a".to_string(), "B".to_string()];
        let mut buf: Vec<u8> = Vec::new();
        draw_frame(&mut buf, &lines2, false, &mut last).unwrap();
        assert_eq!(String::from_utf8(buf).unwrap(), "\x1b[2;1HB\x1b[0m\x1b[K");
        assert_eq!(last, lines2);

        // 行数变化 → CLEAR + HOME + 全部重画
        let lines3 = vec!["a".to_string(), "B".to_string(), "c".to_string()];
        let mut buf: Vec<u8> = Vec::new();
        draw_frame(&mut buf, &lines3, false, &mut last).unwrap();
        let s = String::from_utf8(buf).unwrap();
        assert!(s.starts_with("\x1b[2J\x1b[H"));
        assert!(s.contains("\x1b[1;1Ha\x1b[0m\x1b[K"));
        assert!(s.contains("\x1b[2;1HB\x1b[0m\x1b[K"));
        assert!(s.contains("\x1b[3;1Hc\x1b[0m\x1b[K"));
        assert_eq!(last, lines3);
    }

    #[test]
    fn draw_frame_empty_lines_full_redraw() {
        let mut last = vec!["stale".to_string()];
        let mut buf: Vec<u8> = Vec::new();
        draw_frame(&mut buf, &[], true, &mut last).unwrap();
        assert_eq!(String::from_utf8(buf).unwrap(), "\x1b[H");
        assert!(last.is_empty());
    }

    #[test]
    fn clip_visible_strips_by_display_width_and_keeps_ansi() {
        assert_eq!(clip_visible("", 10), "");
        assert_eq!(clip_visible("abc", 0), "");
        assert_eq!(clip_visible("abc", 5), "abc");
        let cut = clip_visible("中文中文", 5);
        assert_eq!(plain(&cut), "中文");
        assert!(cut.ends_with("\x1b[0m"));
        // 颜色序列不占列
        let colored = "\x1b[38;5;1mabcdef\x1b[0m";
        assert_eq!(clip_visible(colored, 10), colored);
        let cut = clip_visible(colored, 3);
        assert_eq!(plain(&cut), "abc");
        assert!(cut.contains("\x1b[38;5;1m"));
        // 制表符按 4 列算（与 U.width 一致）：a(1)+tab(4)+b(1)
        assert_eq!(plain(&clip_visible("a\tb", 4)), "a");
        assert_eq!(plain(&clip_visible("a\tb", 5)), "a\t");
        assert_eq!(plain(&clip_visible("a\tb", 6)), "a\tb");
    }

    #[test]
    fn pad_visible_ignores_ansi_and_keeps_short() {
        let colored = "\x1b[38;5;1mab\x1b[0m";
        let p = pad_visible(colored, 5);
        assert_eq!(ui::width(&plain(&p)), 5);
        assert!(p.starts_with(colored));
        // 已超宽原样返回，不截断
        assert_eq!(pad_visible("abcdef", 3), "abcdef");
    }

    #[test]
    fn progress_line_adapts_to_width() {
        let st = base_state();
        let opts = Opts::default();
        let play = PlaybackView {
            state: "playing".into(),
            speed: 1.0,
            volume: 80.0,
            pos: 88.0,
            dur: 200.0,
        };
        let l = progress_line(&st, Some(&play), &opts, 120, 88.0, 200.0, 0);
        let p = plain(&l);
        assert!(p.contains("vol "), "{:?}", p);
        assert!(p.contains("1x"));
        assert!(p.contains("01:28 / 03:20"), "{:?}", p);
        assert!(p.contains(" 44%"), "{:?}", p);
        // Node 的 barW 公式留了 1 列余量：120 列时整行自然宽 119
        assert!(ui::width(&p) <= 120);
        assert_eq!(ui::width(&p), 119);
        for cols in [100usize, 80, 60, 40, 20] {
            let l = progress_line(&st, Some(&play), &opts, cols, 88.0, 200.0, 0);
            assert!(
                ui::width(&plain(&l)) <= cols,
                "cols={} -> {:?}",
                cols,
                plain(&l)
            );
        }
        // 没有 backend：不显示音量，状态是 stopped
        let l = progress_line(&st, None, &opts, 80, 0.0, 0.0, 0);
        let p = plain(&l);
        assert!(!p.contains("vol "));
        assert!(p.contains("00:00 / 00:00"));
    }

    #[test]
    fn eq_panel_header_ansi_matches_node() {
        // 差分对比曾抓到这里 SGR 分组不一致（视觉相同、字节不同）：
        // Node: '  ' + bold + '均衡器' + reset + '  ' + (bold + fg81 + '开' + reset | fg245 + '关' + reset)
        //       + fg239 + '    e / Esc 关闭' + reset
        let mut st = base_state();
        st.eq_panel = Some(0);
        let opts = Opts::default();
        st.eq.on = true;
        let f = render_lines(&st, None, &opts, 100, 24, 0);
        let expect_on = format!(
            "  {}均衡器{}  {}{}开{}{}    e / Esc 关闭{}",
            ui::BOLD,
            ui::RESET,
            ui::BOLD,
            ui::fg(81),
            ui::RESET,
            ui::fg(239),
            ui::RESET
        );
        assert_eq!(f.lines[2], expect_on);
        st.eq.on = false;
        let f = render_lines(&st, None, &opts, 100, 24, 0);
        let expect_off = format!(
            "  {}均衡器{}  {}关{}{}    e / Esc 关闭{}",
            ui::BOLD,
            ui::RESET,
            ui::fg(245),
            ui::RESET,
            ui::fg(239),
            ui::RESET
        );
        assert_eq!(f.lines[2], expect_off);
    }

    #[test]
    fn progress_line_shows_raw_pos_and_pct_like_node() {
        // Node 的 progressLine 不对 pos 做截断：pct = round(pos/dur*100)，时间用原始 pos。
        // 只有 progressBar 的填充比例会 clamp 到 1；真实 backend 的 position() 自己会 clamp。
        let st = base_state();
        let opts = Opts::default();
        let play = PlaybackView {
            state: "playing".into(),
            speed: 1.0,
            volume: 80.0,
            pos: 215.7,
            dur: 200.0,
        };
        let l = progress_line(&st, Some(&play), &opts, 80, 215.7, 200.0, 0);
        let p = plain(&l);
        assert!(p.contains("03:35 / 03:20"), "{:?}", p);
        assert!(p.contains("108%"), "{:?}", p);
        assert!(ui::width(&p) <= 80);
        // 进度条填充仍被 clamp 在整条宽度内（不会溢出到时间文字上）
        let bar: String = p
            .chars()
            .skip(1)
            .take_while(|c| "█▓▒─".contains(*c))
            .collect();
        assert_eq!(bar.chars().count(), 46, "{:?}", p);
    }

    #[test]
    fn lyrics_highlight_only_current_line_like_node() {
        let mut st = base_state();
        st.view_mode = "lyrics".into();
        st.lrc = Some(Lrc {
            lines: vec![
                LrcLine {
                    t: 1.0,
                    text: "第一句歌词".into(),
                },
                LrcLine {
                    t: 5.5,
                    text: "第二句歌词".into(),
                },
                LrcLine {
                    t: 9.0,
                    text: "第三句歌词".into(),
                },
            ],
            ..Default::default()
        });
        let play = PlaybackView {
            state: "paused".into(),
            speed: 1.0,
            volume: 80.0,
            pos: 6.0,
            dur: 100.0,
        };
        let opts = Opts::default();
        let f = render_lines(&st, Some(&play), &opts, 80, 24, 0);
        let line_of = |t: &str| {
            f.lines
                .iter()
                .find(|l| plain(l).contains(t))
                .cloned()
                .unwrap_or_default()
        };
        let cur = line_of("第二句歌词");
        let prev = line_of("第一句歌词");
        let next = line_of("第三句歌词");
        assert!(
            cur.contains("\x1b[38;5;195m"),
            "当前句应高亮 195: {:?}",
            plain(&cur)
        );
        assert!(!cur.contains("\x1b[38;5;241m"), "当前句不是灰色: {:?}", cur);
        assert!(!cur.contains("\x1b[38;5;250m"), "当前句不是 250: {:?}", cur);
        assert!(
            prev.contains("\x1b[38;5;241m") && !prev.contains("\x1b[38;5;195m"),
            "前句应为灰色 241: {:?}",
            prev
        );
        assert!(
            next.contains("\x1b[38;5;241m") && !next.contains("\x1b[38;5;250m"),
            "后句应为 241 而非更暗的 250: {:?}",
            next
        );
        assert!(
            f.lines.iter().all(|l| !l.contains("\x1b[38;5;226m")),
            "整帧不应出现 226"
        );
    }

    #[test]
    fn list_groups_songs_by_folder_like_node() {
        use crate::library::rebuild_dirs;
        let nest = ["中V", "眠"].join(std::path::MAIN_SEPARATOR_STR);
        let mk = |base: &str, rel: &str, dur: f64| -> Song {
            let path = if rel.is_empty() {
                format!("X:/demo/{}", base)
            } else {
                format!("X:/demo/{}/{}", rel, base)
            };
            let mut s = song(&path, rel, base);
            if let Some(m) = s.meta.as_mut() {
                m.duration = dur;
                m.artist = String::new();
                m.album = String::new();
            }
            s
        };
        let songs = vec![
            mk("根目录的歌", "", 200.0),
            mk("日V一", "日V", 210.0),
            mk("日V二", "日V", 220.0),
            mk("中V一", "中V", 230.0),
            mk("中V二", "中V", 240.0),
            mk("眠一", &nest, 250.0),
            mk("眠二", &nest, 260.0),
            mk("眠三", &nest, 270.0),
        ];
        let (dirs, filter) = rebuild_dirs(&songs, None);
        let mut st = base_state();
        st.songs = songs.clone();
        st.local_songs = songs.clone();
        st.view = songs;
        st.dirs = dirs;
        st.dir_filter = filter;
        st.view_mode = "list".into();
        st.sel = 0;
        st.playing = Some(st.view[0].clone());
        st.lrc = None;
        let opts = Opts::default();
        // 三列布局里歌曲在中栏：按分隔线切出中栏单元格再断言；
        // 表头是整行（不切栏），在整行纯文本里找
        let render_cells = |st: &State| -> (Vec<String>, Vec<String>) {
            let f = render_lines(st, None, &opts, 80, 30, 0);
            let full: Vec<String> = f.lines.iter().map(|l| plain(l)).collect();
            let mid: Vec<String> = full
                .iter()
                .map(|l| l.split(" │ ").nth(1).unwrap_or("").to_string())
                .collect();
            (full, mid)
        };
        let (full, mid) = render_cells(&st);
        let head = full
            .iter()
            .position(|c| c.contains("全部 · 8 首"))
            .expect("列表表头");
        assert!(head > 0, "表头在第 1 行下面");
        let after: Vec<String> = mid[head + 1..].to_vec();
        let idx = |t: &str| after.iter().position(|c| c.contains(t));
        let row = |t: &str| {
            after
                .iter()
                .find(|c| c.contains(t))
                .cloned()
                .unwrap_or_default()
        };
        assert!(
            idx("(根目录)").unwrap() < idx("日V").unwrap(),
            "根目录组排最前"
        );
        assert!(idx("日V").unwrap() < idx("中V").unwrap(), "组头按树序");
        assert!(
            row("日V").contains("├─") && row("中V").contains("└─"),
            "组头之间画 ├─/└─: 日V={:?} 中V={:?}",
            row("日V"),
            row("中V")
        );
        assert!(idx("眠").unwrap() > idx("中V").unwrap(), "子组在父组后面");
        assert!(
            row("眠").contains("└─") && !row("眠").contains("中V"),
            "子组头只写自己名字: {:?}",
            row("眠")
        );
        let lead = |c: &str| c.chars().take_while(|ch| *ch == ' ').count();
        assert_eq!(
            lead(&row("眠一")),
            lead(&row("日V一")) + 2,
            "子组的歌多缩两格"
        );
        assert!(after.iter().any(|c| c.contains("中V一")), "歌挂在组头下面");
        let dur_col = |c: &str| -> Option<usize> {
            let b = c.as_bytes();
            let mut last = None;
            for i in 0..b.len().saturating_sub(4) {
                if b[i].is_ascii_digit()
                    && b[i + 1].is_ascii_digit()
                    && b[i + 2] == b':'
                    && b[i + 3].is_ascii_digit()
                    && b[i + 4].is_ascii_digit()
                {
                    last = Some(i);
                }
            }
            last.map(|i| ui::width(&c[..i]))
        };
        let song_rows: Vec<&String> = after.iter().filter(|c| dur_col(c).is_some()).collect();
        assert!(
            song_rows.len() >= 6,
            "取到全部 8 条歌行: {}",
            song_rows.len()
        );
        let cols: Vec<usize> = song_rows.iter().filter_map(|c| dur_col(c)).collect();
        assert!(
            cols.windows(2).all(|w| w[0] == w[1]),
            "缩进不同的组，时长列仍在同一列: {:?}",
            cols
        );

        // 只剩一组时不画组头，歌也不额外缩进
        st.dir_filter = Some(nest.clone());
        st.view = st
            .songs
            .iter()
            .filter(|s| s.rel_dir == nest)
            .cloned()
            .collect();
        st.sel = 0;
        st.playing = Some(st.view[0].clone());
        let (full1, mid1) = render_cells(&st);
        let head1 = full1
            .iter()
            .position(|c| c.contains("· 3 首"))
            .expect("单组表头");
        let one_songs: Vec<&String> = mid1[head1 + 1..]
            .iter()
            .filter(|c| dur_col(c).is_some())
            .collect();
        assert_eq!(one_songs.len(), 3, "只剩一组时列出 3 首");
        assert!(
            one_songs
                .iter()
                .all(|c| !c.contains("├─") && !c.contains("└─")),
            "只剩一组时不画组头"
        );
        assert!(
            one_songs.iter().all(|c| c.starts_with(' ')),
            "只剩一组时歌仍以单个空格起头"
        );

        // 序号是整张列表里的第几首：滚动后不能从 1 重新数
        let many: Vec<Song> = (0..40)
            .map(|i| mk(&format!("第{}首", i + 1), "", 200.0))
            .collect();
        st.songs = many.clone();
        st.local_songs = many.clone();
        st.view = many;
        st.dir_filter = None;
        st.dirs = rebuild_dirs(&st.songs, None).0;
        st.sel = 30;
        st.playing = Some(st.view[30].clone());
        let (_, mid2) = render_cells(&st);
        let nums: Vec<usize> = mid2
            .iter()
            .filter(|c| dur_col(c).is_some())
            .filter_map(|c| {
                let t = c.trim_start();
                let rest = t.strip_prefix('▶').unwrap_or(t).trim_start();
                rest.split_whitespace().next()?.parse::<usize>().ok()
            })
            .collect();
        assert!(
            nums.len() > 3 && nums[0] > 1,
            "滚到后面序号不从 1 开始: {:?}",
            nums
        );
        assert!(
            nums.windows(2).all(|w| w[1] == w[0] + 1),
            "滚动后的序号连续: {:?}",
            nums
        );
        let cur = mid2
            .iter()
            .find(|c| c.contains('▶'))
            .cloned()
            .unwrap_or_default();
        assert!(
            cur.contains("31"),
            "正在播放那首序号 = 它在列表里的位置 31: {:?}",
            cur
        );
    }

    #[test]
    fn tree_vertical_lyrics_view_and_columns_like_node() {
        let mut st = base_state();
        let opts = Opts::default();
        let sep = std::path::MAIN_SEPARATOR_STR;
        let nest = ["中V", "眠"].join(sep);
        // 纯竖排：一行一个分类，兄弟不拼行
        st.view_mode = "list".into();
        st.dirs = vec![
            DirCount {
                name: "纯音乐".into(),
                count: 11,
            },
            DirCount {
                name: "其他".into(),
                count: 3,
            },
            DirCount {
                name: "日V".into(),
                count: 16,
            },
        ];
        st.dir_filter = None;
        let f = render_lines(&st, None, &opts, 100, 30, 0);
        let pl: Vec<String> = f.lines.iter().map(|l| plain(l)).collect();
        // 三列布局里树在左栏：只看左栏单元格，避免把中栏的组头当成树
        let tree_cell = |l: &str| l.split(" │ ").next().unwrap_or("").to_string();
        let row_of = |t: &str| {
            pl.iter()
                .map(|l| tree_cell(l))
                .find(|c| c.contains(t))
                .unwrap_or_default()
        };
        let i = |t: &str| {
            pl.iter()
                .map(|l| tree_cell(l))
                .position(|c| c.contains(t))
                .unwrap_or(usize::MAX)
        };
        assert!(
            !row_of("纯音乐").contains("其他") && !row_of("纯音乐").contains("日V"),
            "兄弟分类不拼在同一行: {:?}",
            row_of("纯音乐")
        );
        assert_eq!(i("其他"), i("纯音乐") + 1, "兄弟分类依次各占一行");
        assert!(
            row_of("纯音乐").contains("├─") && row_of("日V").contains("└─"),
            "首尾兄弟分别画 ├─ 与 └─"
        );
        assert!(
            !pl.iter()
                .filter(|l| l.contains("├─") || l.contains("└─"))
                .any(|l| l.contains(&nest)),
            "树里不出现父\\子平铺写法"
        );

        // 歌词视图不画分类树，用第 1 行的分类名代替
        st.view_mode = "lyrics".into();
        st.dirs = vec![
            DirCount {
                name: "中V".into(),
                count: 158,
            },
            DirCount {
                name: nest.clone(),
                count: 4,
            },
        ];
        st.dir_filter = Some(nest.clone());
        let f = render_lines(&st, None, &opts, 80, 24, 0);
        let pl: Vec<String> = f.lines.iter().map(|l| plain(l)).collect();
        assert!(
            pl.iter().all(|l| !l.contains("├─") && !l.contains("└─")),
            "歌词视图不画分类树"
        );
        assert!(
            pl[0].contains(&nest),
            "歌词视图第 1 行带出当前分类: {:?}",
            pl[0]
        );

        // 宽屏列表视图：树在左栏顶部，右栏歌词从树顶那一行就开始
        st.view_mode = "list".into();
        let f = render_lines(&st, None, &opts, 110, 24, 0);
        let root = f
            .lines
            .iter()
            .position(|l| plain(l).contains("全部 "))
            .expect("分类树根节点");
        assert!(root > 0);
        let rp = plain(&f.lines[root]);
        assert!(
            f.lines[root].contains(" │ ") && rp.find("全部").unwrap() < rp.find('│').unwrap(),
            "树画在左栏顶部: {:?}",
            rp
        );
        assert!(
            f.lines[root + 1..]
                .iter()
                .any(|l| plain(l).contains("└─") && l.contains(" │ ")),
            "子分类也留在左栏"
        );

        // 60 列：放不下歌词退成两列——树在左、歌曲在右，只有一条分隔线
        let f = render_lines(&st, None, &opts, 60, 24, 0);
        let nroot = f
            .lines
            .iter()
            .position(|l| plain(l).contains("全部 "))
            .expect("两列分类树根");
        let nline = plain(&f.lines[nroot]);
        assert!(
            nline.contains(" │ ") && nline.find("全部").unwrap() < nline.find('│').unwrap(),
            "窄屏两列：树在左、歌曲在右: {:?}",
            nline
        );
        assert_eq!(
            nline.split(" │ ").count(),
            2,
            "窄屏不放歌词，只有一条分隔线: {:?}",
            nline
        );
    }
}
