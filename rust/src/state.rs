//! 运行期状态与命令行选项：字段与 Node player.js 的 opts / state 对应。
//! 仅承载数据，逻辑在 app.rs（状态机）与 render.rs（只读渲染）里。

use crate::eq::EqState;
use crate::library::{DirCount, Song};
use crate::lyrics::{LrcLine, LyricItem};
use crate::playlists::Playlist;
use std::collections::HashMap;

/// 当前歌词：与 Node 的 state.lrc 同形（lines / meta / file / score）。
#[derive(Clone, Debug, Default)]
pub struct Lrc {
    pub lines: Vec<LrcLine>,
    pub meta: HashMap<String, String>,
    pub file: Option<String>,
    pub score: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Resume {
    pub path: String,
    pub position: f64,
}

/// 命令行参数（以及合并配置后的最终值）。字段名对应 Node parseArgs 的返回对象。
#[derive(Clone, Debug)]
pub struct Opts {
    pub dir: Option<String>,
    pub lyrics_dirs: Vec<String>,
    pub recursive: bool,
    pub volume: f64,
    pub volume_max: f64,
    pub start: f64,
    pub lyrics_lines: usize,
    pub eq: EqState,
    pub selftest: bool,
    pub rendertest: bool,
    pub play_mode: Option<String>,
    pub volume_set: bool,
    pub start_set: bool,
    pub eq_on_set: bool,
    pub eq_gains_set: bool,
    pub volume_max_set: bool,
    pub eq_preamp_set: bool,
    pub eq_bass_set: bool,
    pub eq_treble_set: bool,
    pub eq_limit_set: bool,
    pub mpv: Option<String>,
    pub ao: Option<String>,
    pub set_dir: Option<String>,
    pub set_remote: Option<String>,
    pub remote: Option<String>,
    pub remote_token: Option<String>,
    pub remote_bitrate: f64,
    pub remote_mp3: bool,
    pub show_config: bool,
    pub forget: bool,
    pub help: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            dir: None,
            lyrics_dirs: Vec::new(),
            recursive: true,
            volume: 80.0,
            volume_max: 200.0,
            start: 0.0,
            lyrics_lines: 0,
            eq: EqState::default(),
            selftest: false,
            rendertest: false,
            play_mode: None,
            volume_set: false,
            start_set: false,
            eq_on_set: false,
            eq_gains_set: false,
            volume_max_set: false,
            eq_preamp_set: false,
            eq_bass_set: false,
            eq_treble_set: false,
            eq_limit_set: false,
            mpv: None,
            ao: None,
            set_dir: None,
            set_remote: None,
            remote: None,
            remote_token: None,
            remote_bitrate: 0.0,
            remote_mp3: true,
            show_config: false,
            forget: false,
            help: false,
        }
    }
}

/// 渲染一帧所需的播放快照：由 `App::playback_view()` 从后端读一次，渲染层只依赖这份纯数据，
/// 不依赖 mpv 的具体实现（旧版 render 直接拿 `&MpvBackend`，实际只读这五个值）。
#[derive(Clone, Debug)]
pub struct PlaybackView {
    /// "playing" / "paused" / "stopped"（对应 mpv 的 playback state）
    pub state: String,
    pub speed: f64,
    pub volume: f64,
    pub pos: f64,
    pub dur: f64,
}

impl Default for PlaybackView {
    fn default() -> Self {
        Self {
            state: "stopped".to_string(),
            speed: 1.0,
            volume: 0.0,
            pos: 0.0,
            dur: 0.0,
        }
    }
}

/// 整个播放器的界面状态（对应 Node player.js 的 state）。
#[derive(Clone, Debug)]
pub struct State {
    pub songs: Vec<Song>,
    pub local_songs: Vec<Song>,
    pub remote_songs: Vec<Song>,
    /// "local" | "remote"
    pub lib: String,
    pub view: Vec<Song>,
    pub sel: usize,
    pub playing: Option<Song>,
    pub lyrics_index: Vec<LyricItem>,
    pub lyrics_ready: bool,
    pub lrc: Option<Lrc>,
    pub filter: String,
    pub dir_filter: Option<String>,
    pub dirs: Vec<DirCount>,
    pub input_mode: bool,
    /// 均衡器面板打开时的选中项；None = 关闭
    pub eq_panel: Option<usize>,
    pub eq: EqState,
    pub view_mode: String,
    pub backend_name: String,
    pub speed: f64,
    pub play_mode: String,
    pub shuffle_deck: Vec<usize>,
    pub resume: Option<Resume>,
    pub message: String,
    pub message_at: u64,
    pub scanning: bool,
    pub loading: bool,
    pub dirty: bool,
    pub remote_loading: bool,
    // ---- 歌单（外部维护的 .m3u8 文件，位于 <配置目录>/playlists/；程序只读）----
    /// 扫描到的歌单（按名字排序）；左栏下半部分与按键提示都看它
    pub playlists: Vec<Playlist>,
    /// 正在查看的歌单名（`view` 来自该歌单而非曲库）；None = 曲库作用域
    pub playlist_scope: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            songs: Vec::new(),
            local_songs: Vec::new(),
            remote_songs: Vec::new(),
            lib: "local".to_string(),
            view: Vec::new(),
            sel: 0,
            playing: None,
            lyrics_index: Vec::new(),
            lyrics_ready: true,
            lrc: None,
            filter: String::new(),
            dir_filter: None,
            dirs: Vec::new(),
            input_mode: false,
            eq_panel: None,
            eq: EqState::default(),
            view_mode: "lyrics".to_string(),
            backend_name: String::new(),
            speed: 1.0,
            play_mode: "all".to_string(),
            shuffle_deck: Vec::new(),
            resume: None,
            message: String::new(),
            message_at: 0,
            scanning: false,
            loading: false,
            dirty: true,
            remote_loading: false,
            playlists: Vec::new(),
            playlist_scope: None,
        }
    }
}
