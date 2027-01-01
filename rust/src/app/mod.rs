//! 应用运行时状态机：对应 Node `player.js` 的库/歌词/播放/按键/主循环（`App` 与 `State`）。
//! 命令行解析、配置合并与启动入口在 cli.rs；界面渲染在 render.rs（只读 state + PlaybackView 快照）；自检在 selftest.rs。

use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::backend::{BackendEvent, LoadOpts, MpvBackend};
use crate::config::{self, BackendSnapshot, ConfigStore};
use crate::eq::{self, EqKind};
use crate::format::song_artist;
use crate::library::{self, Song};
use crate::lyrics::{self, LyricsCache};
use crate::paths;
use crate::playlists::{self, EntryKind};
use crate::probe::ProbeStore;
use crate::remote;
use crate::render;
use crate::state::{Lrc, Opts, PlaybackView, State};
use crate::toolsearch;
use crate::ui as U;

mod catalog; // 歌单/曲库/远程库/元数据/歌词，见 app/catalog.rs
mod keys; // 键盘输入分发（搜索/全局/导航/动作键），见 app/keys.rs
mod playback; // 播放控制/切歌/播放模式/seek/倍速，见 app/playback.rs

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
        let ffprobe = toolsearch::find_tool("ffprobe");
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
        let playback = self.playback_view();
        let frame = render::render_lines(
            &self.state,
            playback.as_ref(),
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
        let playback = self.playback_view();
        let (pos, dur) = match &playback {
            Some(p) => (p.pos, p.dur),
            None => (0.0, 0.0),
        };
        render::progress_line(
            &self.state,
            playback.as_ref(),
            &self.opts,
            cols,
            pos,
            dur,
            now_ms(),
        )
    }

    /// 把当前后端读成一份渲染用快照：渲染层只拿这份纯数据，不再接触 `MpvBackend`。
    pub fn playback_view(&self) -> Option<PlaybackView> {
        let b = self.backend.as_deref()?;
        Some(PlaybackView {
            state: b.state(),
            speed: b.speed(),
            volume: b.volume(),
            pos: b.position(),
            dur: b.duration(),
        })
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
