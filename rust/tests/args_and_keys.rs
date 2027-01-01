//! 参数解析与按键序列解析（对应 Node `test/run-tests.js` 的
//! 「参数解析」「按键序列解析」两个区块）+ 载入并发守卫。

use tp::app::{split_keys, App};
use tp::cli::parse_args;
use tp::config::ConfigStore;
use tp::library::{Meta, Song};
use tp::state::Opts;

fn args(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// ---------------- 参数解析 ----------------

#[test]
fn parse_dir_lyrics_and_basic_flags() {
    let o = parse_args(&args(&[
        "--lyrics",
        "D:\\lrc1",
        "-l",
        "",
        "-l",
        "D:\\lrc2",
        "--no-recursive",
        "--volume",
        "55",
        "--start",
        "12.5",
        "D:\\Music",
    ]))
    .unwrap();
    assert_eq!(o.dir.as_deref(), Some("D:\\Music"));
    assert_eq!(
        o.lyrics_dirs,
        vec!["D:\\lrc1".to_string(), "D:\\lrc2".to_string()]
    );
    assert!(!o.recursive);
    assert_eq!(o.volume, 55.0);
    assert!(o.volume_set);
    assert_eq!(o.start, 12.5);
    assert!(o.start_set);
    assert!(!o.show_config && !o.help);
}

#[test]
fn parse_defaults_match_node() {
    let o = parse_args(&[]).unwrap();
    assert_eq!(o.dir, None);
    assert!(o.recursive);
    assert_eq!(o.volume, 80.0);
    assert_eq!(o.volume_max, 200.0);
    assert_eq!(o.start, 0.0);
    assert!(!o.volume_set && !o.start_set);
    assert!(!o.eq.on);
    assert_eq!(o.eq.gains, [0; 10]);
    assert_eq!(o.play_mode, None);
    assert_eq!(o.remote_bitrate, 0.0);
    assert!(o.remote_mp3);
    assert!(!o.selftest && !o.rendertest);
}

#[test]
fn parse_clamps_volume_and_start() {
    let o = parse_args(&args(&["--volume", "999", "--volume-max", "50"])).unwrap();
    assert_eq!(o.volume, 600.0);
    assert_eq!(o.volume_max, 100.0);
    let o = parse_args(&args(&["-v", "-3"])).unwrap();
    assert_eq!(o.volume, 0.0);
    let o = parse_args(&args(&["--volume-max", "9999"])).unwrap();
    assert_eq!(o.volume_max, 600.0);
    // 负的 start 被忽略，start_set 保持 false
    let o = parse_args(&args(&["--start", "-1"])).unwrap();
    assert_eq!(o.start, 0.0);
    assert!(!o.start_set);
    // parseInt 风格：取数字前缀
    let o = parse_args(&args(&["--volume", "55abc"])).unwrap();
    assert_eq!(o.volume, 55.0);
}

#[test]
fn parse_modes_and_remote_flags() {
    let o = parse_args(&args(&["--mode", "Shuffle", "--lyrics-lines", "7"])).unwrap();
    assert_eq!(o.play_mode.as_deref(), Some("shuffle"));
    assert_eq!(o.lyrics_lines, 7);
    let o = parse_args(&args(&["-m", "One"])).unwrap();
    assert_eq!(o.play_mode.as_deref(), Some("one"));
    let o = parse_args(&args(&["--lyrics-lines", "-3"])).unwrap();
    assert_eq!(o.lyrics_lines, 0);

    let o = parse_args(&args(&[
        "--remote",
        "https://a.example:8443/",
        "--remote-token",
        "tok",
        "--remote-bitrate",
        "128",
        "--no-remote-mp3",
    ]))
    .unwrap();
    assert_eq!(o.remote.as_deref(), Some("https://a.example:8443/"));
    assert_eq!(o.remote_token.as_deref(), Some("tok"));
    assert_eq!(o.remote_bitrate, 128.0);
    assert!(!o.remote_mp3);

    let o = parse_args(&args(&[
        "--set-dir",
        "D:\\M",
        "--set-remote",
        "https://x",
        "--remote-token",
        "t",
        "--forget",
        "--show-config",
        "--help",
    ]))
    .unwrap();
    assert_eq!(o.set_dir.as_deref(), Some("D:\\M"));
    assert_eq!(o.set_remote.as_deref(), Some("https://x"));
    assert!(o.forget && o.show_config && o.help);
}

#[test]
fn parse_eq_options() {
    let o = parse_args(&args(&[
        "--eq",
        "ON",
        "--eq-gains",
        "3, 20, -20, bad, 0.5",
        "--eq-preamp",
        "20",
        "--eq-bass",
        "-13",
        "--eq-treble",
        "7",
        "--eq-limit",
    ]))
    .unwrap();
    assert!(o.eq.on && o.eq_on_set);
    assert_eq!(o.eq.gains[0], 3);
    assert_eq!(o.eq.gains[1], 12);
    assert_eq!(o.eq.gains[2], -12);
    assert_eq!(o.eq.gains[3], 0);
    assert_eq!(o.eq.gains[4], 1); // Math.round(0.5) = 1
    assert_eq!(o.eq.gains[5..], [0, 0, 0, 0, 0]);
    assert_eq!(o.eq.preamp, 12);
    assert_eq!(o.eq.bass, -12);
    assert_eq!(o.eq.treble, 7);
    assert!(o.eq.limit && o.eq_limit_set);

    let o = parse_args(&args(&["--eq", "off", "--no-eq-limit"])).unwrap();
    assert!(!o.eq.on && o.eq_on_set);
    assert!(!o.eq.limit && o.eq_limit_set);
    assert_eq!(o.eq.gains, [0; 10]);
}

#[test]
fn parse_backend_accepts_only_mpv() {
    assert!(parse_args(&args(&["--backend", "mpv"])).is_ok());
    let e = parse_args(&args(&["--backend", "ffplay"])).unwrap_err();
    assert_eq!(e, "只支持 mpv 后端（ffplay 已移除）");
}

// ---------------- 按键序列解析 ----------------

#[test]
fn split_keys_plain_chars_and_arrows() {
    assert_eq!(split_keys("ab"), vec!["a", "b"]);
    assert_eq!(split_keys("\x1b[A"), vec!["\x1b[A"]);
    assert_eq!(split_keys("\x1b[B"), vec!["\x1b[B"]);
    assert_eq!(split_keys("\x1b[C"), vec!["\x1b[C"]);
    assert_eq!(split_keys("\x1b[D"), vec!["\x1b[D"]);
    assert_eq!(split_keys("a\x1b[Ab"), vec!["a", "\x1b[A", "b"]);
}

#[test]
fn split_keys_paging_home_end() {
    for seq in ["\x1b[5~", "\x1b[6~", "\x1b[H", "\x1b[F"] {
        assert_eq!(split_keys(seq), vec![seq], "seq {:?}", seq);
    }
    assert_eq!(split_keys(" \x1b[6~q"), vec![" ", "\x1b[6~", "q"]);
    // 1~/4~ 不是 Node KEY 表里的序列（Node 只认 H/F），按未知 CSI 吞掉
    assert_eq!(split_keys(" \x1b[1~"), vec![" "]);
    assert_eq!(split_keys(" \x1b[4~"), vec![" "]);
}

#[test]
fn split_keys_swallows_unknown_csi_and_keeps_lone_esc() {
    // Ctrl+方向键之类：未知 CSI 整体吞掉，不产生 Esc 误触
    assert!(split_keys("\x1b[1;5C").is_empty());
    assert!(split_keys("\x1b[1;5D").is_empty());
    assert!(split_keys("\x1b[?1049h").is_empty());
    // 末尾截断的 CSI 也整体吞掉
    assert!(split_keys("\x1b[1;").is_empty());
    assert!(split_keys("\x1b[").is_empty());
    // 单独的 Esc：保留 Esc，后续字符照常处理
    assert_eq!(split_keys("\x1b"), vec!["\x1b"]);
    assert_eq!(split_keys("\x1bq"), vec!["\x1b", "q"]);
    assert_eq!(split_keys("\x1bO"), vec!["\x1b", "O"]);
}

// ---------------- 载入并发守卫与超时 ----------------

fn song(path: &str, rel_dir: &str) -> Song {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.rsplit_once('.').map(|(a, _)| a).unwrap_or(file);
    Song {
        path: path.to_string(),
        base: stem.to_string(),
        name: file.to_string(),
        ext: ".mp3".to_string(),
        rel_dir: rel_dir.to_string(),
        rel_path: if rel_dir.is_empty() {
            file.to_string()
        } else {
            format!("{}/{}", rel_dir, file)
        },
        size: 1,
        mtime: 1.0,
        ..Default::default()
    }
}

fn tmp(tag: &str) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    p.push(format!(
        "tp-rs-args-{}-{}-{}",
        tag,
        std::process::id(),
        nanos
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn app_with(tag: &str, songs: Vec<Song>) -> App {
    let dir = tmp(tag);
    let cfg = ConfigStore::new(dir.join("config.json"));
    let mut app = App::new(Opts::default(), cfg);
    app.cfg.set_persist(false);
    app.state.songs = songs.clone();
    app.state.local_songs = songs;
    app.state.view = app.state.songs.clone();
    app.rebuild_dirs();
    app.state.sel = 0;
    app
}

#[test]
fn stale_load_result_is_ignored() {
    let mut app = app_with("stale", vec![]);
    app.load_seq = 2;
    app.state.loading = true;
    // 慢的旧载入（gen=1）迟到：不复位 loading，也不报错
    app.apply_load_result(1, Err("慢的旧载入失败".to_string()));
    assert!(app.state.loading);
    assert!(app.state.message.is_empty());
    // 最新一次（gen=2）失败：loading 复位并报错
    app.apply_load_result(2, Err("新载入失败".to_string()));
    assert!(!app.state.loading);
    assert!(app.state.message.contains("播放失败：新载入失败"));
    // 最新一次成功：loading 复位、无报错
    app.load_seq = 3;
    app.state.loading = true;
    app.state.message.clear();
    app.apply_load_result(3, Ok(()));
    assert!(!app.state.loading);
    assert!(app.state.message.is_empty());
    // 旧的成功结果也不能清掉新一次载入中的 loading
    app.load_seq = 4;
    app.state.loading = true;
    app.apply_load_result(3, Ok(()));
    assert!(app.state.loading);
}

#[test]
fn load_timeout_remote_30s_local_4s() {
    let local = song("C:/x/本地歌.mp3", "");
    let remote = Song {
        path: "remote:/中V/歌.flac".to_string(),
        url: Some("https://star.example:8443/media?path=a.flac&mp3=1&br=96&t=tok".to_string()),
        meta: Some(Meta {
            ok: true,
            duration: 10.0,
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(App::load_timeout_ms(&local), 4000);
    assert_eq!(App::load_timeout_ms(&remote), 30000);
}
