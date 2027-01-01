//! 应用状态机：对应 Node `player.js`（参数解析、配置合并、库/歌词/播放/按键/主循环）。
//! 界面渲染在 render.rs（只读 state），自检在 selftest.rs。

use std::collections::{HashMap, VecDeque};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::backend::{find_mpv, BackendEvent, BackendOpts, LoadOpts, MpvBackend};
use crate::config::{self, BackendSnapshot, ConfigStore};
use crate::eq::{self, EqKind, EqState};
use crate::format::song_artist;
use crate::library::{self, Song};
use crate::lyrics::{self, LyricsCache};
use crate::paths;
use crate::playlists::{self, EntryKind};
use crate::probe::ProbeStore;
use crate::remote;
use crate::render;
use crate::state::{Lrc, Opts, Resume, State};
use crate::toolsearch;
use crate::ui as U;

pub const KEY_UP: &str = "\x1b[A";
pub const KEY_DOWN: &str = "\x1b[B";
pub const KEY_RIGHT: &str = "\x1b[C";
pub const KEY_LEFT: &str = "\x1b[D";
pub const KEY_HOME: &str = "\x1b[H";
pub const KEY_END: &str = "\x1b[F";
pub const KEY_PGUP: &str = "\x1b[5~";
pub const KEY_PGDN: &str = "\x1b[6~";
pub const KEY_CTRL_C: &str = "\x03";
pub const KEY_ENTER: &str = "\r";
pub const KEY_ESC: &str = "\x1b";

/// 播放模式表（顺序与 Node PLAY_MODES 一致）。
pub const PLAY_MODES: [(&str, &str); 3] = [("all", "循环"), ("one", "单曲"), ("shuffle", "随机")];
pub const SPEEDS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

fn now_ms() -> u64 {
    config::now_ms()
}

// ---------------- 命令行解析 ----------------
fn js_parse_int(s: &str) -> Option<i64> {
    let t = s.trim_start();
    let b = t.as_bytes();
    let mut end = 0;
    if end < b.len() && (b[end] == b'+' || b[end] == b'-') {
        end += 1;
    }
    let digits = end;
    while end < b.len() && b[end].is_ascii_digit() {
        end += 1;
    }
    if end == digits {
        return None;
    }
    t[..end].parse::<i64>().ok()
}

fn js_number(s: &str) -> f64 {
    let t = s.trim();
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ => t.parse::<f64>().unwrap_or(f64::NAN),
    }
}

fn js_parse_float(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let b = t.as_bytes();
    let mut end = 0;
    let mut seen_dot = false;
    let mut seen_e = false;
    if end < b.len() && (b[end] == b'+' || b[end] == b'-') {
        end += 1;
    }
    while end < b.len() {
        let c = b[end];
        if c.is_ascii_digit() {
            end += 1;
        } else if c == b'.' && !seen_dot && !seen_e {
            seen_dot = true;
            end += 1;
        } else if (c == b'e' || c == b'E') && !seen_e {
            seen_e = true;
            end += 1;
            if end < b.len() && (b[end] == b'+' || b[end] == b'-') {
                end += 1;
            }
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    t[..end].parse::<f64>().ok()
}

/// 对应 Node `parseArgs(argv)`。`--backend` 非 mpv 时返回 Err（主程序打印并退出 1）。
pub fn parse_args(argv: &[String]) -> Result<Opts, String> {
    let mut o = Opts::default();
    let mut rest: Vec<String> = Vec::new();
    let mut i = 0;
    let next = |i: &mut usize| -> Option<String> {
        *i += 1;
        argv.get(*i).cloned()
    };
    while i < argv.len() {
        let a = argv[i].as_str();
        match a {
            "--lyrics" | "-l" => {
                if let Some(v) = next(&mut i) {
                    if !v.is_empty() {
                        o.lyrics_dirs.push(v);
                    }
                }
            }
            "--no-recursive" => o.recursive = false,
            "--volume" | "-v" => {
                if let Some(v) = next(&mut i) {
                    if let Some(n) = js_parse_int(&v) {
                        o.volume = n.clamp(0, 600) as f64;
                        o.volume_set = true;
                    }
                }
            }
            "--volume-max" => {
                if let Some(v) = next(&mut i) {
                    if let Some(n) = js_parse_int(&v) {
                        o.volume_max = n.clamp(100, 600) as f64;
                        o.volume_max_set = true;
                    }
                }
            }
            "--eq" => {
                let v = next(&mut i).unwrap_or_default().to_lowercase();
                if v == "on" || v == "off" {
                    o.eq.on = v == "on";
                    o.eq_on_set = true;
                }
            }
            "--eq-gains" => {
                let v = next(&mut i).unwrap_or_default();
                let nums: Vec<f64> = v.split(',').map(js_number).collect();
                if nums.iter().any(|n| n.is_finite()) {
                    o.eq.gains = eq::normalize_gains(&nums);
                    o.eq_gains_set = true;
                }
            }
            "--eq-preamp" | "--eq-bass" | "--eq-treble" => {
                if let Some(v) = next(&mut i) {
                    if let Some(n) = js_parse_int(&v) {
                        let g = eq::clamp_gain(n as f64);
                        match a {
                            "--eq-preamp" => {
                                o.eq.preamp = g;
                                o.eq_preamp_set = true;
                            }
                            "--eq-bass" => {
                                o.eq.bass = g;
                                o.eq_bass_set = true;
                            }
                            _ => {
                                o.eq.treble = g;
                                o.eq_treble_set = true;
                            }
                        }
                    }
                }
            }
            "--eq-limit" => {
                o.eq.limit = true;
                o.eq_limit_set = true;
            }
            "--no-eq-limit" => {
                o.eq.limit = false;
                o.eq_limit_set = true;
            }
            "--start" | "-s" => {
                if let Some(v) = next(&mut i) {
                    if let Some(n) = js_parse_float(&v) {
                        if n.is_finite() && n >= 0.0 {
                            o.start = n;
                            o.start_set = true;
                        }
                    }
                }
            }
            "--selftest" => o.selftest = true,
            "--rendertest" => o.rendertest = true,
            "--lyrics-lines" => {
                if let Some(v) = next(&mut i) {
                    let n = js_parse_int(&v).unwrap_or(0);
                    o.lyrics_lines = if n > 0 { n as usize } else { 0 };
                }
            }
            "--backend" => {
                let v = next(&mut i).unwrap_or_default().to_lowercase();
                if v != "mpv" {
                    return Err("只支持 mpv 后端（ffplay 已移除）".to_string());
                }
            }
            "--mpv" => {
                if let Some(v) = next(&mut i) {
                    if !v.is_empty() {
                        o.mpv = Some(v);
                    }
                }
            }
            "--ao" => {
                if let Some(v) = next(&mut i) {
                    if !v.is_empty() {
                        o.ao = Some(v);
                    }
                }
            }
            "--mode" | "-m" => {
                let v = next(&mut i).unwrap_or_default().to_lowercase();
                o.play_mode = Some(v);
            }
            "--set-dir" => {
                if let Some(v) = next(&mut i) {
                    if !v.is_empty() {
                        o.set_dir = Some(v);
                    }
                }
            }
            "--set-remote" => {
                if let Some(v) = next(&mut i) {
                    if !v.is_empty() {
                        o.set_remote = Some(v);
                    }
                }
            }
            "--remote" => {
                if let Some(v) = next(&mut i) {
                    if !v.is_empty() {
                        o.remote = Some(v);
                    }
                }
            }
            "--remote-token" => {
                if let Some(v) = next(&mut i) {
                    if !v.is_empty() {
                        o.remote_token = Some(v);
                    }
                }
            }
            "--remote-bitrate" => {
                if let Some(v) = next(&mut i) {
                    let n = js_number(&v);
                    if n > 0.0 {
                        o.remote_bitrate = n;
                    }
                }
            }
            "--no-remote-mp3" => o.remote_mp3 = false,
            "--show-config" => o.show_config = true,
            "--forget" => o.forget = true,
            "--help" | "-h" => o.help = true,
            _ => rest.push(argv[i].clone()),
        }
        i += 1;
    }
    o.dir = rest.into_iter().next();
    Ok(o)
}

// ---------------- 外部工具定位 ----------------
pub fn find_tool(name: &str) -> String {
    let win = cfg!(windows);
    let mut dirs: Vec<String> = Vec::new();
    if win {
        dirs.push("C:\\ffmpeg\\bin".to_string());
    }
    dirs.extend(toolsearch::path_dirs());
    let exts: &[&str] = if win { &[".exe", ""] } else { &[""] };
    let mut cands: Vec<String> = Vec::new();
    for d in &dirs {
        for e in exts {
            cands.push(
                Path::new(d)
                    .join(format!("{}{}", name, e))
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    toolsearch::first_file(&cands).unwrap_or_else(|| name.to_string())
}

/// 对应 Node `askForDir`：提示输入目录，去空白与两端引号，空则当前目录。
pub fn ask_for_dir() -> Option<String> {
    use std::io::{BufRead, Write};
    print!("请输入音乐文件夹路径（可把文件夹拖进来，直接回车用当前目录）: ");
    let _ = std::io::stdout().flush();
    let stdin = std::io::stdin();
    let mut line = String::new();
    if stdin.lock().read_line(&mut line).is_err() {
        return None;
    }
    let _ = line.trim_end_matches(['\r', '\n']).len();
    let mut p = line.trim().to_string();
    if p.starts_with('"') || p.starts_with('\'') {
        p.remove(0);
    }
    if p.ends_with('"') || p.ends_with('\'') {
        p.pop();
    }
    if p.is_empty() {
        p = std::env::current_dir()
            .map(|d| d.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
    Some(p)
}

fn print_usage_short() {
    println!(
        "用法: tp <音乐目录> [--lyrics <歌词目录>]... [--no-recursive] [--volume 80] [--start 秒]"
    );
    println!("第一次用：把路径换成你的音乐文件夹，执行下面这一行（只需一次，之后直接运行 tp）");
    println!("  tp \"<你的音乐目录>\" --set-dir \"<你的音乐目录>\"");
}

fn print_help() {
    println!("term-player —— 终端音乐播放器（Rust 版，需要 mpv 与 ffprobe）");
    println!();
    println!("用法: tp [音乐目录] [选项]");
    println!();
    println!("  --lyrics <目录> / -l    额外的歌词目录，可以给多次");
    println!("  --no-recursive          只扫一层，不进子文件夹");
    println!("  --volume <0-600> / -v   音量，默认 80（上限看 --volume-max）");
    println!("  --volume-max <100-600>  音量上限，默认 200（100 以上是数字增益，会放大底噪）");
    println!("  --eq <on|off>           启动时打开/关闭均衡器（运行中按 e 打开面板）");
    println!("  --eq-gains <10 个数>    10 段增益 dB（31/62/125/250/500/1k/2k/4k/8k/16k，±12）");
    println!("  --eq-preamp/--eq-bass/--eq-treble <dB>   前置增益 / 低音 / 高音（±12）");
    println!("  --eq-limit              打开限幅器（防大增益削波）");
    println!("  --start <秒> / -s       从第几秒开始");
    println!("  --mode <all|one|shuffle> / -m   播放模式：循环 / 单曲 / 随机");
    println!("  --mpv <路径>            指定 mpv / mpv.net 可执行文件");
    println!("  --ao <名字>             指定 mpv 音频输出（Termux 上可试 aaudio / opensles / audiotrack）");
    println!("  --lyrics-lines <行数>   固定歌词区高度");
    println!("  --set-dir <目录>        记住默认音乐目录，以后直接运行 tp");
    println!("  --remote <URL>          连远程库（share-music 服务），和本地库并存，按 r 切换");
    println!("  --remote-token <token>  远程库的访问 token");
    println!("  --remote-bitrate <kbps> 远程转码码率（64-320，默认按服务端 192k）");
    println!("  --no-remote-mp3         远程直接播原文件（默认拉转码流，省流量）");
    println!("  --set-remote <URL>      把远程库记进配置（配合 --remote-token）");
    println!("  --show-config           打印当前配置");
    println!("  --forget                忘掉上次播放进度（其它配置不变）");
    println!("  --selftest              非交互自检：扫描 / 元数据 / 后端");
    println!("  --rendertest            渲染一帧并检查有没有超宽行");
    println!();
    println!("运行中按键:");
    println!("  空格 播/停   ↑↓ kj 选曲   Enter 播放   ←→ 快退/快进 5s   <> 倍速");
    println!("  n/p 切歌   m/M 播放模式   [ ] 分类   +/- 音量   / 搜索   l 列表   q 退出");
}

/// 配置里的值填进 opts / state：命令行永远优先于配置（对应 Node `mergeConfigIntoOpts`）。
pub fn merge_config_into_opts(opts: &mut Opts, state: &mut State, cfg: &Map<String, Value>) {
    if opts.dir.is_none() {
        if let Some(s) = cfg.get("musicDir").and_then(|v| v.as_str()) {
            if !s.is_empty() {
                opts.dir = Some(s.to_string());
            }
        }
    }
    if opts.ao.is_none() {
        if let Some(s) = cfg.get("ao").and_then(|v| v.as_str()) {
            if !s.is_empty() {
                opts.ao = Some(s.to_string());
            }
        }
    }
    if opts.lyrics_dirs.is_empty() {
        if let Some(arr) = cfg.get("lyricsDirs").and_then(|v| v.as_array()) {
            if !arr.is_empty() {
                opts.lyrics_dirs = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect();
            }
        }
    }
    // 播放模式：命令行 > 配置 > 默认顺序
    let mode_from = opts.play_mode.clone().or_else(|| {
        cfg.get("playMode")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    });
    if let Some(m) = &mode_from {
        if PLAY_MODES.iter().any(|(id, _)| id == m) {
            state.play_mode = m.clone();
        }
    }
    if !opts.volume_max_set {
        if let Some(v) = cfg.get("volumeMax").and_then(|v| v.as_f64()) {
            if v.is_finite() {
                opts.volume_max = v.clamp(100.0, 600.0).round();
            }
        }
    }
    if !opts.volume_set {
        if let Some(v) = cfg.get("volume").and_then(|v| v.as_f64()) {
            if v.is_finite() {
                opts.volume = v;
            }
        }
    }
    opts.volume = opts.volume.clamp(0.0, opts.volume_max).round();
    if !opts.eq_on_set {
        if let Some(b) = cfg.get("eqOn").and_then(|v| v.as_bool()) {
            opts.eq.on = b;
        }
    }
    if !opts.eq_gains_set {
        if let Some(arr) = cfg.get("eqGains") {
            if arr.is_array() {
                opts.eq.gains = eq::gains_from_value(arr);
            }
        }
    }
    if !opts.eq_preamp_set {
        if let Some(v) = cfg.get("eqPreamp").and_then(|v| v.as_f64()) {
            if v.is_finite() {
                opts.eq.preamp = eq::clamp_gain(v);
            }
        }
    }
    if !opts.eq_bass_set {
        if let Some(v) = cfg.get("eqBass").and_then(|v| v.as_f64()) {
            if v.is_finite() {
                opts.eq.bass = eq::clamp_gain(v);
            }
        }
    }
    if !opts.eq_treble_set {
        if let Some(v) = cfg.get("eqTreble").and_then(|v| v.as_f64()) {
            if v.is_finite() {
                opts.eq.treble = eq::clamp_gain(v);
            }
        }
    }
    if !opts.eq_limit_set {
        if let Some(b) = cfg.get("eqLimit").and_then(|v| v.as_bool()) {
            opts.eq.limit = b;
        }
    }
    state.eq = EqState {
        on: opts.eq.on,
        gains: eq::normalize_gains(&opts.eq.gains.map(|g| g as f64)),
        preamp: eq::clamp_gain(opts.eq.preamp as f64),
        bass: eq::clamp_gain(opts.eq.bass as f64),
        treble: eq::clamp_gain(opts.eq.treble as f64),
        limit: opts.eq.limit,
    };
    if let Some(sp) = cfg.get("speed").and_then(|v| v.as_f64()) {
        if (0.25..=4.0).contains(&sp) && sp.is_finite() {
            state.speed = sp;
        }
    }
    if let Some(vm) = cfg.get("viewMode").and_then(|v| v.as_str()) {
        if vm == "list" || vm == "lyrics" {
            state.view_mode = vm.to_string();
        }
    }
    if let Some(df) = cfg.get("dirFilter").and_then(|v| v.as_str()) {
        if !df.is_empty() {
            state.dir_filter = Some(df.to_string());
        }
    }
    if opts.remote.is_none() {
        if let Some(s) = cfg.get("remoteBase").and_then(|v| v.as_str()) {
            if !s.is_empty() {
                opts.remote = Some(s.to_string());
            }
        }
    }
    if opts.remote_token.is_none() {
        if let Some(s) = cfg.get("remoteToken").and_then(|v| v.as_str()) {
            if !s.is_empty() {
                opts.remote_token = Some(s.to_string());
            }
        }
    }
    if opts.remote_bitrate == 0.0 {
        if let Some(v) = cfg.get("remoteBitrate").and_then(|v| v.as_f64()) {
            if v > 0.0 {
                opts.remote_bitrate = v;
            }
        }
    }
}

// ---------------- 按键拆分 ----------------
/// 对应 Node `splitKeys`：识别已知方向/翻页序列，吞掉未知 CSI，单独 ESC 保留。
pub fn split_keys(chunk: &str) -> Vec<String> {
    let chars: Vec<char> = chunk.chars().collect();
    let seqs: [&str; 8] = [
        KEY_PGUP, KEY_PGDN, KEY_UP, KEY_DOWN, KEY_LEFT, KEY_RIGHT, KEY_HOME, KEY_END,
    ];
    let mut keys: Vec<String> = Vec::new();
    let mut i = 0;
    let n = chars.len();
    while i < n {
        if chars[i] == '\x1b' {
            let mut matched = false;
            for sq in seqs.iter() {
                let sc: Vec<char> = sq.chars().collect();
                if i + sc.len() <= n && chars[i..i + sc.len()] == sc[..] {
                    keys.push((*sq).to_string());
                    i += sc.len();
                    matched = true;
                    break;
                }
            }
            if matched {
                continue;
            }
            if i + 1 < n && chars[i + 1] == '[' {
                let mut j = i + 2;
                while j < n && (chars[j].is_ascii_digit() || chars[j] == ';' || chars[j] == '?') {
                    j += 1;
                }
                i = if j < n { j + 1 } else { j };
                continue;
            }
            keys.push("\x1b".to_string());
            i += 1;
            continue;
        }
        keys.push(chars[i].to_string());
        i += 1;
    }
    keys
}

// ---------------- App ----------------
/// 一首等待远程歌词回包的请求（歌 path、歌 name、接收端）。
pub type PendingLyric = (String, String, Receiver<Result<Option<String>, String>>);
/// 测试桩：替代真实 `MpvBackend::load` 执行一次载入（src、时长、起点、参数）。
/// 生产环境为 `None`，走真实 mpv；测试用它在同一进程里模拟慢/快两次并发载入。
pub type LoadStub = Arc<dyn Fn(&str, f64, f64, &LoadOpts) -> Result<(), String> + Send + Sync>;

pub struct App {
    pub state: State,
    pub opts: Opts,
    pub cfg: ConfigStore,
    pub probe: ProbeStore,
    pub lyrics_cache: LyricsCache,
    pub remote_lyrics: HashMap<String, Option<Lrc>>,
    pub ffprobe: String,
    pub lrc_dirs: Vec<String>,
    pub backend: Option<Arc<MpvBackend>>,
    pub meta_queue: VecDeque<String>,
    pub load_seq: u64,
    pub pending_load: Option<Receiver<(u64, Result<(), String>)>>,
    pub load_stub: Option<LoadStub>,
    pub pending_remote: Option<Receiver<Result<Vec<Song>, String>>>,
    pub remote_announce: bool,
    pub pending_lyrics: Vec<PendingLyric>,
    pub last_meta_kick: u64,
    pub last_idle_render: u64,
    /// 本次载入开始时刻（ms）；0 表示当前不在载入（测试里手动置 loading 时不会误触发提示）。
    pub load_started_ms: u64,
    /// 下一次刷新「正在载入…已等 Ns」提示的时刻（ms）。
    pub load_note_at: u64,
    pub render_error_logged: bool,
    pub lyrics_building: bool,
    pub tui_active: bool,
    pub cleaned: bool,
    pub exit_code: Option<i32>,
    pub last_frame: Vec<String>,
    pub full_redraw: bool,
    pub cursor_shown: bool,
    pub cols: usize,
    pub rows: usize,
    pub last_fs_poll: u64,
    pub last_lrc_poll: u64,
    /// `<配置目录>/playlists/`：外部维护的 .m3u8 歌单文件所在目录（只读）
    pub playlists_dir: PathBuf,
    /// 当前歌单作用域下、未经搜索过滤的歌曲（与 state.view 对应）
    pub playlist_songs: Vec<Song>,
}

impl App {
    pub fn new(opts: Opts, cfg: ConfigStore) -> Self {
        let ffprobe = find_tool("ffprobe");
        let playlists_dir = playlists::playlists_dir(&cfg.path);
        Self {
            state: State::default(),
            opts,
            cfg,
            probe: ProbeStore::new(),
            lyrics_cache: LyricsCache::new(),
            remote_lyrics: HashMap::new(),
            ffprobe,
            lrc_dirs: Vec::new(),
            backend: None,
            meta_queue: VecDeque::new(),
            load_seq: 0,
            pending_load: None,
            load_stub: None,
            pending_remote: None,
            remote_announce: false,
            pending_lyrics: Vec::new(),
            last_meta_kick: 0,
            last_idle_render: 0,
            load_started_ms: 0,
            load_note_at: 0,
            render_error_logged: false,
            lyrics_building: false,
            tui_active: false,
            cleaned: false,
            exit_code: None,
            last_frame: Vec::new(),
            full_redraw: false,
            cursor_shown: false,
            cols: 100,
            rows: 30,
            last_fs_poll: 0,
            last_lrc_poll: 0,
            playlists_dir,
            playlist_songs: Vec::new(),
        }
    }

    // ---------------- 通用 ----------------
    pub fn say(&mut self, msg: &str, ms: u64) {
        self.state.message = msg.to_string();
        self.state.message_at = now_ms() + ms;
        self.state.dirty = true;
    }

    /// 把对某首歌的修改同步到所有持有它的列表（Rust 里 Song 是值拷贝，Node 里是共享引用）。
    pub fn update_song(&mut self, path: &str, mut f: impl FnMut(&mut Song)) {
        for s in &mut self.state.local_songs {
            if s.path == path {
                f(s);
            }
        }
        for s in &mut self.state.remote_songs {
            if s.path == path {
                f(s);
            }
        }
        for s in &mut self.state.songs {
            if s.path == path {
                f(s);
            }
        }
        for s in &mut self.state.view {
            if s.path == path {
                f(s);
            }
        }
        for s in &mut self.playlist_songs {
            if s.path == path {
                f(s);
            }
        }
        if let Some(p) = &mut self.state.playing {
            if p.path == path {
                f(p);
            }
        }
    }

    fn song_by_path(&self, path: &str) -> Option<&Song> {
        if let Some(s) = self.state.view.iter().find(|s| s.path == path) {
            return Some(s);
        }
        if let Some(s) = self.state.playing.as_ref().filter(|s| s.path == path) {
            return Some(s);
        }
        self.state.songs.iter().find(|s| s.path == path)
    }

    // ---------------- 均衡器 ----------------
    pub fn apply_eq(&mut self) {
        if let Some(b) = &self.backend {
            b.set_eq(&self.state.eq);
        }
        self.state.dirty = true;
    }

    pub fn close_eq_panel(&mut self) {
        self.state.eq_panel = None;
        self.state.dirty = true;
        let patch = config::eq_patch(&self.state.eq);
        self.cfg.save(&patch);
        let msg = if self.state.eq.on {
            "均衡器已开启"
        } else {
            "均衡器已关闭"
        };
        self.say(msg, 1200);
    }

    pub fn adjust_eq_item(&mut self, delta: i32) {
        let items = eq::items();
        let Some(sel) = self.state.eq_panel else {
            return;
        };
        let Some(it) = items.get(sel).cloned() else {
            return;
        };
        if it.kind == EqKind::Limit {
            self.state.eq.limit = !self.state.eq.limit;
            self.apply_eq();
            let msg = format!("限幅器：{}", if self.state.eq.limit { "开" } else { "关" });
            self.say(&msg, 900);
            return;
        }
        let cur = self.state.eq.value_of(&it);
        let g = eq::clamp_gain((cur + delta) as f64);
        if g == cur {
            return;
        }
        match it.kind {
            EqKind::Preamp => self.state.eq.preamp = g,
            EqKind::Band(i) => self.state.eq.gains[i] = g,
            EqKind::Bass => self.state.eq.bass = g,
            EqKind::Treble => self.state.eq.treble = g,
            EqKind::Limit => {}
        }
        self.apply_eq();
        let msg = format!("{} {}{} dB", it.label, if g > 0 { "+" } else { "" }, g);
        self.say(&msg, 900);
    }

    pub fn handle_eq_panel_key(&mut self, buf: &str) {
        let n = eq::items().len();
        let Some(sel) = self.state.eq_panel else {
            return;
        };
        match buf {
            KEY_UP => {
                self.state.eq_panel = Some((sel + n - 1) % n);
                self.state.dirty = true;
            }
            KEY_DOWN => {
                self.state.eq_panel = Some((sel + 1) % n);
                self.state.dirty = true;
            }
            KEY_LEFT => self.adjust_eq_item(-1),
            KEY_RIGHT => self.adjust_eq_item(1),
            " " => {
                self.state.eq.on = !self.state.eq.on;
                self.apply_eq();
            }
            "e" | KEY_ESC | "\r" | "\n" => self.close_eq_panel(),
            _ => {}
        }
    }

    // ---------------- 歌单（外部维护的 .m3u8 文件，只读） ----------------
    /// 从 `<配置目录>/playlists/` 重新读取全部 `.m3u8`（程序只读；新增/改名/删除歌单都在程序外改文件）。
    pub fn refresh_playlists(&mut self) {
        self.state.playlists = playlists::load_all(&self.playlists_dir);
        // 作用域歌单被外部删掉/改名 → 安静退回曲库
        if let Some(scope) = self.state.playlist_scope.clone() {
            if !self.state.playlists.iter().any(|p| p.name == scope) {
                self.exit_playlist_scope(false);
            }
        }
        self.state.dirty = true;
    }

    /// 重新按当前歌单的 entries 解析歌曲（本地/远程库变化后都要调）。
    fn reload_scope_songs(&mut self) -> usize {
        let Some(scope) = self.state.playlist_scope.clone() else {
            return 0;
        };
        let Some(p) = self
            .state
            .playlists
            .iter()
            .find(|p| p.name == scope)
            .cloned()
        else {
            return 0;
        };
        let r = playlists::resolve(
            &p.entries,
            &self.state.local_songs,
            &self.state.remote_songs,
            &self.playlists_dir,
            self.opts.dir.as_deref(),
        );
        let prev = self.state.view.get(self.state.sel).map(|s| s.path.clone());
        self.playlist_songs = r.songs;
        self.apply_filter();
        if let Some(pp) = prev {
            if let Some(i) = self.state.view.iter().position(|s| s.path == pp) {
                self.state.sel = i;
            }
        }
        r.missing
    }

    /// 进入歌单作用域：`view` 改由该歌单提供，n/p、自动切歌、随机、搜索都沿用现有逻辑。
    pub fn activate_playlist(&mut self, idx: usize) {
        let Some(p) = self.state.playlists.get(idx).cloned() else {
            self.say("没有这个歌单（按 [ ] 切换）", 2000);
            return;
        };
        self.state.playlist_scope = Some(p.name.clone());
        self.state.filter.clear();
        self.state.sel = 0;
        self.state.shuffle_deck.clear();
        let missing = self.reload_scope_songs();
        if let Some(cur) = &self.state.playing {
            if let Some(i) = self.state.view.iter().position(|s| s.path == cur.path) {
                self.state.sel = i;
            }
        }
        let has_remote = p.entries.iter().any(|e| e.kind == EntryKind::Remote);
        if has_remote
            && self.state.remote_songs.is_empty()
            && self.opts.remote.is_some()
            && !self.state.remote_loading
        {
            self.load_remote_library(false);
        }
        let n = self.state.view.len();
        let msg = if missing > 0 {
            format!("歌单「{}」：{} 首（{} 首找不到）", p.name, n, missing)
        } else {
            format!("歌单「{}」：{} 首", p.name, n)
        };
        self.say(&msg, 2500);
        self.state.dirty = true;
    }

    /// 退出歌单作用域，回到当前曲库（保留原来的分类过滤）。
    pub fn exit_playlist_scope(&mut self, announce: bool) {
        if self.state.playlist_scope.take().is_none() {
            return;
        }
        self.playlist_songs.clear();
        self.state.filter.clear();
        self.state.sel = 0;
        self.state.shuffle_deck.clear();
        self.state.songs = if self.state.lib == "remote" {
            self.state.remote_songs.clone()
        } else {
            self.state.local_songs.clone()
        };
        self.rebuild_dirs();
        self.apply_filter();
        if announce {
            self.say("已回到曲库", 1500);
        }
        self.state.dirty = true;
    }

    /// 启动时恢复上次所在的歌单（`config.json` 的 `playlist` 字段）。
    /// 歌单已被删/改名就返回 false，安静地留在曲库。
    /// 本地库此时已经扫描完；纯远程条目要等 `poll_remote` 回来后由它再解析一次。
    pub fn restore_playlist_scope(&mut self, name: &str) -> bool {
        let Some(idx) = self.state.playlists.iter().position(|p| p.name == name) else {
            return false;
        };
        self.activate_playlist(idx);
        let n = self.state.view.len();
        self.say(&format!("已恢复上次的歌单「{}」：{} 首", name, n), 2500);
        true
    }

    /// `[` / `]`：在左栏这一列里一路循环——全部 → 分类各节点 → 各歌单 → 全部。
    /// 停在分类 = 曲库视图（该分类）；停在歌单 = 进入歌单作用域。每次切换前重新读一遍歌单文件。
    pub fn cycle_sidebar(&mut self, step: i32) {
        self.refresh_playlists();
        let mut names: Vec<Option<String>> = vec![None];
        for d in &self.state.dirs {
            names.push(Some(d.name.clone()));
        }
        let ncat = names.len();
        let total = ncat + self.state.playlists.len();
        if total <= 1 {
            return;
        }
        let cur = if let Some(scope) = &self.state.playlist_scope {
            self.state
                .playlists
                .iter()
                .position(|p| &p.name == scope)
                .map(|i| ncat + i)
                .unwrap_or(0)
        } else {
            names
                .iter()
                .position(|n| *n == self.state.dir_filter)
                .unwrap_or(0)
        };
        let next = (cur as i32 + step).rem_euclid(total as i32) as usize;
        if next < ncat {
            if self.state.playlist_scope.is_some() {
                self.exit_playlist_scope(false);
            }
            self.state.dir_filter = names[next].clone();
            self.apply_filter();
            let label = self
                .state
                .dir_filter
                .clone()
                .unwrap_or_else(|| "全部".to_string());
            let n = self.state.view.len();
            self.say(&format!("分类：{}（{} 首）", label, n), 1600);
            self.state.dirty = true;
        } else {
            self.activate_playlist(next - ncat);
        }
        self.save_play_state(true);
    }

    // ---------------- 库 ----------------
    /// 对应 Node `resolveLyricDirs`：显式目录 + 曲库 + 父目录下的常见歌词目录，小写去重，只留存在的目录。
    pub fn resolve_lyric_dirs(&self, music_dir: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut add = |p: &str| {
            out.push(paths::resolve(p).to_string_lossy().into_owned());
        };
        for d in &self.opts.lyrics_dirs {
            if !d.trim().is_empty() {
                add(d);
            }
        }
        let music = paths::resolve(music_dir);
        let music_s = music.to_string_lossy().into_owned();
        add(&music_s);
        let parent = music
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let cands = ["lyrics", "Lyrics", "歌词", "歌詞", "lrc", "LRC"];
        for c in cands {
            if let Some(p) = music.join(c).to_str() {
                add(p);
            }
            if !parent.is_empty() {
                if let Some(p) = Path::new(&parent).join(c).to_str() {
                    add(p);
                }
            }
        }
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut uniq: Vec<String> = Vec::new();
        for d in out {
            let key = paths::path_key(&d);
            if seen.insert(key) {
                uniq.push(d);
            }
        }
        uniq.into_iter().filter(|d| Path::new(d).is_dir()).collect()
    }

    pub fn rescan(&mut self, keep_playing: bool) -> bool {
        self.state.scanning = true;
        self.state.dirty = true;
        let list: Vec<Song> = match &self.opts.dir {
            Some(dir) => library::scan(dir, self.opts.recursive),
            None => Vec::new(),
        };
        let prev = self.state.local_songs.clone();
        let same = !prev.is_empty()
            && prev.len() == list.len()
            && list.iter().enumerate().all(|(i, f)| {
                let p = &prev[i];
                p.path == f.path && p.size == f.size && (p.mtime - f.mtime).abs() < 1.0
            });
        if same {
            self.state.scanning = false;
            return false;
        }
        let sel_before = self.state.view.get(self.state.sel).map(|s| s.path.clone());
        let prev_playing = if keep_playing {
            self.state.playing.clone()
        } else {
            None
        };
        let by_path: HashMap<String, Song> =
            prev.iter().map(|s| (s.path.clone(), s.clone())).collect();
        let new_list: Vec<Song> = list
            .into_iter()
            .map(|f| {
                if let Some(old) = by_path.get(&f.path) {
                    if old.size == f.size && (old.mtime - f.mtime).abs() < 1.0 {
                        return old.clone();
                    }
                    self.probe.forget(&f.path);
                }
                f
            })
            .collect();
        self.state.local_songs = new_list;
        if self.state.lib == "local" {
            self.state.songs = self.state.local_songs.clone();
        }
        if self.state.playlist_scope.is_some() {
            self.reload_scope_songs();
        } else if self.state.lib == "local" {
            self.rebuild_dirs();
            self.apply_filter();
        }
        if let Some(sb) = sel_before {
            if let Some(vi) = self.state.view.iter().position(|s| s.path == sb) {
                self.state.sel = vi;
            }
        }
        if let Some(pp) = prev_playing {
            let alive = self
                .state
                .local_songs
                .iter()
                .find(|s| s.path == pp.path)
                .cloned()
                .or_else(|| {
                    self.state
                        .remote_songs
                        .iter()
                        .find(|s| s.path == pp.path)
                        .cloned()
                });
            if let Some(a) = alive {
                self.state.playing = Some(a);
            } else {
                self.state.playing = None;
                self.state.lrc = None;
                if let Some(b) = &self.backend {
                    b.stop();
                }
                self.say("当前歌曲已被移除", 2500);
            }
        }
        self.state.scanning = false;
        self.state.dirty = true;
        self.kick_meta(self.rows);
        true
    }

    pub fn rebuild_dirs(&mut self) {
        let (dirs, filter) =
            library::rebuild_dirs(&self.state.songs, self.state.dir_filter.as_deref());
        self.state.dirs = dirs;
        self.state.dir_filter = filter;
    }

    pub fn apply_filter(&mut self) {
        let f = self.state.filter.trim().to_lowercase();
        // 歌单作用域：view 来自歌单（保持 m3u8 里的顺序），搜索只在歌单内过滤。
        if self.state.playlist_scope.is_some() {
            let view: Vec<Song> = self
                .playlist_songs
                .iter()
                .filter(|s| f.is_empty() || Self::song_matches(s, &f))
                .cloned()
                .collect();
            self.state.view = view;
            if self.state.sel >= self.state.view.len() {
                self.state.sel = self.state.view.len().saturating_sub(1);
            }
            self.state.shuffle_deck.clear();
            return;
        }
        let base: Vec<Song> = self
            .state
            .songs
            .iter()
            .filter(|s| match &self.state.dir_filter {
                Some(df) => library::dir_name_of(s) == df,
                None => true,
            })
            .cloned()
            .collect();
        let mut view: Vec<Song> = if f.is_empty() {
            base
        } else {
            base.into_iter()
                .filter(|s| Self::song_matches(s, &f))
                .collect()
        };
        let rank: HashMap<String, usize> = self
            .state
            .dirs
            .iter()
            .enumerate()
            .map(|(i, d)| (d.name.clone(), i))
            .collect();
        let len = self.state.dirs.len();
        view.sort_by_key(|s| rank.get(library::dir_name_of(s)).copied().unwrap_or(len));
        self.state.view = view;
        if self.state.sel >= self.state.view.len() {
            self.state.sel = self.state.view.len().saturating_sub(1);
        }
        self.state.shuffle_deck = Vec::new();
    }

    fn song_matches(s: &Song, f: &str) -> bool {
        let album = s.meta.as_ref().map(|m| m.album.clone()).unwrap_or_default();
        let hay = format!("{} {} {} {}", s.base, s.name, song_artist(s), album).to_lowercase();
        hay.contains(f)
    }

    pub fn in_dir(song: &Song, name: &str) -> bool {
        library::dir_name_of(song) == name
    }

    pub fn cycle_dir(&mut self, step: i32) {
        let mut names: Vec<Option<String>> = Vec::new();
        names.push(None);
        for d in &self.state.dirs {
            names.push(Some(d.name.clone()));
        }
        let mut i = names
            .iter()
            .position(|n| *n == self.state.dir_filter)
            .unwrap_or(0) as i32;
        i = (i + step + names.len() as i32).rem_euclid(names.len() as i32);
        self.state.dir_filter = names[i as usize].clone();
        self.apply_filter();
        self.save_play_state(true);
        let cur = self
            .state
            .dir_filter
            .clone()
            .unwrap_or_else(|| "全部".to_string());
        let n = self.state.view.len();
        self.say(&format!("分类：{}（{} 首）", cur, n), 1600);
        self.state.dirty = true;
    }

    // ---------------- 本地/远程库 ----------------
    pub fn load_remote_library(&mut self, announce: bool) -> bool {
        if self.opts.remote.is_none() || self.state.remote_loading {
            return false;
        }
        let Some(base) = self.opts.remote.clone() else {
            return false;
        };
        let token = self.opts.remote_token.clone().unwrap_or_default();
        let mp3 = self.opts.remote_mp3;
        let bitrate = if self.opts.remote_bitrate > 0.0 {
            self.opts.remote_bitrate as u64
        } else {
            0
        };
        self.state.remote_loading = true;
        self.remote_announce = announce;
        let (tx, rx) = mpsc::channel();
        self.pending_remote = Some(rx);
        thread::spawn(move || {
            let sopts = remote::ScanOpts::new(&base, &token, mp3, bitrate);
            let r = remote::scan_list(&sopts);
            let _ = tx.send(r);
        });
        true
    }

    pub fn switch_lib(&mut self) {
        // 在歌单里按 r：先退出歌单作用域，再按原来的逻辑切本地/远程库。
        if self.state.playlist_scope.is_some() {
            self.exit_playlist_scope(false);
        }
        let other = if self.state.lib == "local" {
            "remote"
        } else {
            "local"
        };
        if other == "remote" && self.state.remote_songs.is_empty() {
            if self.opts.remote.is_none() {
                self.say("没有配置远程库（用 tp --set-remote <地址> 设置）", 3000);
                return;
            }
            if self.state.remote_loading {
                self.say("远程库还在连，稍等一下…", 2000);
                return;
            }
            self.say("正在连接远程库…", 0);
            self.load_remote_library(true);
            return;
        }
        if other == "local" && self.state.local_songs.is_empty() {
            self.say("本地库是空的", 2000);
            return;
        }
        self.state.lib = other.to_string();
        self.state.songs = if other == "remote" {
            self.state.remote_songs.clone()
        } else {
            self.state.local_songs.clone()
        };
        self.state.dir_filter = None;
        self.state.filter.clear();
        self.rebuild_dirs();
        self.apply_filter();
        self.state.sel = 0;
        let n = self.state.songs.len();
        let msg = if other == "remote" {
            format!("已切到远程库（{} 首）", n)
        } else {
            format!("已切回本地库（{} 首）", n)
        };
        self.say(&msg, 2500);
        self.state.dirty = true;
    }

    // ---------------- 元数据 ----------------
    pub fn kick_meta(&mut self, rows: usize) -> usize {
        let rows = if rows == 0 { 24 } else { rows };
        let from = self.state.sel.saturating_sub(6);
        let to = (from + rows + 12).min(self.state.view.len());
        let mut want: Vec<String> = Vec::new();
        if let Some(p) = &self.state.playing {
            if p.meta.is_none() {
                want.push(p.path.clone());
            }
        }
        for s in &self.state.view[from..to] {
            want.push(s.path.clone());
        }
        let mut added = 0;
        for path in want {
            let Some(s) = self.song_by_path(&path).cloned() else {
                continue;
            };
            if s.meta.is_none()
                && !s.meta_pending
                && s.url.is_none()
                && s.meta_fail < 3
                && !self.meta_queue.iter().any(|q| q == &path)
            {
                self.update_song(&path, |x| x.meta_pending = true);
                self.meta_queue.push_back(path);
                added += 1;
            }
        }
        // 队列里还有积压时也要继续泵：以前只在「这一轮新增了项」时才调用 pump，
        // 首轮 3 首之后就再也不动，其余可见行的时长一直停在 --:--（2026-12-23 修）。
        if added > 0 || !self.meta_queue.is_empty() {
            self.pump_meta();
        }
        added
    }

    pub fn pump_meta(&mut self) {
        // 每次最多真正起 3 个 ffprobe（冷缓存时不长时间阻塞界面）；缓存命中不设上限，
        // 一次就把可见范围补齐（元数据缓存通常覆盖整个曲库）。
        let mut ran = 0;
        let mut spawned = 0;
        while ran < 256 && spawned < 3 {
            let Some(path) = self.meta_queue.pop_front() else {
                break;
            };
            ran += 1;
            let spawns_before = self.probe.stats.spawns;
            let m = self.probe.probe(&self.ffprobe, &path);
            if self.probe.stats.spawns > spawns_before {
                spawned += 1;
            }
            let ok = m.ok;
            if ok {
                self.update_song(&path, |s| {
                    s.meta = Some(m.clone());
                    s.meta_fail = 0;
                    s.meta_pending = false;
                });
            } else {
                self.update_song(&path, |s| {
                    s.meta = None;
                    s.meta_fail += 1;
                    s.meta_pending = false;
                });
            }
            self.state.dirty = true;
            if let Some(pl) = self.state.playing.clone() {
                if pl.path == path && self.state.lrc.is_none() {
                    self.load_lyrics_for(&pl);
                }
            }
        }
    }

    // ---------------- 歌词 ----------------
    pub fn rebuild_lyrics_index(&mut self) {
        self.state.lyrics_index = self.lyrics_cache.build_index(&self.lrc_dirs, false);
        self.state.lyrics_ready = true;
        self.state.dirty = true;
    }

    pub fn load_lyrics_for(&mut self, song: &Song) {
        if let Some(url) = &song.lyric_url {
            if let Some(cached) = self.remote_lyrics.get(&song.path) {
                self.state.lrc = cached.clone().map(|mut l| {
                    l.file = None;
                    l.score = 100;
                    l
                });
                self.state.dirty = true;
                return;
            }
            self.state.lrc = None;
            self.state.dirty = true;
            let (tx, rx) = mpsc::channel();
            let url = url.clone();
            thread::spawn(move || {
                let r = remote::fetch_text(&url);
                let _ = tx.send(r);
            });
            self.pending_lyrics
                .push((song.path.clone(), song.name.clone(), rx));
            return;
        }
        let hit = lyrics::match_song(song, &self.state.lyrics_index);
        self.state.lrc = hit.map(|h| Lrc {
            lines: h.item.parsed.lines.clone(),
            meta: h.item.parsed.meta.clone(),
            file: Some(h.item.file.clone()),
            score: h.score,
        });
        self.state.dirty = true;
    }

    fn on_lyrics_fetched(&mut self, path: &str, name: &str, res: Result<Option<String>, String>) {
        match res {
            Ok(text_opt) => {
                let parsed: Option<Lrc> = match text_opt {
                    None => None,
                    Some(text) => {
                        let p = lyrics::parse_lrc(&text, name);
                        if p.lines.is_empty() {
                            None
                        } else {
                            Some(Lrc {
                                lines: p.lines,
                                meta: p.meta,
                                file: None,
                                score: 100,
                            })
                        }
                    }
                };
                self.remote_lyrics.insert(path.to_string(), parsed.clone());
                if let Some(pl) = &self.state.playing {
                    if pl.path == path {
                        self.state.lrc = parsed;
                        self.state.dirty = true;
                    }
                }
            }
            Err(e) => {
                let is_cur = self
                    .state
                    .playing
                    .as_ref()
                    .map(|p| p.path == path)
                    .unwrap_or(false);
                if is_cur {
                    self.say(&format!("歌词加载失败：{}", e), 3000);
                }
            }
        }
    }

    // ---------------- 播放 ----------------
    /// 载入超时：远程歌首播要等 share-music 转码，给 30 s；本地歌 4 s 快速失败。
    /// 远程单次超时不算最终失败：`backend::load` 会在同一代内自动重发 loadfile 重试（最多 3 次）。
    pub fn load_timeout_ms(song: &Song) -> u64 {
        if song.url.is_some() {
            30000
        } else {
            4000
        }
    }

    pub fn play_song(&mut self, song_in: Song, start_sec: f64, load_opts: &LoadOpts, follow: bool) {
        self.load_seq += 1;
        let gen = self.load_seq;
        if let Some(pl) = &self.state.playing {
            if pl.path != song_in.path {
                self.save_play_state(true);
            }
        }
        let mut start = start_sec;
        if start == 0.0 {
            if let Some(r) = &self.state.resume {
                if r.path == song_in.path {
                    start = r.position;
                    self.state.resume = None;
                }
            }
        }
        let mut song = song_in;
        self.state.playing = Some(song.clone());
        self.state.loading = true;
        self.load_started_ms = now_ms();
        self.load_note_at = 0;
        self.state.lrc = None;
        self.state.dirty = true;
        if song.meta.is_none() && song.url.is_none() {
            let m = self.probe.probe(&self.ffprobe, &song.path);
            if m.ok {
                song.meta = Some(m);
                song.meta_fail = 0;
            } else {
                song.meta = None;
                song.meta_fail += 1;
            }
            song.meta_pending = false;
            let meta = song.meta.clone();
            let fails = song.meta_fail;
            self.state.playing = Some(song.clone());
            let path = song.path.clone();
            self.update_song(&path, |s| {
                s.meta = meta.clone();
                s.meta_fail = fails;
                s.meta_pending = false;
            });
        }
        let dur = song.meta.as_ref().map(|m| m.duration).unwrap_or(0.0);
        if follow {
            if let Some(vi) = self.state.view.iter().position(|s| s.path == song.path) {
                self.state.sel = vi;
            }
        }
        self.load_lyrics_for(&song);
        let src = song.url.clone().unwrap_or_else(|| song.path.clone());
        let lo = LoadOpts {
            paused: load_opts.paused,
            timeout_ms: Self::load_timeout_ms(&song),
        };
        let be = match &self.backend {
            Some(b) => b.clone(),
            None => {
                if gen == self.load_seq {
                    self.state.loading = false;
                    self.load_started_ms = 0;
                }
                return;
            }
        };
        let (tx, rx) = mpsc::channel();
        self.pending_load = Some(rx);
        let stub = self.load_stub.clone();
        thread::spawn(move || {
            let r = match stub {
                Some(f) => f(&src, dur, start, &lo),
                None => be.load(&src, dur, start, &lo),
            };
            let _ = tx.send((gen, r));
        });
    }

    pub fn start_song(&mut self, song: Song, start_sec: f64, load_opts: &LoadOpts, follow: bool) {
        self.play_song(song, start_sec, load_opts, follow);
    }

    /// 处理一次载入结果：只有最新一次发出的载入（gen == load_seq）才能落状态；
    /// 慢的旧载入回来时静默丢弃，避免把后一次切歌的状态改回去。
    pub fn apply_load_result(&mut self, gen: u64, res: Result<(), String>) {
        if gen != self.load_seq {
            return;
        }
        self.state.loading = false;
        if let Err(e) = res {
            let mut why = e;
            let tail = if self.state.backend_name == "mpv" {
                self.backend
                    .as_ref()
                    .map(|b| b.stderr_tail(2000))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if !tail.is_empty() {
                let cut: String = tail.chars().take(110).collect();
                why.push_str(&format!("（mpv: {}）", cut));
            }
            let msg: String = why.chars().take(140).collect();
            self.say(&format!("播放失败：{}", msg), 8000);
        } else if self.state.message.starts_with("正在载入…已等") {
            // 载入成功后别让「已等 Ns」再挂着
            self.state.message.clear();
            self.state.message_at = 0;
            self.state.dirty = true;
        }
    }

    /// 收取后台载入线程的结果；由 `tick` 每帧调用，测试也可直接驱动。
    pub fn poll_load(&mut self) {
        let Some(rx) = &self.pending_load else { return };
        match rx.try_recv() {
            Ok((gen, res)) => {
                self.pending_load = None;
                self.apply_load_result(gen, res);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.pending_load = None;
            }
        }
    }

    /// 载入耗时提示：远程首播要等转码/建连，超过 3 秒还没好就每秒把顶栏提示更新成
    /// 「正在载入…已等 Ns」，让慢载入看起来是在等而不是卡住。
    /// 只对经 `play_song` 发起的载入生效（`load_started_ms > 0`），测试里手动置 loading 不会误触发。
    pub fn update_load_note(&mut self, now: u64) {
        if !self.state.loading || self.load_started_ms == 0 {
            return;
        }
        let elapsed = now.saturating_sub(self.load_started_ms);
        if elapsed >= 3000 && now >= self.load_note_at {
            let note = format!("正在载入…已等 {}s", elapsed / 1000);
            self.say(&note, 1300);
            self.load_note_at = now + 1000;
        }
    }

    fn poll_events(&mut self) {
        let be = self.backend.clone();
        if let Some(b) = be {
            b.poll_tick();
            let evs = b.take_events();
            for ev in evs {
                match ev {
                    BackendEvent::Ended => {
                        if self.state.view.is_empty() {
                            self.state.dirty = true;
                        } else {
                            self.play_next(1, true);
                        }
                    }
                    BackendEvent::Error(msg) => {
                        let cut: String = msg.chars().take(80).collect();
                        self.say(&format!("播放出错：{}", cut), 5000);
                    }
                }
            }
        }
    }

    /// 收取后台远程库扫描结果（`tick` 每帧调用；测试可直接驱动）。
    pub fn poll_remote(&mut self) {
        let Some(rx) = &self.pending_remote else {
            return;
        };
        match rx.try_recv() {
            Ok(res) => {
                self.pending_remote = None;
                self.state.remote_loading = false;
                self.state.dirty = true;
                match res {
                    Ok(songs) => {
                        self.state.remote_songs = songs;
                        if self.state.playlist_scope.is_some() {
                            // 歌单里的远程条目现在能解析了；顺带把库状态切对（退出歌单后是远程库）
                            if self.state.local_songs.is_empty() && self.state.lib == "local" {
                                self.state.lib = "remote".to_string();
                                self.state.songs = self.state.remote_songs.clone();
                            }
                            let _ = self.reload_scope_songs();
                            if self.remote_announce {
                                self.switch_lib();
                            }
                        } else {
                            if self.state.lib == "remote"
                                || (self.state.local_songs.is_empty()
                                    && self.state.songs.is_empty())
                            {
                                self.state.lib = "remote".to_string();
                                self.state.songs = self.state.remote_songs.clone();
                                self.rebuild_dirs();
                                self.apply_filter();
                                self.state.sel = 0;
                                let n = self.state.remote_songs.len();
                                self.say(&format!("已连上远程库（{} 首）", n), 3000);
                            }
                            if self.remote_announce {
                                self.switch_lib();
                            }
                        }
                    }
                    Err(e) => {
                        if self.remote_announce {
                            self.say(&format!("连不上远程库：{}", e), 5000);
                        } else {
                            eprintln!("连不上远程库：{}", e);
                        }
                    }
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.pending_remote = None;
                self.state.remote_loading = false;
                self.state.dirty = true;
            }
        }
    }

    /// 收取后台远程歌词结果（`tick` 每帧调用；测试可直接驱动）。
    pub fn poll_lyrics(&mut self) {
        let mut i = 0;
        while i < self.pending_lyrics.len() {
            match self.pending_lyrics[i].2.try_recv() {
                Ok(res) => {
                    let (path, name, _) = self.pending_lyrics.remove(i);
                    self.on_lyrics_fetched(&path, &name, res);
                }
                Err(TryRecvError::Empty) => i += 1,
                Err(TryRecvError::Disconnected) => {
                    self.pending_lyrics.remove(i);
                }
            }
        }
    }

    // ---------------- 播放模式 ----------------
    pub fn next_play_mode_id(id: &str, dir: i32) -> String {
        let i = PLAY_MODES
            .iter()
            .position(|(m, _)| *m == id)
            .map(|x| x as i32)
            .unwrap_or(0);
        let len = PLAY_MODES.len() as i32;
        let j = (i + dir + len).rem_euclid(len);
        PLAY_MODES[j as usize].0.to_string()
    }

    pub fn play_mode_info(&self) -> (&'static str, &'static str) {
        PLAY_MODES
            .iter()
            .find(|(id, _)| *id == self.state.play_mode)
            .copied()
            .unwrap_or(PLAY_MODES[0])
    }

    pub fn cycle_play_mode(&mut self, dir: i32) -> (&'static str, &'static str) {
        self.state.play_mode = Self::next_play_mode_id(&self.state.play_mode, dir);
        self.state.shuffle_deck = Vec::new();
        let mut patch = Map::new();
        patch.insert(
            "playMode".into(),
            Value::String(self.state.play_mode.clone()),
        );
        self.cfg.save(&patch);
        let info = self.play_mode_info();
        let msg = format!(
            "播放模式：{}{}",
            info.1,
            if info.0 == "one" {
                "（播完重播这首）"
            } else {
                ""
            }
        );
        self.say(&msg, 1600);
        self.state.dirty = true;
        info
    }

    /// 洗牌：当前这首压到牌堆最底。用简单 LCG 取随机数（无额外依赖）。
    pub fn refill_shuffle_deck(&mut self, cur: i32) -> Vec<usize> {
        let n = self.state.view.len();
        let mut deck: Vec<usize> = (0..n).collect();
        let mut seed = now_ms()
            .wrapping_mul(6364136223846793005)
            .wrapping_add((std::process::id() as u64).wrapping_mul(1442695040888963407))
            | 1;
        let mut next_rand = |bound: u64| -> u64 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % bound.max(1)
        };
        for i in (1..n).rev() {
            let j = next_rand((i + 1) as u64) as usize;
            deck.swap(i, j);
        }
        if cur >= 0 {
            let c = cur as usize;
            if let Some(k) = deck.iter().position(|x| *x == c) {
                deck.remove(k);
                deck.push(c);
            }
        }
        self.state.shuffle_deck = deck.clone();
        deck
    }

    pub fn next_index(&mut self, delta: i32, from_end: bool) -> i32 {
        let n = self.state.view.len();
        if n == 0 {
            return -1;
        }
        let mut cur = self
            .state
            .playing
            .as_ref()
            .and_then(|p| self.state.view.iter().position(|s| s.path == p.path))
            .map(|x| x as i32)
            .unwrap_or(-1);
        if cur < 0 {
            cur = self.state.sel as i32;
        }
        let mode = self.state.play_mode.clone();
        if mode == "one" && from_end {
            return cur;
        }
        if mode == "shuffle" {
            if self.state.shuffle_deck.is_empty() {
                self.refill_shuffle_deck(cur);
            }
            if n == 1 {
                return 0;
            }
            for _ in 0..3 {
                let Some(pick) = self.state.shuffle_deck.pop() else {
                    break;
                };
                if pick as i32 != cur {
                    return pick as i32;
                }
            }
            return cur;
        }
        let next = cur + delta;
        if next < 0 {
            return (n - 1) as i32;
        }
        if next >= n as i32 {
            return 0;
        }
        next
    }

    pub fn play_next(&mut self, delta: i32, from_end: bool) {
        if self.state.view.is_empty() {
            return;
        }
        let i = self.next_index(delta, from_end);
        if i < 0 {
            self.say("这个列表里已经没歌可切了", 2000);
            self.state.dirty = true;
            return;
        }
        let Some(song) = self.state.view.get(i as usize).cloned() else {
            return;
        };
        self.start_song(song, 0.0, &LoadOpts::default(), !from_end);
    }

    // ---------------- 按键 ----------------
    pub fn seek_by(&mut self, delta: f64) {
        let Some(b) = &self.backend else { return };
        if b.file().is_none() {
            return;
        }
        let dur = b.duration();
        let cur = b.position();
        let target = if dur > 0.0 {
            (cur + delta).clamp(0.0, dur - 0.1)
        } else {
            (cur + delta).max(0.0)
        };
        b.seek(target);
        let msg = format!(
            "{} {}s",
            if delta > 0.0 { "快进" } else { "快退" },
            delta.abs()
        );
        self.say(&msg, 900);
    }

    pub fn change_speed(&mut self, dir: i32) {
        let Some(b) = self.backend.clone() else {
            self.say("当前后端不支持倍速（需要 mpv / mpv.net）", 2600);
            return;
        };
        let cur = b.speed();
        let cur = if cur == 0.0 { 1.0 } else { cur };
        let mut i = SPEEDS
            .iter()
            .position(|s| (*s - cur).abs() < 0.01)
            .unwrap_or_else(|| SPEEDS.iter().position(|s| *s == 1.0).unwrap_or(0))
            as i32;
        i = (i + dir).clamp(0, SPEEDS.len() as i32 - 1);
        let v = b.set_speed(SPEEDS[i as usize]);
        self.state.speed = v;
        let msg = if v == 1.0 {
            "恢复正常速度".to_string()
        } else {
            format!("倍速 {}x", v)
        };
        self.say(&msg, 1200);
    }

    pub fn handle_search_key(&mut self, buf: &str) {
        if buf == KEY_ENTER {
            self.state.input_mode = false;
            let f = if self.state.filter.is_empty() {
                "（无）".to_string()
            } else {
                self.state.filter.clone()
            };
            self.say(&format!("过滤：{}", f), 1200);
            self.state.dirty = true;
            return;
        }
        if buf == KEY_ESC {
            self.state.input_mode = false;
            self.state.filter.clear();
            self.apply_filter();
            self.state.dirty = true;
            return;
        }
        if buf == "\x7f" || buf == "\u{8}" {
            let mut v: Vec<char> = self.state.filter.chars().collect();
            v.pop();
            self.state.filter = v.into_iter().collect();
            self.apply_filter();
            self.state.dirty = true;
            return;
        }
        if buf.chars().count() == 1 && buf >= " " {
            self.state.filter.push_str(buf);
            self.apply_filter();
            self.state.dirty = true;
        }
    }

    /// 全局键；返回 true 表示已处理。q / Ctrl+C 会触发 quit（设置 exit_code）。
    pub fn handle_global_key(&mut self, buf: &str) -> bool {
        match buf {
            "q" | KEY_CTRL_C => {
                self.quit();
                true
            }
            " " => {
                if self.state.loading {
                    self.say("正在载入，请稍等…", 900);
                    self.state.dirty = true;
                    return true;
                }
                let has_file = self
                    .backend
                    .as_ref()
                    .map(|b| b.file().is_some())
                    .unwrap_or(false);
                if has_file {
                    if let Some(b) = &self.backend {
                        b.toggle();
                    }
                } else if let Some(song) = self.state.view.get(self.state.sel).cloned() {
                    self.start_song(song, 0.0, &LoadOpts::default(), true);
                }
                self.state.dirty = true;
                true
            }
            KEY_ESC => {
                if self.state.playlist_scope.is_some() {
                    self.exit_playlist_scope(true);
                    return true;
                }
                self.state.view_mode = if self.state.view_mode == "list" {
                    "lyrics".to_string()
                } else {
                    "list".to_string()
                };
                self.state.dirty = true;
                true
            }
            _ => false,
        }
    }

    pub fn handle_nav_key(&mut self, buf: &str) -> bool {
        let len = self.state.view.len();
        match buf {
            KEY_UP => {
                self.state.sel = self.state.sel.saturating_sub(1);
                self.state.dirty = true;
                true
            }
            KEY_DOWN => {
                if len > 0 {
                    self.state.sel = (self.state.sel + 1).min(len - 1);
                }
                self.state.dirty = true;
                true
            }
            KEY_RIGHT => {
                self.seek_by(5.0);
                true
            }
            KEY_LEFT => {
                self.seek_by(-5.0);
                true
            }
            KEY_PGUP => {
                self.state.sel = self.state.sel.saturating_sub(10);
                self.state.dirty = true;
                true
            }
            KEY_PGDN => {
                if len > 0 {
                    self.state.sel = (self.state.sel + 10).min(len - 1);
                }
                self.state.dirty = true;
                true
            }
            KEY_HOME => {
                self.state.sel = 0;
                self.state.dirty = true;
                true
            }
            KEY_END => {
                self.state.sel = len.saturating_sub(1);
                self.state.dirty = true;
                true
            }
            _ => false,
        }
    }

    pub fn handle_action_key(&mut self, buf: &str) {
        let len = self.state.view.len();
        match buf {
            "<" | "," => {
                self.change_speed(-1);
                self.save_play_state(false);
            }
            ">" | "." => {
                self.change_speed(1);
                self.save_play_state(false);
            }
            "[" => self.cycle_sidebar(-1),
            "]" => self.cycle_sidebar(1),
            "j" => {
                if len > 0 {
                    self.state.sel = (self.state.sel + 1).min(len - 1);
                }
                self.state.dirty = true;
            }
            "l" | "L" => {
                self.state.view_mode = if self.state.view_mode == "list" {
                    "lyrics".to_string()
                } else {
                    "list".to_string()
                };
                self.save_play_state(true);
                self.state.dirty = true;
            }
            "k" => {
                self.state.sel = self.state.sel.saturating_sub(1);
                self.state.dirty = true;
            }
            "n" => self.play_next(1, false),
            "p" => self.play_next(-1, false),
            "r" => self.switch_lib(),
            "m" => {
                self.cycle_play_mode(1);
            }
            "M" => {
                self.cycle_play_mode(-1);
            }
            "g" => {
                self.state.sel = 0;
                self.state.dirty = true;
            }
            "G" => {
                self.state.sel = len.saturating_sub(1);
                self.state.dirty = true;
            }
            "/" => {
                self.state.input_mode = true;
                self.state.dirty = true;
            }
            "+" | "=" => {
                if let Some(b) = &self.backend {
                    let vol = b.volume();
                    b.set_volume(vol + if vol >= 100.0 { 10.0 } else { 5.0 });
                    let v = b.volume();
                    self.say(&format!("音量 {}%", fmt_vol(v)), 900);
                    self.save_play_state(false);
                }
            }
            "-" | "_" => {
                if let Some(b) = &self.backend {
                    let vol = b.volume();
                    let nv = (vol - if vol > 100.0 { 10.0 } else { 5.0 }).max(0.0);
                    b.set_volume(nv);
                    let v = b.volume();
                    self.say(&format!("音量 {}%", fmt_vol(v)), 900);
                    self.save_play_state(false);
                }
            }
            "e" => {
                if self.backend.is_some() {
                    self.state.eq_panel = Some(0);
                    self.state.dirty = true;
                }
            }
            "\r" | "\n" => {
                if let Some(song) = self.state.view.get(self.state.sel).cloned() {
                    self.start_song(song, 0.0, &LoadOpts::default(), true);
                }
            }
            _ => {}
        }
    }

    pub fn handle_key(&mut self, buf: &str) {
        if self.state.input_mode {
            self.handle_search_key(buf);
            return;
        }
        if self.state.eq_panel.is_some() && buf != "q" && buf != KEY_CTRL_C {
            self.handle_eq_panel_key(buf);
            return;
        }
        if self.handle_global_key(buf) {
            return;
        }
        if self.handle_nav_key(buf) {
            return;
        }
        self.handle_action_key(buf);
    }

    // ---------------- 持久化 ----------------
    pub fn save_play_state(&mut self, force: bool) -> bool {
        let snap = self.backend.as_ref().map(|b| BackendSnapshot {
            volume: b.volume(),
            speed: b.speed(),
            file: b.file(),
            duration: b.duration(),
            position: b.position(),
        });
        let patch = config::play_state_record(
            &self.state.eq,
            &self.state.view_mode,
            self.state.playlist_scope.as_deref(),
            self.state.dir_filter.as_deref(),
            self.state.playing.as_ref(),
            snap.as_ref(),
        );
        self.cfg.save_play_state(&patch, force)
    }

    // ---------------- 主循环 ----------------
    pub fn tick(&mut self, cols: usize, rows: usize) {
        // 退出后（quit/cleanup 已离开备用屏）绝不能再渲染一帧：那会把进度条画回主屏，
        // 留在 shell 提示符上面（`q` 恰好落在 50ms tick 窗口时会触发）。
        if self.cleaned || self.exit_code.is_some() {
            return;
        }
        let now = now_ms();
        self.cols = cols;
        self.rows = rows;
        self.poll_events();
        self.poll_load();
        self.poll_remote();
        self.poll_lyrics();

        self.update_load_note(now);

        let playing = self
            .backend
            .as_ref()
            .map(|b| b.state() == "playing")
            .unwrap_or(false);
        let msg_alive = !self.state.message.is_empty() && now < self.state.message_at;
        if self.state.dirty
            || playing
            || self.state.loading
            || msg_alive
            || now.saturating_sub(self.last_idle_render) > 1000
        {
            if !self.state.dirty && !playing && !self.state.loading && !msg_alive {
                self.last_idle_render = now;
            }
            self.render_frame(now);
        }
        // 歌词索引还没建：等这一帧画完再建
        if !self.state.lyrics_ready && !self.lyrics_building && self.opts.dir.is_some() {
            self.lyrics_building = true;
            self.rebuild_lyrics_index();
            if let Some(s) = self.state.playing.clone() {
                self.load_lyrics_for(&s);
            }
            self.lyrics_building = false;
        }
        if now.saturating_sub(self.last_meta_kick) > 500 {
            self.last_meta_kick = now;
            self.kick_meta(rows);
        }
        // 文件监视：轮询代替 fs.watch（跨平台一致，也便于在测试里驱动）
        if self.opts.dir.is_some() && now.saturating_sub(self.last_fs_poll) >= 800 {
            self.last_fs_poll = now;
            let before = self.state.songs.len();
            if self.rescan(true) {
                let after = self.state.songs.len();
                if after != before {
                    self.say(&format!("库已更新：{} → {} 首", before, after), 2000);
                }
            }
        }
        if !self.lrc_dirs.is_empty() && now.saturating_sub(self.last_lrc_poll) >= 1200 {
            self.last_lrc_poll = now;
            let items = self.lyrics_cache.build_index(&self.lrc_dirs, false);
            let st = self.lyrics_cache.stats();
            let changed = st.parsed > 0;
            let n = items.len();
            if changed || n != self.state.lyrics_index.len() {
                self.state.lyrics_index = items;
                self.state.lyrics_ready = true;
                if let Some(s) = self.state.playing.clone() {
                    self.load_lyrics_for(&s);
                }
                self.say(&format!("歌词库已更新：{} 个", n), 1500);
            }
        }
        self.save_play_state(false);
    }

    pub fn render_frame(&mut self, now: u64) {
        if self.cleaned {
            return;
        }
        let frame = render::render_lines(
            &self.state,
            self.backend.as_deref(),
            &self.opts,
            self.cols,
            self.rows,
            now,
        );
        let mut out = std::io::stdout().lock();
        let full = self.full_redraw;
        let res = render::draw_frame(&mut out, &frame.lines, full, &mut self.last_frame);
        self.full_redraw = false;
        if res.is_err() {
            if !self.render_error_logged {
                self.render_error_logged = true;
                eprintln!("渲染出错: {:?}", res.err());
            }
        } else {
            self.render_error_logged = false;
        }
        if self.state.input_mode && frame.cursor_col > 0 {
            let _ = write!(
                out,
                "\x1b[{};{}H{}",
                self.rows,
                frame.cursor_col,
                U::SHOW_CURSOR
            );
            self.cursor_shown = true;
        } else if self.cursor_shown {
            let _ = write!(out, "{}", U::HIDE_CURSOR);
            self.cursor_shown = false;
        }
        let _ = out.flush();
        self.state.dirty = false;
    }

    /// 兼容 Node 测试里直接调 render/helpItems 的需求。
    pub fn render_help(&self, cols: usize) -> (String, usize) {
        render::render_help(&self.state, cols)
    }

    pub fn help_items(&self) -> Vec<(String, String)> {
        render::help_items(&self.state)
    }

    pub fn progress_bar(&self, pos: f64, dur: f64, w: usize) -> String {
        render::progress_bar(pos, dur, w, now_ms())
    }

    pub fn progress_line(&self, cols: usize) -> String {
        let (pos, dur) = match &self.backend {
            Some(b) => (b.position(), b.duration()),
            None => (0.0, 0.0),
        };
        render::progress_line(
            &self.state,
            self.backend.as_deref(),
            &self.opts,
            cols,
            pos,
            dur,
            now_ms(),
        )
    }

    pub fn current_lrc_index(&self, pos: f64) -> i32 {
        render::current_lrc_index(self.state.lrc.as_ref(), pos)
    }

    pub fn reset_frame(&mut self) {
        self.last_frame.clear();
        self.cursor_shown = false;
        self.state.dirty = true;
    }

    pub fn set_full_redraw(&mut self, v: bool) {
        self.full_redraw = v;
    }

    // ---------------- 退出 ----------------
    pub fn cleanup(&mut self) {
        if self.cleaned {
            return;
        }
        self.cleaned = true;
        if let Some(b) = &self.backend {
            b.dispose();
        }
        self.probe.flush_now();
        if self.tui_active {
            let _ = crossterm::terminal::disable_raw_mode();
            let mut out = std::io::stdout();
            let _ = write!(out, "{}{}", U::SHOW_CURSOR, U::LEAVE_ALT);
            let _ = out.flush();
        }
    }

    pub fn quit(&mut self) {
        self.save_play_state(true);
        self.cleanup();
        self.exit_code = Some(0);
    }

    /// 进入 TUI：接管终端、接键盘、主循环。
    pub fn start_tui(&mut self, rt_index: usize) {
        use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
        // Windows conhost（PowerShell 5.1）默认不解析 ANSI，先开 VT 处理模式。
        #[cfg(windows)]
        let _ = crossterm::ansi_support::supports_ansi();
        self.tui_active = true;
        {
            let mut out = std::io::stdout();
            let _ = write!(out, "{}{}{}", U::ENTER_ALT, U::HIDE_CURSOR, U::CLEAR);
            let _ = out.flush();
        }
        let _ = crossterm::terminal::enable_raw_mode();
        if let Some((c, r)) = crossterm::terminal::size()
            .ok()
            .map(|(c, r)| (c as usize, r as usize))
        {
            self.cols = c;
            self.rows = r;
        } else {
            self.cols = 100;
            self.rows = 30;
        }
        let song = self
            .state
            .view
            .get(rt_index)
            .or_else(|| self.state.view.first())
            .cloned();
        if let Some(song) = song {
            let lo = LoadOpts {
                paused: true,
                timeout_ms: 0,
            };
            self.start_song(song, self.opts.start, &lo, true);
        }
        self.state.dirty = true;
        let mut last_tick = std::time::Instant::now() - Duration::from_millis(60);
        loop {
            if self.exit_code.is_some() {
                break;
            }
            let timeout = Duration::from_millis(20);
            match event::poll(timeout) {
                Ok(true) => {
                    if let Ok(ev) = event::read() {
                        match ev {
                            Event::Key(k) => {
                                let pressed = k.kind == KeyEventKind::Press
                                    || matches!(k.kind, KeyEventKind::Repeat);
                                if pressed {
                                    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                                    let buf: Option<String> = match k.code {
                                        KeyCode::Char('c') if ctrl => Some(KEY_CTRL_C.to_string()),
                                        KeyCode::Char(c) => {
                                            if ctrl {
                                                None
                                            } else {
                                                Some(c.to_string())
                                            }
                                        }
                                        KeyCode::Enter => Some(KEY_ENTER.to_string()),
                                        KeyCode::Esc => Some(KEY_ESC.to_string()),
                                        KeyCode::Backspace => Some("\x7f".to_string()),
                                        KeyCode::Up => Some(KEY_UP.to_string()),
                                        KeyCode::Down => Some(KEY_DOWN.to_string()),
                                        KeyCode::Right => Some(KEY_RIGHT.to_string()),
                                        KeyCode::Left => Some(KEY_LEFT.to_string()),
                                        KeyCode::Home => Some(KEY_HOME.to_string()),
                                        KeyCode::End => Some(KEY_END.to_string()),
                                        KeyCode::PageUp => Some(KEY_PGUP.to_string()),
                                        KeyCode::PageDown => Some(KEY_PGDN.to_string()),
                                        _ => None,
                                    };
                                    if let Some(b) = buf {
                                        self.handle_key(&b);
                                    }
                                }
                            }
                            Event::Resize(c, r) => {
                                self.cols = c as usize;
                                self.rows = r as usize;
                                self.reset_frame();
                            }
                            _ => {}
                        }
                    }
                }
                Ok(false) => {}
                Err(_) => {
                    break;
                }
            }
            // 按键里可能已经 quit()（cleanup 已发过 LEAVE_ALT）：立刻退出循环，不能再去 tick 渲染。
            if self.exit_code.is_some() {
                break;
            }
            if last_tick.elapsed() >= Duration::from_millis(50) {
                last_tick = std::time::Instant::now();
                self.tick(self.cols, self.rows);
                if self.exit_code.is_some() {
                    break;
                }
            }
        }
    }
}

fn fmt_vol(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{}", v)
    }
}

// ---------------- 入口 ----------------
pub fn run_main(argv: &[String]) -> i32 {
    let opts = match parse_args(argv) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let mut cfg = ConfigStore::with_default_path();
    // 一次性参数
    if opts.show_config {
        let v = cfg.load_value();
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return 0;
    }
    if let Some(d) = opts.set_dir.clone() {
        let rd = paths::resolve(&d);
        let rds = rd.to_string_lossy().into_owned();
        let ok = std::fs::metadata(&rd).map(|m| m.is_dir()).unwrap_or(false);
        if !ok {
            eprintln!("不是有效目录: {}", rds);
            return 1;
        }
        let mut patch = Map::new();
        patch.insert("musicDir".into(), Value::String(rds.clone()));
        if !cfg.save(&patch) {
            return 1;
        }
        println!("默认音乐目录已设为：{}", rds);
        println!("以后直接运行 tp 就会用它。");
        return 0;
    }
    if let Some(u_in) = opts.set_remote.clone() {
        let Some(tok) = opts.remote_token.clone() else {
            eprintln!("用 --set-remote 时还要给 --remote-token <token>");
            return 1;
        };
        let u = u_in.clone();
        if !(u.starts_with("http://")
            || u.starts_with("https://")
            || u.to_lowercase().starts_with("http://")
            || u.to_lowercase().starts_with("https://"))
        {
            eprintln!("远程地址要以 http:// 或 https:// 开头: {}", u);
            return 1;
        }
        let mut patch = Map::new();
        patch.insert(
            "remoteBase".into(),
            Value::String(u.trim_end_matches('/').to_string()),
        );
        patch.insert("remoteToken".into(), Value::String(tok));
        if opts.remote_bitrate > 0.0 {
            patch.insert("remoteBitrate".into(), config::num(opts.remote_bitrate));
        }
        if !cfg.save(&patch) {
            return 1;
        }
        println!("远程库已设为：{}", u);
        if opts.remote_bitrate > 0.0 {
            println!("远程转码码率：{} kbps", opts.remote_bitrate);
        }
        println!("以后直接运行 tp，本地库和远程库都在；按 r 在两者之间切换。");
        return 0;
    }
    if opts.help {
        print_help();
        return 0;
    }
    let map = cfg.load();
    let mut app = App::new(opts, cfg);
    merge_config_into_opts(&mut app.opts, &mut app.state, &map);
    app.refresh_playlists();
    if app.opts.forget {
        let mut patch = Map::new();
        patch.insert("last".into(), Value::Null);
        if !app.cfg.save(&patch) {
            return 1;
        }
        println!("已忘掉上次播放进度（其它配置不变）");
        return 0;
    }
    // 目录：命令行 > 配置 > 在终端里问一句
    if app.opts.dir.is_none() && app.opts.remote.is_none() {
        if !std::io::stdin().is_terminal() {
            print_usage_short();
            return 1;
        }
        match ask_for_dir() {
            Some(d) => {
                app.opts.dir = Some(d.clone());
                let mut patch = Map::new();
                patch.insert("musicDir".into(), Value::String(d.clone()));
                if app.cfg.save(&patch) {
                    println!(
                        "已记住默认目录：{}（下次直接运行即可，改的话用 --set-dir）",
                        d
                    );
                }
            }
            None => {
                eprintln!("没有指定目录");
                return 1;
            }
        }
    }
    if let Some(dir) = app.opts.dir.clone() {
        match std::fs::metadata(&dir) {
            Err(_) => {
                eprintln!("目录不存在: {}", dir);
                return 1;
            }
            Ok(m) if !m.is_dir() => {
                eprintln!("不是目录: {}", dir);
                return 1;
            }
            _ => {}
        }
    }
    app.lrc_dirs = if let Some(d) = app.opts.dir.clone() {
        app.resolve_lyric_dirs(&d)
    } else {
        Vec::new()
    };
    // 元数据磁盘缓存：放在 config.json 旁边
    let cache_path = app
        .cfg
        .path
        .parent()
        .map(|p| p.join("meta-cache.json"))
        .unwrap_or_else(|| std::path::PathBuf::from("meta-cache.json"));
    app.probe.open_disk(&cache_path.to_string_lossy());
    // 唯一后端：mpv
    let Some(mpv_exe) = find_mpv(app.opts.mpv.as_deref()) else {
        eprintln!("没找到 mpv —— term-player 现在只支持 mpv 后端。");
        eprintln!("  Windows: winget install --id shinchiro.mpv");
        eprintln!("  Debian/Ubuntu: sudo apt install mpv");
        eprintln!("  Termux: pkg install mpv");
        eprintln!("  也可以把 mpv 放到 PATH，或用 --mpv <路径> 指定。");
        return 1;
    };
    let bopts = BackendOpts {
        exe: mpv_exe,
        volume: app.opts.volume,
        volume_max: app.opts.volume_max,
        ao: app.opts.ao.clone().unwrap_or_default(),
        eq: app.state.eq.clone(),
    };
    let backend = Arc::new(MpvBackend::new(bopts));
    app.state.backend_name = "mpv".to_string();
    app.backend = Some(backend);
    if app.state.speed != 0.0 && app.state.speed != 1.0 {
        if let Some(b) = &app.backend {
            b.set_speed(app.state.speed);
        }
    }
    if app.opts.dir.is_some() {
        if app.opts.rendertest || app.opts.selftest {
            app.rebuild_lyrics_index();
        } else {
            app.state.lyrics_ready = false;
        }
    }
    if app.opts.rendertest || app.opts.selftest {
        app.cfg.set_persist(false);
    }
    if app.opts.rendertest {
        crate::selftest::rendertest(&mut app);
        app.cleanup();
        return 0;
    }
    if app.opts.selftest {
        crate::selftest::selftest(&mut app);
        app.cleanup();
        return 0;
    }
    if !std::io::stdin().is_terminal() {
        eprintln!("需要在交互式终端里运行（或用 --selftest 做非交互自检）");
        eprintln!("请在 Windows Terminal / PowerShell 等交互式终端窗口里运行 tp");
        return 1;
    }
    app.rescan(false);
    if app.state.local_songs.is_empty() && !app.state.remote_songs.is_empty() {
        app.state.lib = "remote".to_string();
        app.state.songs = app.state.remote_songs.clone();
        app.rebuild_dirs();
        app.apply_filter();
    }
    // 上次在歌单里按 q 退出：重新打开时回到那张歌单，而不是掉回曲库（`Esc` 才是回曲库）。
    if let Some(name) = map.get("playlist").and_then(|v| v.as_str()) {
        app.restore_playlist_scope(name);
    }
    app.state.sel = 0;
    let last = map.get("last");
    let rt = config::resume_target(
        &app.state.view,
        last,
        if app.opts.start_set {
            Some(app.opts.start)
        } else {
            None
        },
    );
    app.state.sel = rt.index;
    if rt.found && rt.pos > 0.0 {
        if let Some(song) = app.state.view.get(rt.index) {
            app.state.resume = Some(Resume {
                path: song.path.clone(),
                position: rt.pos,
            });
        }
        let msg = format!("上次停在 {}，从这里接着放", U::fmt_time(rt.pos));
        app.say(&msg, 5000);
    }
    let rt_index = rt.index;
    if app.opts.remote.is_some() {
        app.load_remote_library(false);
    }
    app.start_tui(rt_index);
    app.cleanup();
    app.exit_code.unwrap_or(0)
}
