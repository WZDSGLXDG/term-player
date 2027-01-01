//! 应用运行时状态机 `App`：这里只放 `App` 字段、构造、通用小工具与持久化；
//! 具体职责拆在子模块——`catalog`（左栏循环/曲库/远程/元数据/歌词）、`playlist_scope`（只读 .m3u8 歌单作用域）、
//! `playback`（载入/切歌/模式/seek/倍速）、`keys`（按键分发）、`eq_panel`（均衡器面板）、`tui`（主循环/渲染输出/退出）。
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
mod eq_panel; // 均衡器面板的状态推进与按键（e 打开 / ↑↓ 选项 / ←→ ±1dB / 空格 开关），见 app/eq_panel.rs
mod keys; // 键盘输入分发（搜索/全局/导航/动作键），见 app/keys.rs
mod playback; // 播放控制/切歌/播放模式/seek/倍速，见 app/playback.rs
mod playlist_scope; // 歌单作用域（外部只读 .m3u8）：重读/解析/进入/退出/恢复，见 app/playlist_scope.rs
mod tui; // 主循环 tick / 渲染输出 / 进度查询 / 终端清理退出 / start_tui，见 app/tui.rs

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
}

fn fmt_vol(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{}", v)
    }
}
