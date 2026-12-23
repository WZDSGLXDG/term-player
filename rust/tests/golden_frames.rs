//! Golden 帧回归：27 帧快照是重写期间用旧 Node 渲染器（lib/render.js）在合成状态上
//! 冻结下来的基线（原生成脚本 gen-golden.js 已随 2026-12-23 的 Node 版清理一并移除，
//! 需要时可在 git 历史 / `main` 分支找旧实现），这里逐行比对 Rust 版的 render_lines。
//! 时间冻结在 0（进度条脉冲相位 + 消息过期判断），所以不需要归一化任何字符。

use std::fs;
use std::path::PathBuf;

use tp::backend::{BackendOpts, MpvBackend};
use tp::eq::EqState;
use tp::library::{DirCount, Meta, Song};
use tp::lyrics::LrcLine;
use tp::render;
use tp::state::{Lrc, Opts, State};
use tp::ui;

fn nest_dir() -> String {
    ["中V", "眠"].join(std::path::MAIN_SEPARATOR_STR)
}

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
}

fn mk_meta(extra: &str, title: &str, artist: &str, album: &str, duration: f64) -> Meta {
    // extra: "flac" | "mp3" | "vorbis"
    let (codec, bitrate, sample_rate) = match extra {
        "mp3" => ("mp3", 320000.0, 44100.0),
        "vorbis" => ("vorbis", 160000.0, 44100.0),
        _ => ("flac", 990000.0, 44100.0),
    };
    Meta {
        ok: true,
        codec: codec.into(),
        sample_rate,
        channels: 2.0,
        bitrate,
        duration,
        title: title.into(),
        artist: artist.into(),
        album: album.into(),
        ..Default::default()
    }
}

fn mk_song(
    rel_dir: &str,
    base: &str,
    extra: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration: f64,
) -> Song {
    let name = format!("{}.flac", base);
    let rel_path = if rel_dir.is_empty() {
        name.clone()
    } else {
        format!("{}{}{}", rel_dir, std::path::MAIN_SEPARATOR, name)
    };
    let path = format!("X:/m/{}/{}", rel_dir.replace('\\', "/"), name);
    Song {
        path,
        base: base.into(),
        name,
        ext: ".flac".into(),
        rel_dir: rel_dir.into(),
        rel_path,
        size: 12345678,
        mtime: 1700000000.0,
        meta: Some(mk_meta(extra, title, artist, album, duration)),
        ..Default::default()
    }
}

fn base_songs() -> Vec<Song> {
    let nest = nest_dir();
    let nest = nest.as_str();
    vec![
        mk_song(nest, "第一首", "flac", "第一首", "歌手", "专辑", 200.0),
        mk_song(
            nest,
            "第二首歌曲名字比较长",
            "mp3",
            "第二首歌曲名字比较长",
            "另一个人",
            "专辑二",
            185.5,
        ),
        mk_song("中V", "第三首", "flac", "第三首", "某某", "合辑", 240.0),
        mk_song("日V", "第四首", "vorbis", "第四首", "歌手", "专辑", 150.0),
    ]
}

const LYRIC_TEXTS: [&str; 12] = [
    "第一句歌词 Gracefully sneaking up on me",
    "第二句歌词 他们偷偷向我靠近",
    "第三句 They just want to tear my feathers",
    "第四句 想要折断我的羽翼",
    "第五句 The golden light of the setting sun",
    "第六句 在夕阳金色的余晖下",
    "第七句 Let me be a hypocrite again",
    "第八句 我再次成为了一个伪君子",
    "第九句 I will be gone before long",
    "第十句 不久以后 我就要离开",
    "第十一句 I know I am wrong",
    "第十二句 我知道我已铸成大错",
];

fn mk_lrc() -> Lrc {
    Lrc {
        lines: LYRIC_TEXTS
            .iter()
            .enumerate()
            .map(|(i, text)| LrcLine {
                t: i as f64 * 10.0 + 1.0,
                text: text.to_string(),
            })
            .collect(),
        meta: Default::default(),
        file: Some("X:/m/中V/眠/第一首.lrc".into()),
        score: 100,
    }
}

fn base_state() -> State {
    let songs = base_songs();
    let nest = nest_dir();
    State {
        songs: songs.clone(),
        local_songs: songs.clone(),
        view: songs.clone(),
        lib: "local".into(),
        sel: 1,
        playing: Some(songs[0].clone()),
        lyrics_ready: true,
        lrc: Some(mk_lrc()),
        dirs: vec![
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
        ],
        view_mode: "lyrics".into(),
        backend_name: "mpv".into(),
        speed: 1.0,
        play_mode: "all".into(),
        message: String::new(),
        message_at: 0,
        ..Default::default()
    }
}

fn remote_song(base: &str, rel_dir: &str, size: u64) -> Song {
    Song {
        path: format!("X:/m/{}/{}.mp3", rel_dir, base),
        base: base.into(),
        name: format!("{}.mp3", base),
        ext: ".mp3".into(),
        rel_dir: rel_dir.into(),
        rel_path: format!("{}.mp3", base),
        size,
        mtime: 1700000000.0,
        meta: None,
        url: Some("https://x/media?path=a&mp3=1&t=tok".into()),
        ..Default::default()
    }
}

fn apply_eq(s: &mut State, gains: [i32; 10], preamp: i32, bass: i32, treble: i32, limit: bool) {
    s.eq = EqState {
        on: true,
        gains,
        preamp,
        bass,
        treble,
        limit,
    };
}

fn make_state(name: &str) -> State {
    let mut s = base_state();
    match name {
        "lyrics" | "list" => {}
        "lyrics-nolrc" => s.lrc = None,
        "lyrics-loading" => {
            s.lrc = None;
            s.lyrics_ready = false;
        }
        "lyrics-remote" => {
            let r = remote_song("远方的歌", "", 3456789);
            s.lib = "remote".into();
            s.remote_songs = vec![r.clone()];
            s.songs = s.remote_songs.clone();
            s.view = s.remote_songs.clone();
            s.sel = 0;
            s.playing = Some(r);
            s.lrc = None;
        }
        "list-filtered" => {
            let nest = nest_dir();
            s.dir_filter = Some(nest);
            s.view = s.songs[0..2].to_vec();
            s.sel = 1;
        }
        "list-search" => {
            s.input_mode = true;
            s.filter = "第二".into();
            s.view = s.songs[1..2].to_vec();
            s.sel = 0;
        }
        "list-scanning" => {
            s.scanning = true;
            s.message = "已切回本地库（4 首）".into();
            s.message_at = 5000;
        }
        "list-nolrc" => s.lrc = None,
        "list-loading" => {
            s.lrc = None;
            s.lyrics_ready = false;
        }
        "list-shuffle" => s.play_mode = "shuffle".into(),
        "list-one" => s.play_mode = "one".into(),
        "eq-top" => {
            s.eq_panel = Some(0);
            apply_eq(&mut s, [3, -2, 0, 4, -1, 2, 0, -3, 1, 5], -2, 3, -1, true);
        }
        "eq-mid" => {
            s.eq_panel = Some(5);
            apply_eq(&mut s, [3, -2, 0, 4, -1, 2, 0, -3, 1, 5], -2, 3, -1, true);
        }
        "eq-scroll" => {
            s.eq_panel = Some(13);
            apply_eq(&mut s, [12, -12, 0, 4, -1, 2, 0, -3, 1, 5], 0, 3, -1, false);
        }
        "eq-off" => s.eq_panel = Some(2),
        "remote-list" => {
            let r1 = remote_song("远方的歌", "", 3456789);
            let r2 = remote_song("另一首远程", "子目录", 12345678);
            s.lib = "remote".into();
            s.remote_songs = vec![r1.clone(), r2];
            s.songs = s.remote_songs.clone();
            s.view = s.remote_songs.clone();
            s.sel = 1;
            s.playing = Some(r1);
            s.lrc = None;
            s.dirs = vec![DirCount {
                name: "子目录".into(),
                count: 1,
            }];
        }
        "remote-nolrc" => {
            let r1 = remote_song("远方的歌", "", 3456789);
            s.lib = "remote".into();
            s.remote_songs = vec![r1.clone()];
            s.songs = s.remote_songs.clone();
            s.view = s.remote_songs.clone();
            s.sel = 0;
            s.playing = Some(r1);
            s.lrc = None;
        }
        other => panic!("unknown golden scenario: {}", other),
    }
    // view_mode：列表类场景除了 remote-nolrc 之外都用 list
    if name != "lyrics" && !name.starts_with("lyrics") && name != "remote-nolrc" {
        s.view_mode = "list".into();
    }
    s
}

fn mk_backend(state: &State) -> MpvBackend {
    let b = MpvBackend::new(BackendOpts {
        exe: "mpv".into(),
        volume: 80.0,
        volume_max: 200.0,
        ao: String::new(),
        eq: state.eq.clone(),
    });
    let path = state
        .playing
        .as_ref()
        .map(|s| s.path.as_str())
        .unwrap_or("");
    b.debug_set(path, 200.0, "playing", 12.3);
    b
}

/// 换行符之外，golden 文本里的目录分隔符也按平台归一化（Windows golden 用 `\`）。
fn norm_line(s: &str) -> String {
    s.replace('\\', "/")
}

#[test]
fn golden_frames_match_node() {
    let dir = golden_dir();
    let mut files: Vec<String> = fs::read_dir(&dir)
        .expect("golden dir missing")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|f| f.ends_with(".txt"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no golden frames found in {:?}", dir);

    let mut problems: Vec<String> = Vec::new();
    let mut checked = 0usize;
    for file in &files {
        let stem = file.trim_end_matches(".txt");
        let (scenario, dims) = stem.rsplit_once("__").expect("name__WxH.txt");
        let (cw, ch) = dims.split_once('x').expect("WxH");
        let cols: usize = cw.parse().unwrap();
        let rows: usize = ch.parse().unwrap();

        let state = make_state(scenario);
        let opts = Opts {
            dir: Some("X:/m".into()),
            ..Opts::default()
        };
        let backend = mk_backend(&state);
        let frame = render::render_lines(&state, Some(&backend), &opts, cols, rows, 0);
        let got: Vec<String> = frame
            .lines
            .iter()
            .map(|l| norm_line(&ui::strip_ansi(l)))
            .collect();
        let want_text = fs::read_to_string(dir.join(file)).unwrap();
        let want: Vec<String> = want_text.split('\n').map(norm_line).collect();

        checked += 1;
        if got != want {
            let mut detail = String::new();
            let n = got.len().max(want.len());
            let mut bad = 0;
            for i in 0..n {
                let g = got.get(i).map(|s| s.as_str()).unwrap_or("<missing>");
                let w = want.get(i).map(|s| s.as_str()).unwrap_or("<missing>");
                if g != w {
                    bad += 1;
                    if detail.len() < 1400 {
                        detail.push_str(&format!(
                            "\n  line {}:\n    node: {:?}\n    rust: {:?}",
                            i, w, g
                        ));
                    }
                }
            }
            problems.push(format!("{}: {} line(s) differ{}", file, bad, detail));
        }
    }

    assert!(
        problems.is_empty(),
        "{} of {} golden frames differ from Node:\n{}",
        problems.len(),
        checked,
        problems.join("\n")
    );
}
