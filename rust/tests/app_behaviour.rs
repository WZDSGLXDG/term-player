//! 应用层行为测试：按键分发、搜索过滤、分类切换、播放模式、音量/均衡器面板、
//! 库扫描与增量复用、进度持久化。
//!
//! 这些是 Node 版 `test/run-tests.js` 里「按键行为 / 搜索过滤 / 分类切换 / 播放模式 /
//! 记忆播放进度」等区块的 Rust 对应；渲染层另有 `tests/golden_frames.rs` 逐帧对齐。

use std::path::PathBuf;
use std::sync::Arc;

use tp::app::{self, App};
use tp::backend::{BackendOpts, LoadOpts, MpvBackend};
use tp::config::ConfigStore;
use tp::library::{Meta, Song};
use tp::state::Opts;

fn tmp(tag: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    p.push(format!(
        "tp-rs-behaviour-{}-{}-{}",
        tag,
        std::process::id(),
        nanos
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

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

fn meta(json: &str) -> Meta {
    serde_json::from_str(json).unwrap()
}

fn dir_parts(parts: &[&str]) -> String {
    parts.join(std::path::MAIN_SEPARATOR_STR)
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

fn send(app: &mut App, s: &str) {
    for k in app::split_keys(s) {
        app.handle_key(&k);
    }
}

fn with_backend(app: &mut App, volume: f64, volume_max: f64) {
    let b = MpvBackend::new(BackendOpts {
        volume,
        volume_max,
        ..Default::default()
    });
    app.backend = Some(Arc::new(b));
}

#[test]
fn concurrent_loads_slow_one_loses_like_node() {
    // 对应 Node「切歌并发」：慢的旧载入（40ms）晚于新的快载入（5ms）回来，
    // 不能让旧结果把 playing/后端 file 改回去，也不能把新载入的 loading 复位。
    let mk = |path: &str, name: &str| {
        let mut s = song(path, "");
        s.meta = Some(Meta {
            ok: true,
            duration: 200.0,
            ..Default::default()
        });
        s.name = name.to_string();
        s
    };
    let slow = mk("/m/慢歌.mp3", "慢歌.mp3");
    let fast = mk("/m/快歌.mp3", "快歌.mp3");
    let mut app = app_with("concurrent", vec![slow.clone(), fast.clone()]);
    with_backend(&mut app, 80.0, 200.0);
    let be = app.backend.clone().unwrap();
    // 两个载入线程谁先被调度不确定：用一条 channel 保证「慢的先进入 load、快的后进入」，
    // 与 Node 单线程桩的调用顺序一致（慢的先把 file 设成慢歌，快的再设成快歌）。
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let rx = Arc::new(std::sync::Mutex::new(rx));
    let stub = Arc::new(
        move |src: &str, dur: f64, _start: f64, _lo: &LoadOpts| -> Result<(), String> {
            // 模拟慢/快后端的 load：进入就改后端当前文件，然后按歌名延迟返回
            if src.contains("慢歌") {
                be.debug_set(src, dur, "playing", 0.0);
                let _ = tx.send(());
                std::thread::sleep(std::time::Duration::from_millis(40));
            } else {
                let _ = rx
                    .lock()
                    .unwrap()
                    .recv_timeout(std::time::Duration::from_millis(500));
                be.debug_set(src, dur, "playing", 0.0);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Ok(())
        },
    );
    app.load_stub = Some(stub);

    app.play_song(slow.clone(), 0.0, &LoadOpts::default(), true);
    assert!(app.state.loading, "第一次载入在途时 loading 应为 true");
    app.play_song(fast.clone(), 0.0, &LoadOpts::default(), false);
    assert!(app.state.loading, "两次载入都在途时 loading 仍为 true");

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.state.loading && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.poll_load();
    }
    assert!(!app.state.loading, "最新一次载入完成后 loading 复位");
    // 等慢的旧载入也回来，再收一次结果：必须被静默丢弃
    std::thread::sleep(std::time::Duration::from_millis(60));
    app.poll_load();
    assert_eq!(
        app.state.playing.as_ref().map(|s| s.path.clone()),
        Some(fast.path.clone()),
        "最后调用的歌说了算"
    );
    assert_eq!(
        app.backend.as_ref().unwrap().file().as_deref(),
        Some(fast.path.as_str()),
        "慢的旧载入晚回来不能把后端当前文件改回去"
    );
    assert_eq!(app.state.sel, 0, "follow=false 的切歌不移动光标");
    assert!(
        app.state.message.is_empty(),
        "旧载入成功不应报错: {:?}",
        app.state.message
    );
    assert!(!app.state.loading, "旧结果晚到不能让 loading 状态翻转");
}

#[test]
fn navigation_keys_move_selection_and_toggle_views() {
    let songs = vec![
        song("/m/a.mp3", ""),
        song("/m/b.mp3", ""),
        song("/m/c.mp3", ""),
    ];
    let mut app = app_with("nav", songs);
    app.state.view_mode = "list".into();
    send(&mut app, "\x1b[B\x1b[B");
    assert_eq!(app.state.sel, 2);
    send(&mut app, "\x1b[A");
    assert_eq!(app.state.sel, 1);
    send(&mut app, "j");
    assert_eq!(app.state.sel, 2);
    send(&mut app, "j"); // 末尾不再下移
    assert_eq!(app.state.sel, 2);
    send(&mut app, "k");
    assert_eq!(app.state.sel, 1);
    send(&mut app, "g");
    assert_eq!(app.state.sel, 0);
    send(&mut app, "G");
    assert_eq!(app.state.sel, 2);
    send(&mut app, "\x1b[H");
    assert_eq!(app.state.sel, 0);
    send(&mut app, "\x1b[F");
    assert_eq!(app.state.sel, 2);
    send(&mut app, "\x1b[5~");
    assert_eq!(app.state.sel, 0);
    send(&mut app, "\x1b[6~");
    assert_eq!(app.state.sel, 2);
    assert_eq!(app.state.view_mode, "list");
    send(&mut app, "\x1b");
    assert_eq!(app.state.view_mode, "lyrics");
    send(&mut app, "\x1b");
    assert_eq!(app.state.view_mode, "list");
}

#[test]
fn search_input_filters_and_clears() {
    let mut a = song("/m/1.mp3", "");
    a.base = "迷鸟".into();
    a.name = "迷鸟.mp3".into();
    let mut b = song("/m/2.mp3", "");
    b.base = "晴天".into();
    b.name = "晴天.mp3".into();
    let mut c = song("/m/3.mp3", "");
    c.base = "星尘".into();
    c.name = "星尘.mp3".into();
    c.meta = Some(meta(r#"{"ok":true,"artist":"洛天依","album":"专辑X"}"#));
    let mut app = app_with("search", vec![a, b, c]);

    send(&mut app, "/");
    assert!(app.state.input_mode);
    send(&mut app, "晴天");
    assert_eq!(app.state.filter, "晴天");
    assert_eq!(app.state.view.len(), 1);
    assert_eq!(app.state.view[0].base, "晴天");
    // 退格删掉一个字 → 词重新变宽
    send(&mut app, "\x7f");
    assert_eq!(app.state.filter, "晴");
    // 输入模式里 q 是普通字符，不退出
    send(&mut app, "q");
    assert_eq!(app.state.filter, "晴q");
    send(&mut app, "\r");
    assert!(!app.state.input_mode);
    assert!(app.state.message.contains("过滤："));

    // 输入框 Esc：清空过滤并恢复全部
    send(&mut app, "/");
    assert!(app.state.input_mode);
    send(&mut app, "\x1b");
    assert!(!app.state.input_mode);
    assert!(app.state.filter.is_empty());
    assert_eq!(app.state.view.len(), 3);

    // 按艺人和专辑也能搜到
    app.state.filter = "专辑x".into();
    app.apply_filter();
    assert_eq!(app.state.view.len(), 1);
    assert_eq!(app.state.view[0].base, "星尘");
}

#[test]
fn dir_filter_cycles_and_shows_only_direct_children() {
    let sleep = dir_parts(&["中V", "眠"]);
    let songs = vec![
        song("/m/root.mp3", ""),
        song("/m/纯音乐/a.mp3", "纯音乐"),
        song("/m/中V/b.mp3", "中V"),
        song("/m/中V/眠/c.mp3", &sleep),
        song("/m/中V/眠/d.mp3", &sleep),
    ];
    let mut app = app_with("dirs", songs);
    let names: Vec<String> = app.state.dirs.iter().map(|d| d.name.clone()).collect();
    assert!(names.iter().any(|n| n == &sleep));
    assert!(names.iter().any(|n| n == "中V"));

    send(&mut app, "]");
    let first = names[0].clone();
    assert_eq!(app.state.dir_filter.as_deref(), Some(first.as_str()));
    assert!(!app.state.view.is_empty());
    assert!(app.state.view.iter().all(|s| app::App::in_dir(s, &first)));

    // 切到「中V\眠」只含它的两首，不含「中V」直属那首
    app.state.dir_filter = Some(sleep.clone());
    app.apply_filter();
    assert_eq!(app.state.view.len(), 2);
    // 选中「中V」只有直属的一首
    app.state.dir_filter = Some("中V".into());
    app.apply_filter();
    assert_eq!(app.state.view.len(), 1);
    assert_eq!(app.state.view[0].base, "b");

    // 切一圈回到「全部」（names 里没有 None 项，要多按一次）
    app.state.dir_filter = None;
    app.apply_filter();
    let total = names.len() as i32;
    for _ in 0..=total {
        app.cycle_dir(1);
    }
    assert_eq!(app.state.dir_filter, None);
    assert_eq!(app.state.view.len(), 5);
    assert!(app.state.message.contains("分类：全部"));
}

#[test]
fn play_modes_cycle_and_shuffle_deck_keeps_current_last() {
    let songs: Vec<Song> = (0..4).map(|i| song(&format!("/m/{}.mp3", i), "")).collect();
    let mut app = app_with("modes", songs);
    assert_eq!(app.state.play_mode, "all");

    assert_eq!(App::next_play_mode_id("all", 1), "one");
    assert_eq!(App::next_play_mode_id("one", 1), "shuffle");
    assert_eq!(App::next_play_mode_id("shuffle", 1), "all");
    assert_eq!(App::next_play_mode_id("all", -1), "shuffle");

    send(&mut app, "m");
    assert_eq!(app.state.play_mode, "one");
    assert!(app.state.message.contains("播完重播这首"));
    send(&mut app, "m");
    assert_eq!(app.state.play_mode, "shuffle");
    assert!(app.state.message.contains("随机"));
    send(&mut app, "M");
    assert_eq!(app.state.play_mode, "one");

    // 洗牌牌堆：全部索引各一次，当前索引压在最底
    let deck = app.refill_shuffle_deck(1);
    assert_eq!(deck.len(), 4);
    assert_eq!(deck.last().copied(), Some(1));
    let mut sorted = deck.clone();
    sorted.sort();
    assert_eq!(sorted, vec![0, 1, 2, 3]);

    // 单曲模式：列表播完仍返回当前
    app.state.play_mode = "one".into();
    app.state.view = app.state.songs.clone();
    app.state.playing = Some(app.state.view[1].clone());
    assert_eq!(app.next_index(1, true), 1);

    // 列表模式：循环
    app.state.play_mode = "all".into();
    app.state.playing = Some(app.state.view[3].clone());
    assert_eq!(app.next_index(1, false), 0);
    app.state.playing = Some(app.state.view[0].clone());
    assert_eq!(app.next_index(-1, false), 3);

    // 随机模式：从预先放好的牌堆里取
    app.state.play_mode = "shuffle".into();
    app.state.shuffle_deck = vec![2, 3];
    app.state.playing = Some(app.state.view[1].clone());
    assert_eq!(app.next_index(1, false), 3);
}

#[test]
fn volume_keys_step_five_below_100_and_ten_above() {
    let songs = vec![song("/m/a.mp3", "")];
    let mut app = app_with("vol", songs);
    with_backend(&mut app, 80.0, 200.0);
    send(&mut app, "+");
    assert_eq!(app.backend.as_ref().unwrap().volume(), 85.0);
    assert_eq!(app.state.message, "音量 85%");
    send(&mut app, "++++"); // 90, 95, 100, 110
    assert_eq!(app.backend.as_ref().unwrap().volume(), 110.0);
    send(&mut app, "-");
    assert_eq!(app.backend.as_ref().unwrap().volume(), 100.0);
    send(&mut app, "-");
    assert_eq!(app.backend.as_ref().unwrap().volume(), 95.0);
    // 上限受 volume_max 约束
    let mut app2 = app_with("vol2", vec![song("/m/a.mp3", "")]);
    with_backend(&mut app2, 190.0, 200.0);
    send(&mut app2, "+++");
    assert_eq!(app2.backend.as_ref().unwrap().volume(), 200.0);
    assert_eq!(app2.state.message, "音量 200%");
}

#[test]
fn eq_panel_keys_adjust_and_toggle() {
    let mut app = app_with("eq", vec![song("/m/a.mp3", "")]);
    with_backend(&mut app, 80.0, 200.0);

    // 没有后端时 e 不开面板
    let mut no_backend = app_with("eq-no", vec![song("/m/a.mp3", "")]);
    send(&mut no_backend, "e");
    assert_eq!(no_backend.state.eq_panel, None);

    send(&mut app, "e");
    assert_eq!(app.state.eq_panel, Some(0));
    // 第一项是前置增益，右加 1 dB
    send(&mut app, "\x1b[C\x1b[C");
    assert_eq!(app.state.eq.preamp, 2);
    assert_eq!(app.state.message, "前置增益 +2 dB");
    send(&mut app, "\x1b[D");
    assert_eq!(app.state.eq.preamp, 1);

    // 向下走 10 项到 16 kHz 段，把增益推上去
    for _ in 0..10 {
        send(&mut app, "\x1b[B");
    }
    let items = tp::eq::items();
    let band_label = items[app.state.eq_panel.unwrap()].label.clone();
    let sel_idx = app.state.eq_panel.unwrap();
    send(&mut app, "\x1b[C");
    match &items[sel_idx].kind {
        tp::eq::EqKind::Band(i) => assert_eq!(app.state.eq.gains[*i], 1),
        other => panic!("expected band, got {:?}", other),
    }
    assert!(app.state.message.contains(&band_label));

    // 从第 10 项往上 10 次回到第 0 项；再按一次上键应环绕到最后一项（限幅器）
    for _ in 0..10 {
        send(&mut app, "\x1b[A");
    }
    assert_eq!(app.state.eq_panel, Some(0));
    send(&mut app, "\x1b[A");
    let last = items.len() - 1;
    assert_eq!(app.state.eq_panel, Some(last));
    assert!(!app.state.eq.limit);
    send(&mut app, "\x1b[C");
    assert!(app.state.eq.limit);
    assert_eq!(app.state.message, "限幅器：开");

    // 空格开关均衡器总开关（面板内，不退出面板）
    assert!(!app.state.eq.on);
    send(&mut app, " ");
    assert!(app.state.eq.on);
    assert_eq!(app.state.eq_panel, Some(last));

    // e 关闭面板并给出提示
    send(&mut app, "e");
    assert_eq!(app.state.eq_panel, None);
    assert_eq!(app.state.message, "均衡器已开启");
}

#[test]
fn rescan_reuses_unchanged_songs_and_drops_removed_playing() {
    let dir = tmp("rescan");
    let sleep_name = dir_parts(&["中V", "眠"]);
    let music = dir.join("music");
    std::fs::create_dir_all(music.join("中V").join("眠")).unwrap();
    std::fs::write(music.join("a.mp3"), b"x").unwrap();
    std::fs::write(music.join("中V").join("眠").join("b.mp3"), b"yy").unwrap();

    let cfg = ConfigStore::new(dir.join("config.json"));
    let mut app = App::new(Opts::default(), cfg);
    app.cfg.set_persist(false);
    app.opts.dir = Some(music.to_string_lossy().into_owned());
    assert!(app.rescan(false));
    assert_eq!(app.state.local_songs.len(), 2);
    assert_eq!(app.state.view.len(), 2);
    assert!(app
        .state
        .dirs
        .iter()
        .any(|d| d.name == sleep_name && d.count == 1));
    assert!(!app.rescan(true)); // 没有变化 → 早退

    // 新增一首 → 重新扫描，新增的进库；已探测过的旧歌保留 meta
    let a_path = app
        .state
        .local_songs
        .iter()
        .find(|s| s.base == "a")
        .unwrap()
        .path
        .clone();
    app.update_song(&a_path, |s| {
        s.meta = Some(meta(r#"{"ok":true,"title":"A"}"#))
    });
    std::fs::write(music.join("c.mp3"), b"zzz").unwrap();
    assert!(app.rescan(true));
    assert_eq!(app.state.local_songs.len(), 3);
    assert_eq!(app.state.view.len(), 3);
    let a_after = app
        .state
        .local_songs
        .iter()
        .find(|s| s.base == "a")
        .unwrap();
    assert!(a_after.meta.is_some(), "未变动的歌应复用旧对象与元数据");

    // 选中并正在播放 a；删掉它后 rescan 应停止播放并提示
    let ai = app.state.view.iter().position(|s| s.base == "a").unwrap();
    app.state.sel = ai;
    app.state.playing = Some(app.state.view[ai].clone());
    std::fs::remove_file(music.join("a.mp3")).unwrap();
    assert!(app.rescan(true));
    assert!(app.state.playing.is_none());
    assert!(
        app.state.message.contains("当前歌曲已被移除"),
        "message = {}",
        app.state.message
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switch_lib_moves_between_local_and_remote() {
    let mut l1 = song("/m/a.mp3", "");
    l1.base = "本地".into();
    l1.name = "本地.mp3".into();
    let mut r1 = song("/m/b.mp3", "");
    r1.base = "远程".into();
    r1.name = "远程.mp3".into();
    r1.url = Some("http://x/media?path=b.mp3".into());
    let mut app = app_with("switch", vec![l1]);
    app.state.remote_songs = vec![r1];
    // 清空已有远程库时的初始状态
    assert_eq!(app.state.lib, "local");
    send(&mut app, "r");
    assert_eq!(app.state.lib, "remote");
    assert_eq!(app.state.view.len(), 1);
    assert_eq!(app.state.view[0].base, "远程");
    assert!(app.state.message.contains("已切到远程库（1 首）"));
    send(&mut app, "r");
    assert_eq!(app.state.lib, "local");
    assert_eq!(app.state.view[0].base, "本地");
    assert!(app.state.message.contains("已切回本地库（1 首）"));

    // 本地为空时不切到本地
    let mut remote_only = app_with("switch2", vec![]);
    remote_only.state.lib = "remote".into();
    remote_only.state.remote_songs = vec![song("/m/r.mp3", "")];
    remote_only.switch_lib();
    assert_eq!(remote_only.state.lib, "remote");
    assert!(remote_only.state.message.contains("本地库是空的"));

    // 没配置远程库时给出提示
    let mut no_remote = app_with("switch3", vec![song("/m/a.mp3", "")]);
    send(&mut no_remote, "r");
    assert_eq!(no_remote.state.lib, "local");
    assert!(no_remote.state.message.contains("没有配置远程库"));
}

#[test]
fn save_play_state_writes_resume_point_and_eq() {
    let dir = tmp("state");
    let cfg_path = dir.join("config.json");
    let mut app = app_with("state-app", vec![song("/m/a.mp3", "")]);
    app.cfg = ConfigStore::new(cfg_path.clone());
    app.cfg.set_persist(true);
    app.cfg.load();
    with_backend(&mut app, 90.0, 200.0);
    let b = app.backend.clone().unwrap();
    b.debug_set("/m/a.mp3", 200.0, "playing", 42.5);
    app.state.playing = Some(song("/m/a.mp3", ""));
    app.state.view_mode = "lyrics".into();
    app.state.eq.on = true;
    app.state.eq.preamp = 3;
    app.cycle_play_mode(1); // all → one，顺带写进 config.playMode
    assert!(app.save_play_state(true));
    let text = std::fs::read_to_string(&cfg_path).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let last = &v["last"];
    assert_eq!(last["path"], "/m/a.mp3");
    let pos = last["position"].as_f64().unwrap();
    assert!((pos - 43.0).abs() <= 1.0, "position = {}", pos);
    assert_eq!(v["viewMode"], "lyrics");
    assert!(v["dirFilter"].is_null());
    assert_eq!(v["eqOn"], true);
    assert_eq!(v["eqPreamp"], 3);
    assert_eq!(v["playMode"], "one");
    assert_eq!(v["volume"], 90);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rescan_keeps_cursor_and_does_not_drop_playing_remote_song() {
    let dir = tmp("cursor");
    let music = dir.join("music");
    std::fs::create_dir_all(&music).unwrap();
    std::fs::write(music.join("a.mp3"), b"a").unwrap();
    std::fs::write(music.join("b.mp3"), b"b").unwrap();
    std::fs::write(music.join("c.mp3"), b"c").unwrap();
    let cfg = ConfigStore::new(dir.join("config.json"));
    let mut app = App::new(Opts::default(), cfg);
    app.cfg.set_persist(false);
    app.opts.dir = Some(music.to_string_lossy().into_owned());
    assert!(app.rescan(false));
    assert_eq!(app.state.view.len(), 3);

    // 光标停在最后一首、播放的是第一首：刷新（文件变化）后光标跟着「那首歌」走，不被拉回播放位置
    app.state.playing = Some(app.state.view[0].clone());
    app.state.sel = app.state.view.len() - 1;
    let target = app.state.view[app.state.sel].path.clone();
    let playing_path = app.state.playing.as_ref().unwrap().path.clone();
    std::fs::write(music.join("d.mp3"), b"d").unwrap();
    assert!(app.rescan(true));
    assert_eq!(
        app.state.view[app.state.sel].path, target,
        "光标留在原来那首"
    );
    assert_eq!(
        app.state.playing.as_ref().unwrap().path,
        playing_path,
        "刷新不影响正在播放的那首"
    );

    // 没变化 → 早退，已探测的元数据不丢
    app.update_song(&target, |s| {
        s.meta = Some(meta(r#"{"ok":true,"title":"已探测"}"#))
    });
    assert!(!app.rescan(true), "曲库没变 → rescan 返回 false");
    let kept = app
        .state
        .local_songs
        .iter()
        .find(|s| s.path == target)
        .unwrap();
    assert_eq!(kept.meta.as_ref().unwrap().title, "已探测");

    // 本地文件变了，但正在播的是远程库的歌：不能被当成「当前歌曲已被移除」
    let mut remote = song("remote:/x.mp3", "中V");
    remote.url = Some("http://h/media?path=x.mp3&t=t".into());
    app.state.remote_songs = vec![remote.clone()];
    app.state.lib = "local".into();
    app.state.playing = Some(remote.clone());
    std::fs::write(music.join("e.mp3"), b"e").unwrap();
    assert!(app.rescan(true));
    assert_eq!(
        app.state.playing.as_ref().map(|s| s.path.clone()),
        Some(remote.path.clone()),
        "本地 rescan 不应误停正在播的远程歌"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switch_lib_updates_dirs_labels_and_help() {
    let sleep_name = dir_parts(&["中V", "眠"]);
    let local = vec![song("/m/本地A.mp3", "流行"), song("/m/本地B.mp3", "流行")];
    let mut r1 = song("/m/甲.flac", "中V");
    r1.url = Some("http://h/media?path=a&mp3=1&t=t".into());
    let mut r2 = song("/m/乙.flac", &sleep_name);
    r2.url = Some("http://h/media?path=b&mp3=1&t=t".into());
    let mut app = app_with("switch-ui", local);
    app.state.remote_songs = vec![r1, r2];
    app.state.view_mode = "list".into();
    assert_eq!(app.state.lib, "local");
    assert!(app.state.dirs.iter().any(|d| d.name == "流行"));

    send(&mut app, "r");
    assert_eq!(app.state.lib, "remote");
    assert_eq!(app.state.songs.len(), 2);
    assert!(app.state.dirs.iter().any(|d| d.name == "中V"));
    assert!(app.state.dirs.iter().any(|d| d.name == sleep_name));
    assert!(
        app.help_items()
            .iter()
            .any(|(k, d)| k == "r" && d == "本地"),
        "远程库里提示 r 回本地"
    );

    // 标题与分类树根节点都要写「远程库」，不能还写本地目录名
    let frame = tp::render::render_lines(&app.state, None, &app.opts, 90, 24, 0);
    let lines: Vec<String> = frame.lines.iter().map(|l| tp::ui::strip_ansi(l)).collect();
    assert!(lines.iter().any(|l| l.contains("♪ 远程库")));
    assert!(lines.iter().any(|l| l.contains("远程库 2")));

    send(&mut app, "r");
    assert_eq!(app.state.lib, "local");
    assert!(app.state.dirs.iter().any(|d| d.name == "流行"));
    assert!(!app.state.dirs.iter().any(|d| d.name == "中V"));
}

#[test]
fn lyrics_index_builds_lazily_after_first_frame() {
    let dir = tmp("lazy");
    let music = dir.join("music");
    std::fs::create_dir_all(&music).unwrap();
    std::fs::write(music.join("a.mp3"), b"a").unwrap();
    std::fs::write(music.join("a.lrc"), "[00:00.00]第一句\n[00:05.00]第二句\n").unwrap();
    let cfg = ConfigStore::new(dir.join("config.json"));
    let mut app = App::new(Opts::default(), cfg);
    app.cfg.set_persist(false);
    app.opts.dir = Some(music.to_string_lossy().into_owned());
    app.lrc_dirs = vec![music.to_string_lossy().into_owned()];
    assert!(app.state.lyrics_ready, "默认 ready=true（测试/无目录场景）");
    app.rescan(false);
    app.state.playing = Some(app.state.view[0].clone());
    app.state.lyrics_ready = false;
    app.state.lrc = None;
    assert!(app.state.lyrics_index.is_empty());

    let text = |app: &App, mode: &str| -> String {
        let mut st = app.state.clone();
        st.view_mode = mode.into();
        let frame = tp::render::render_lines(&st, None, &app.opts, 100, 24, 0);
        frame
            .lines
            .iter()
            .map(|l| tp::ui::strip_ansi(l))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let list_txt = text(&app, "list");
    let lyric_txt = text(&app, "lyrics");
    assert!(
        list_txt.contains("歌词加载中…"),
        "索引没建好时列表右栏提示加载中"
    );
    assert!(lyric_txt.contains("歌词加载中…"));
    assert!(
        !lyric_txt.contains("没有找到歌词文件"),
        "加载中不误报找不到"
    );

    app.rebuild_lyrics_index();
    assert!(app.state.lyrics_ready);
    assert_eq!(app.state.lyrics_index.len(), 1);
    app.load_lyrics_for(&app.state.playing.clone().unwrap());
    assert_eq!(app.state.lrc.as_ref().unwrap().lines.len(), 2);
    assert!(!text(&app, "lyrics").contains("歌词加载中…"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn shuffle_stays_valid_over_many_picks_and_help_reflects_mode() {
    let songs: Vec<Song> = (0..5).map(|i| song(&format!("/m/{}.mp3", i), "")).collect();
    let mut app = app_with("shuffle", songs);
    app.state.play_mode = "shuffle".into();
    app.state.playing = Some(app.state.view[2].clone());
    app.state.shuffle_deck.clear();
    let mut picks = Vec::new();
    for _ in 0..40 {
        picks.push(app.next_index(1, true));
    }
    assert!(
        picks.iter().all(|&k| (0..5).contains(&k)),
        "40 次取到的下标都合法: {:?}",
        picks
    );
    let distinct: std::collections::HashSet<i32> = picks.iter().copied().collect();
    assert!(distinct.len() >= 3, "随机确实会换歌: {:?}", picks);
    let mut same = 0;
    for w in picks.windows(2) {
        if w[0] == 2 && w[1] == 2 {
            same += 1;
        }
    }
    assert!(same <= 1, "连续重播自己最多 1 次，实际 {}", same);

    app.state.play_mode = "shuffle".into();
    assert!(
        app.help_items()
            .iter()
            .any(|(k, d)| k == "m" && d == "随机"),
        "提示条 m 项显示当前模式"
    );
    app.state.play_mode = "one".into();
    assert!(app
        .help_items()
        .iter()
        .any(|(k, d)| k == "m" && d == "单曲"));
}

#[test]
fn key_actions_toggle_seek_speed_and_views_like_node() {
    let mut app = app_with("keys", vec![song("/m/a.mp3", ""), song("/m/b.mp3", "")]);
    with_backend(&mut app, 80.0, 200.0);
    app.backend
        .as_ref()
        .unwrap()
        .debug_set("/m/a.mp3", 100.0, "paused", 10.0);

    // 空格：暂停 ↔ 播放（后端已载入文件时走 toggle，而不是 start_song）
    send(&mut app, " ");
    assert_eq!(app.backend.as_ref().unwrap().state(), "playing");
    send(&mut app, " ");
    assert_eq!(app.backend.as_ref().unwrap().state(), "paused");

    // ← → 各 5 秒
    send(&mut app, "\x1b[C");
    let pos = app.backend.as_ref().unwrap().position();
    assert!((pos - 15.0).abs() < 0.01, "右箭头应快进 5s: pos={}", pos);
    assert!(
        app.state.message.contains("快进 5s"),
        "消息: {:?}",
        app.state.message
    );
    send(&mut app, "\x1b[D");
    let pos = app.backend.as_ref().unwrap().position();
    assert!((pos - 10.0).abs() < 0.01, "左箭头应快退 5s: pos={}", pos);
    assert!(app.state.message.contains("快退 5s"));

    // + / - 音量（100 以下每次 5）
    send(&mut app, "+");
    assert_eq!(app.backend.as_ref().unwrap().volume(), 85.0);
    send(&mut app, "-");
    assert_eq!(app.backend.as_ref().unwrap().volume(), 80.0);

    // j/k 移动、G/g 首尾、k 在 0 不越界
    send(&mut app, "j");
    assert_eq!(app.state.sel, 1);
    send(&mut app, "k");
    assert_eq!(app.state.sel, 0);
    send(&mut app, "G");
    assert_eq!(app.state.sel, 1);
    send(&mut app, "g");
    assert_eq!(app.state.sel, 0);
    send(&mut app, "k");
    assert_eq!(app.state.sel, 0, "k 在 0 不越界");

    // l 切换视图
    let before = app.state.view_mode.clone();
    send(&mut app, "l");
    assert_ne!(app.state.view_mode, before);
    send(&mut app, "l");
    assert_eq!(app.state.view_mode, before);

    // > / . 加速，< / , 减速
    send(&mut app, ".");
    assert!((app.backend.as_ref().unwrap().speed() - 1.25).abs() < 1e-9);
    assert!(
        app.state.message.contains("倍速 1.25x"),
        "消息: {:?}",
        app.state.message
    );
    send(&mut app, ",");
    assert!((app.backend.as_ref().unwrap().speed() - 1.0).abs() < 1e-9);
    assert!(
        app.state.message.contains("恢复正常速度"),
        "消息: {:?}",
        app.state.message
    );
}

#[test]
fn play_modes_table_wrap_and_next_index_directions_like_node() {
    let ids: Vec<&str> = app::PLAY_MODES.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids.join(">"), "all>one>shuffle");
    assert!(!ids.contains(&"seq"));
    assert_eq!(App::next_play_mode_id("all", 1), "one");
    assert_eq!(App::next_play_mode_id("one", 1), "shuffle");
    assert_eq!(App::next_play_mode_id("shuffle", 1), "all");
    assert_eq!(App::next_play_mode_id("all", -1), "shuffle");
    assert_eq!(App::next_play_mode_id("one", 1), "shuffle");
    assert_eq!(App::next_play_mode_id("one", -1), "all");
    assert_eq!(App::next_play_mode_id("shuffle", -1), "one");

    let songs: Vec<Song> = (0..5).map(|i| song(&format!("/m/{}.mp3", i), "")).collect();
    let mut app = app_with("modes2", songs);
    app.state.sel = 4;
    app.state.playing = Some(app.state.view[4].clone());

    app.state.play_mode = "all".into();
    assert_eq!(app.next_index(1, false), 0);
    assert_eq!(app.next_index(1, true), 0);
    assert_eq!(app.next_index(-1, false), 3);
    assert_eq!(app.next_index(-1, true), 3);

    app.state.play_mode = "one".into();
    assert_eq!(app.next_index(1, true), 4, "单曲播完仍返回当前");
    assert_eq!(app.next_index(1, false), 0, "手动下一首走 all 逻辑: 4+1→0");

    app.state.play_mode = "shuffle".into();
    app.state.shuffle_deck.clear();
    let mut picks = Vec::new();
    for _ in 0..40 {
        let p = app.next_index(1, false);
        assert!((0..5).contains(&p), "随机结果应合法: {}", p);
        picks.push(p);
    }
    let distinct: std::collections::HashSet<i32> = picks.iter().copied().collect();
    assert!(distinct.len() >= 3, "随机确实会换歌: {:?}", picks);

    let deck = app.refill_shuffle_deck(2);
    assert_eq!(deck.len(), 5);
    assert_eq!(deck.last().copied(), Some(2), "当前索引压在牌堆最底");
    let mut sorted = deck.clone();
    sorted.sort();
    assert_eq!(sorted, vec![0, 1, 2, 3, 4]);
}

#[test]
fn dir_filter_keys_multi_level_order_and_empty_parent_like_node() {
    let sleep = dir_parts(&["中V", "眠"]);
    let big = dir_parts(&["大分类"]);
    let small = dir_parts(&["大分类", "小分类"]);
    let songs = vec![
        song("/m/root.mp3", ""),
        song("/m/日V/一.mp3", "日V"),
        song("/m/中V/直属.mp3", "中V"),
        song("/m/中V/眠/d.mp3", &sleep),
        song("/m/中V/眠/e.mp3", &sleep),
        song("/m/大分类/f.mp3", &big),
        song("/m/大分类/小分类/g.mp3", &small),
    ];
    let mut app = app_with("dirs2", songs);
    let names: Vec<String> = app.state.dirs.iter().map(|d| d.name.clone()).collect();
    // 父分类在子分类前、根桶最前
    let pos = |n: &str| names.iter().position(|x| x == n).unwrap();
    assert_eq!(names[0], "(根目录)");
    assert!(pos(&big) < pos(&small), "父分类在子分类前: {:?}", names);
    assert!(pos("中V") < pos(&sleep), "父分类在子分类前: {:?}", names);
    // 直属计数：父只数自己的歌
    let cnt = |n: &str| {
        app.state
            .dirs
            .iter()
            .find(|d| d.name == n)
            .map(|d| d.count)
            .unwrap_or(0)
    };
    assert_eq!(cnt(&big), 1);
    assert_eq!(cnt(&small), 1);
    assert_eq!(cnt("中V"), 1);
    assert_eq!(cnt(&sleep), 2);

    // ] 从「全部」进第一个分类，[ 退回「全部」
    send(&mut app, "]");
    assert_eq!(app.state.dir_filter.as_deref(), Some("(根目录)"));
    assert_eq!(app.state.view.len(), 1);
    send(&mut app, "[");
    assert_eq!(app.state.dir_filter, None);
    assert_eq!(app.state.view.len(), 7);

    // 选「中V」只有直属 1 首，选「眠」2 首，全部 7 首
    app.state.dir_filter = Some("中V".into());
    app.apply_filter();
    assert_eq!(app.state.view.len(), 1);
    app.state.dir_filter = Some(sleep.clone());
    app.apply_filter();
    assert_eq!(app.state.view.len(), 2);
    app.state.dir_filter = None;
    app.apply_filter();
    assert_eq!(app.state.view.len(), 7);
    // 选曲顺序与分组顺序一致（ICU zh 排序：大 < 日 < 中；根桶最前）
    let bases: Vec<&str> = app.state.view.iter().map(|s| s.base.as_str()).collect();
    assert_eq!(
        bases,
        vec!["root", "f", "g", "一", "直属", "d", "e"],
        "选曲顺序与分组顺序一致: {:?}",
        bases
    );

    // 歌全挪进子分类后父仍在且计数为 0，选空父就是 0 首
    let moved: Vec<Song> = app
        .state
        .songs
        .iter()
        .filter(|s| s.rel_dir != big)
        .cloned()
        .collect();
    let mut app2 = app_with("dirs3", moved);
    let names2: Vec<String> = app2.state.dirs.iter().map(|d| d.name.clone()).collect();
    assert!(names2.iter().any(|n| n == &big), "空父分类仍在树里");
    let big_cnt = app2
        .state
        .dirs
        .iter()
        .find(|d| d.name == big)
        .map(|d| d.count)
        .unwrap_or(99);
    assert_eq!(big_cnt, 0, "没有直属歌的父分类 count=0");
    app2.state.dir_filter = Some(big.clone());
    app2.apply_filter();
    assert_eq!(app2.state.view.len(), 0, "选空父分类应为 0 首");
    assert!(app2.state.dir_filter.is_some(), "空父分类仍可选");
}

#[test]
fn slow_load_shows_elapsed_note_and_clears_on_success() {
    // 远程首播慢时：3 秒内不打扰；之后每秒刷新「正在载入…已等 Ns」；成功后清掉提示。
    let mut app = app_with("load-note", vec![song("/m/a.mp3", "")]);
    assert!(app.state.message.is_empty());
    // 没走 play_song（load_started_ms == 0）时手动置 loading 不触发提示
    app.state.loading = true;
    app.update_load_note(1_000_000);
    assert!(app.state.message.is_empty(), "未记录开始时刻不应提示");
    app.state.loading = false;

    app.state.loading = true;
    app.load_started_ms = 10_000;
    app.load_note_at = 0;
    app.update_load_note(12_900);
    assert!(app.state.message.is_empty(), "3 秒内不提示");
    app.update_load_note(13_200);
    assert_eq!(app.state.message, "正在载入…已等 3s");
    app.update_load_note(13_900);
    assert_eq!(app.state.message, "正在载入…已等 3s", "每秒最多刷新一次");
    app.update_load_note(14_300);
    assert_eq!(app.state.message, "正在载入…已等 4s");

    // 载入成功后提示应被清掉
    let gen = app.load_seq;
    app.apply_load_result(gen, Ok(()));
    assert!(!app.state.loading);
    assert!(app.state.message.is_empty(), "成功后清掉载入提示");

    // 失败时由错误消息覆盖（并复位 loading）
    app.state.loading = true;
    app.load_started_ms = 20_000;
    app.load_note_at = 0;
    app.update_load_note(24_500);
    assert_eq!(app.state.message, "正在载入…已等 4s");
    app.apply_load_result(gen, Err("mpv 载入超时".to_string()));
    assert!(!app.state.loading);
    assert!(
        app.state.message.contains("播放失败：mpv 载入超时"),
        "{}",
        app.state.message
    );
}

#[test]
fn meta_queue_keeps_pumping_after_first_batch_from_disk_cache() {
    // 回归（2026-12-23）：以前只在「这一轮新增了队列项」时才 pump_meta，首轮 3 首之后
    // 队列就再也不动，可见行的时长一直停在 --:--。修复后：有积压也继续泵；缓存命中
    // （不起 ffprobe）一次就能把可见范围补齐。
    let dir = tmp("meta-pump");
    let mut songs = Vec::new();
    let mut files = serde_json::Map::new();
    for i in 0..12 {
        let p = dir.join(format!("song{:02}.mp3", i));
        std::fs::write(&p, b"x").unwrap();
        let md = std::fs::metadata(&p).unwrap();
        let path = p.to_string_lossy().into_owned();
        files.insert(
            tp::paths::path_key(&path),
            serde_json::json!({
                "size": md.len(),
                "mtimeMs": tp::probe::mtime_of(&md),
                "meta": {"ok": true, "duration": 100.0 + i as f64}
            }),
        );
        songs.push(song(&path, ""));
    }
    let cache = dir.join("meta-cache.json");
    std::fs::write(
        &cache,
        serde_json::json!({"v": 1, "files": files}).to_string(),
    )
    .unwrap();

    let mut app = app_with("meta-pump", songs);
    app.probe.open_disk(&cache.to_string_lossy());
    // 故意给不存在的 ffprobe：所有时长都必须来自磁盘缓存，不能起进程。
    app.ffprobe = "ffprobe-should-not-spawn".into();

    let added = app.kick_meta(12);
    assert_eq!(added, 12, "首次 kick 应把可见范围都排进队列");
    // 旧实现此时只处理 3 首；后续 kick 返回 0 并不再泵送。
    for _ in 0..3 {
        app.kick_meta(12);
    }
    let shown = app.state.view.iter().filter(|s| s.meta.is_some()).count();
    assert_eq!(shown, 12, "缓存命中应把队列全部补齐，不能停在前 3 首");
    assert_eq!(
        app.state.view.iter().filter(|s| s.meta_pending).count(),
        0,
        "处理完不应残余 meta_pending"
    );
    assert_eq!(
        app.probe.stats.spawns, 0,
        "全部命中磁盘缓存，不应起 ffprobe"
    );

    // 冷缓存（走真实探测）时单次最多起 3 个进程，剩余队列靠后续 kick 继续泵。
    let cold = tmp("meta-pump-cold");
    let mut cold_songs = Vec::new();
    for i in 0..8 {
        let p = cold.join(format!("cold{:02}.mp3", i));
        std::fs::write(&p, b"x").unwrap();
        cold_songs.push(song(&p.to_string_lossy(), ""));
    }
    let mut app2 = app_with("meta-pump-cold", cold_songs);
    app2.ffprobe = "ffprobe-does-not-exist".into();
    app2.kick_meta(8);
    let after_first: usize = app2
        .state
        .view
        .iter()
        .filter(|s| !s.meta_pending && s.meta_fail > 0)
        .count();
    assert_eq!(after_first, 3, "冷缓存单次 pump 最多尝试 3 首");
    assert_eq!(app2.meta_queue.len(), 5, "剩余项留在队列里");
    // 把已失败过的标成不再重试：下一轮 kick 不会新增任何队列项（added == 0），
    // 但队列里还有 5 首积压 —— 仍必须继续泵出下一批 3 首。
    for s in app2.state.view.iter_mut() {
        if s.meta_fail > 0 {
            s.meta_fail = 3;
        }
    }
    app2.kick_meta(8);
    let after_second: usize = app2.state.view.iter().filter(|s| !s.meta_pending).count();
    assert_eq!(after_second, 6, "没有新增项时也应继续泵下一批 3 首");
    assert_eq!(app2.meta_queue.len(), 2, "再下一轮才会把最后 2 首泵完");
    for s in app2.state.view.iter_mut() {
        if s.meta_fail > 0 {
            s.meta_fail = 3;
        }
    }
    app2.kick_meta(8);
    assert!(app2.meta_queue.is_empty(), "积压队列最终应被泵空");
    assert_eq!(
        app2.state.view.iter().filter(|s| !s.meta_pending).count(),
        8,
        "8 首全部尝试过"
    );
}

#[test]
fn question_mark_is_no_longer_a_hints_toggle() {
    // 2027-01-01 按用户要求移除「? 隐藏提示条」：底栏提示常显，showHints 不再写入配置。
    let dir = tmp("hints-removed");
    let cfg_path = dir.join("config.json");
    let mut app = app_with("hints-removed", vec![song("/m/a.mp3", "")]);
    app.cfg = ConfigStore::new(cfg_path.clone());
    app.cfg.set_persist(true);
    app.cfg.load();
    app.save_play_state(true);
    let text = std::fs::read_to_string(&cfg_path).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(
        v.get("showHints").is_none(),
        "提示条不再有可持久化的显示开关"
    );
    // 按 ? 不产生任何消息、状态或写盘
    send(&mut app, "?");
    assert!(
        app.state.message.is_empty(),
        "? 不再触发隐藏/显示提示的消息"
    );
    assert_eq!(
        std::fs::read_to_string(&cfg_path).unwrap(),
        text,
        "? 不写配置"
    );
    // 搜索输入框里 ? 仍然只是普通搜索字符
    let mut app3 = app_with("hints-search", vec![song("/m/a.mp3", "")]);
    send(&mut app3, "/");
    send(&mut app3, "?");
    assert!(app3.state.input_mode);
    assert_eq!(app3.state.filter, "?");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn playback_view_is_a_pure_snapshot_of_backend() {
    // 渲染层不再依赖 MpvBackend：App 把后端读成一份 PlaybackView 快照（state/speed/volume/pos/dur）。
    let mut app = app_with("playback-view", vec![song("/m/a.mp3", "")]);
    assert!(app.playback_view().is_none(), "没有后端时没有快照");
    with_backend(&mut app, 90.0, 200.0);
    let b = app.backend.clone().unwrap();
    b.debug_set("/m/a.mp3", 200.0, "playing", 42.5);
    let v = app.playback_view().expect("有后端应有快照");
    assert_eq!(v.state, "playing");
    assert_eq!(v.speed, 1.0);
    assert_eq!(v.volume, 90.0);
    assert!((v.pos - 42.5).abs() < 0.5, "pos = {}", v.pos);
    assert_eq!(v.dur, 200.0);
    // 快照是值拷贝：后端之后变化不会改动已取出的那一份（渲染一帧用同一份数据）
    b.debug_set("/m/b.mp3", 120.0, "paused", 7.0);
    assert_eq!(v.state, "playing");
    assert_eq!(v.dur, 200.0);
    let v2 = app.playback_view().unwrap();
    assert_eq!(v2.state, "paused");
    assert_eq!(v2.dur, 120.0);
    // 无后端时渲染用的默认快照
    let d = tp::state::PlaybackView::default();
    assert_eq!(d.state, "stopped");
    assert_eq!(d.speed, 1.0);
    assert_eq!(d.dur, 0.0);
}

#[test]
fn tick_after_quit_does_not_render_or_touch_state() {
    // 回归：q 若正好落在 50ms tick 窗口里，主循环曾经在 cleanup()（已发 LEAVE_ALT）之后
    // 又 tick 一帧，把进度条画到主屏 → 退出后终端里留着一条进度条。
    let mut app = app_with("quit-tick", vec![song("/m/a.mp3", "")]);
    app.state.dirty = true;
    app.quit();
    assert!(app.exit_code.is_some());
    assert!(app.cleaned);
    let dirty_before = app.state.dirty;
    let frame_before = app.last_frame.clone();
    app.tick(80, 24);
    // tick 在 quit 之后直接返回：不渲染（dirty 不被清掉）、不改帧缓存
    assert_eq!(app.state.dirty, dirty_before);
    assert_eq!(app.last_frame, frame_before);
    assert!(!app.state.message.starts_with("正在载入"));
    // 正常运行中 tick 照样工作（排除「guard 把普通 tick 也挡了」）
    let mut live = app_with("live-tick", vec![song("/m/a.mp3", "")]);
    live.state.dirty = true;
    live.tick(80, 24);
    assert_eq!(live.last_frame.len(), 24, "未退出的 tick 应正常渲染出整帧");
}
