//! 歌单（外部维护的 `.m3u8` 文件，只读）+ 左栏同屏显示的行为测试：
//! - 左栏上半是分类树、下半是歌单列表（有歌单时），两块一直同屏；
//! - `[` / `]` 在「全部 → 分类各节点 → 各歌单 → 全部」里一路循环；
//! - 停在歌单 = 进入歌单作用域（view 来自 m3u8 顺序）；停在分类 = 曲库；
//! - 程序不提供新建 / 改名 / 删除 / 导入 / 加歌 / 移出：全部在程序外改文件；
//!   每次 `[` / `]` 切换前重新读一遍 `playlists/`，外部改动即时生效；
//! - 歌单作用域记进 `config.json` 的 `playlist`，重启恢复；`Esc` 回曲库才清掉。
//!
//! 歌单目录跟在 `config.json` 旁边：`ConfigStore::new(tmp/config.json)` → `tmp/playlists/`。

use std::path::{Path, PathBuf};

use tp::app::{self, App};
use tp::cli;
use tp::config::ConfigStore;
use tp::library::Song;
use tp::playlists;
use tp::render;
use tp::state::Opts;
use tp::ui;

fn tmp(tag: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    p.push(format!("tp-pl-{}-{}-{}", tag, std::process::id(), nanos));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn song(name: &str, rel_dir: &str) -> Song {
    // 路径分隔符跟平台走：WSL 上 MAIN_SEPARATOR 是 '/'，分类树层数才和 Windows 一致
    let rel_dir = rel_dir.replace('\\', std::path::MAIN_SEPARATOR_STR);
    let path = format!("C:\\m\\{}\\{}", rel_dir, name);
    let stem = name.rsplit_once('.').map(|(a, _)| a).unwrap_or(name);
    Song {
        path,
        base: stem.to_string(),
        name: name.to_string(),
        ext: ".mp3".to_string(),
        rel_dir: rel_dir.clone(),
        rel_path: format!("{}/{}", rel_dir, name),
        size: 1,
        mtime: 1.0,
        ..Default::default()
    }
}

fn remote_song(rel: &str) -> Song {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    Song {
        path: format!("remote:/{}", rel),
        base: name
            .rsplit_once('.')
            .map(|(a, _)| a)
            .unwrap_or(name)
            .to_string(),
        name: name.to_string(),
        ext: ".mp3".to_string(),
        rel_dir: rel
            .rsplit_once('/')
            .map(|(d, _)| d.replace('/', "\\"))
            .unwrap_or_default(),
        rel_path: rel.to_string(),
        size: 100,
        mtime: 1.0,
        url: Some(format!("http://127.0.0.1:9/media?path={}", rel)),
        ..Default::default()
    }
}

fn app_with(tag: &str, songs: Vec<Song>) -> App {
    let dir = tmp(tag);
    let cfg = ConfigStore::new(dir.join("config.json"));
    let mut app = App::new(Opts::default(), cfg);
    app.cfg.set_persist(false);
    app.state.songs = songs.clone();
    app.state.local_songs = songs;
    app.state.view = app.state.songs.clone();
    app.state.view_mode = "list".to_string();
    app.rebuild_dirs();
    app.state.sel = 0;
    app.refresh_playlists();
    app
}

fn send(app: &mut App, s: &str) {
    for k in app::split_keys(s) {
        app.handle_key(&k);
    }
}

fn frame_plain(app: &App, cols: usize, rows: usize) -> Vec<String> {
    render::render_lines(&app.state, None, &app.opts, cols, rows, 1_000)
        .lines
        .iter()
        .map(|l| ui::strip_ansi(l))
        .collect()
}

fn frame_raw(app: &App, cols: usize, rows: usize) -> Vec<String> {
    render::render_lines(&app.state, None, &app.opts, cols, rows, 1_000).lines
}

/// 在程序外（测试里直接写文件）创建 / 覆盖一张歌单。
fn write_playlist(dir: &Path, name: &str, entries: &[(&str, &str)]) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let mut t = String::from("#EXTM3U\n");
    for (display, location) in entries {
        t.push_str(&format!("#EXTINF:-1,{}\n{}\n", display, location));
    }
    let f = dir.join(format!("{}.m3u8", name));
    std::fs::write(&f, t).unwrap();
    f
}

struct Sample {
    app: App,
    songs: Vec<Song>,
}

/// 4 首歌（中V\眠 2 首、中V 1 首、日V 1 首）+ 两张外部歌单：深夜（如旧→迷鸟）、通勤（独角→白石溪→迷鸟）。
fn sample(tag: &str) -> Sample {
    let songs = vec![
        song("迷鸟.mp3", "中V\\眠"),
        song("如旧.mp3", "中V\\眠"),
        song("白石溪.mp3", "中V"),
        song("独角.mp3", "日V"),
    ];
    let mut app = app_with(tag, songs.clone());
    let dir = app.playlists_dir.clone();
    write_playlist(
        &dir,
        "深夜",
        &[("如旧", &songs[1].path), ("迷鸟", &songs[0].path)],
    );
    write_playlist(
        &dir,
        "通勤",
        &[
            ("独角", &songs[3].path),
            ("白石溪", &songs[2].path),
            ("迷鸟", &songs[0].path),
        ],
    );
    app.refresh_playlists();
    Sample { app, songs }
}

// ---------------------------------------------------------------------------

#[test]
fn sidebar_shows_folder_tree_and_playlists_together() {
    let Sample { mut app, .. } = sample("together");
    assert_eq!(app.state.playlists.len(), 2);
    assert_eq!(app.state.playlist_scope, None);
    let d = frame_plain(&app, 140, 30);
    let j = d.join("\n");
    // 上半：分类树照旧
    assert!(j.contains("全部 4"), "树里应有 全部 4：\n{}", j);
    assert!(j.contains("中V"), "{}", j);
    assert!(j.contains("日V"), "{}", j);
    // 下半：歌单区同屏显示（标题 + 每个歌单名字与首数）
    assert!(j.contains("歌单 2 个"), "左栏应有歌单区：\n{}", j);
    assert!(j.contains("深夜 2 首"), "{}", j);
    assert!(j.contains("通勤 3 首"), "{}", j);
    // 歌单在分类树下面（上下两个部分）：行号更大
    let y_tree = d.iter().position(|l| l.contains("全部 4")).unwrap();
    let y_pl = d.iter().position(|l| l.contains("歌单 2 个")).unwrap();
    assert!(y_pl > y_tree, "歌单区应在分类树下方");
    // 底部提示：不再有 b/a/x 这些管理键；[] 提示变成 分类/歌单
    let last = d.last().unwrap();
    assert!(last.contains("[] 分类/歌单"), "{}", last);
    assert!(!last.contains("b 歌单") && !last.contains("a 加入歌单") && !last.contains("移出"));
    // 曲库时高亮的是分类（全部），不是任何歌单
    let raw = frame_raw(&app, 140, 30);
    let active: Vec<&String> = raw.iter().filter(|l| l.contains("\x1b[48;5;24m")).collect();
    assert_eq!(active.len(), 1, "曲库视图只应有一个高亮项：{:?}", active);
    assert!(active[0].contains("全部"), "{:?}", active[0]);

    // 进入歌单：左栏上半的分类树仍然在；歌单区仍在；高亮的是当前歌单
    send(&mut app, "]");
    assert_eq!(app.state.playlist_scope, None, "第一次 ] 先到第一个分类");
    // 直接把作用域设到 深夜（走 activate_playlist）
    let idx = app
        .state
        .playlists
        .iter()
        .position(|p| p.name == "深夜")
        .unwrap();
    app.activate_playlist(idx);
    assert_eq!(app.state.playlist_scope.as_deref(), Some("深夜"));
    let d2 = frame_plain(&app, 140, 30);
    let j2 = d2.join("\n");
    assert!(
        j2.contains("全部 4") && j2.contains("日V"),
        "歌单里分类树也要显示：\n{}",
        j2
    );
    assert!(
        j2.contains("歌单 2 个") && j2.contains("深夜 2 首") && j2.contains("通勤 3 首"),
        "{}",
        j2
    );
    assert!(j2.contains("♪ 歌单  深夜 · 2 首"), "{}", j2);
    assert!(j2.contains("歌单 · 深夜 · 2 首"), "{}", j2);
    assert!(j2.contains("如旧") && j2.contains("迷鸟"), "{}", j2);
    let last2 = d2.last().unwrap();
    assert!(last2.contains("Esc 回曲库"), "{}", last2);
    assert!(last2.contains("[] 分类/歌单"), "{}", last2);
    assert!(!last2.contains("移出") && !last2.contains("b 歌单"));
    let raw2 = frame_raw(&app, 140, 30);
    let active2: Vec<&String> = raw2
        .iter()
        .filter(|l| l.contains("\x1b[48;5;24m"))
        .collect();
    assert_eq!(active2.len(), 1, "歌单视图只高亮当前歌单：{:?}", active2);
    assert!(active2[0].contains("深夜"), "{:?}", active2[0]);
}

#[test]
fn bracket_keys_cycle_category_tree_then_playlists_and_wrap() {
    let Sample { mut app, .. } = sample("cycle");
    let dirs: Vec<Option<String>> = std::iter::once(None)
        .chain(app.state.dirs.iter().map(|d| Some(d.name.clone())))
        .collect();
    let pls: Vec<String> = app.state.playlists.iter().map(|p| p.name.clone()).collect();
    assert_eq!(pls, vec!["深夜".to_string(), "通勤".to_string()]);
    let total = dirs.len() + pls.len();

    // 从「全部」开始按 ]，一圈应该正好走完 分类各节点 → 各歌单 → 回「全部」
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..total {
        send(&mut app, "]");
        let tag = match &app.state.playlist_scope {
            Some(n) => {
                let p = app.state.playlists.iter().find(|p| &p.name == n).unwrap();
                let names: Vec<String> = app.state.view.iter().map(|s| s.name.clone()).collect();
                let want: Vec<String> = p
                    .entries
                    .iter()
                    .filter_map(|e| {
                        app.state
                            .local_songs
                            .iter()
                            .find(|s| s.path == e.location)
                            .map(|s| s.name.clone())
                    })
                    .collect();
                assert_eq!(names, want, "歌单「{}」内应按 m3u8 顺序显示", n);
                assert!(app.state.message.contains(&format!("歌单「{}」", n)));
                format!("歌单:{}", n)
            }
            None => {
                let cur = app.state.dir_filter.clone();
                let label = cur.clone().unwrap_or_else(|| "全部".to_string());
                assert!(app.state.message.contains(&format!("分类：{}", label)));
                let want: Vec<String> = app
                    .state
                    .songs
                    .iter()
                    .filter(|s| cur.is_none() || app::App::in_dir(s, cur.as_deref().unwrap()))
                    .map(|s| s.name.clone())
                    .collect();
                let mut got: Vec<String> = app.state.view.iter().map(|s| s.name.clone()).collect();
                let mut want_sorted = want.clone();
                got.sort();
                want_sorted.sort();
                assert_eq!(got, want_sorted, "分类 {} 过滤后的歌不对", label);
                format!("分类:{}", label)
            }
        };
        seen.push(tag);
    }
    let mut want: Vec<String> = Vec::new();
    for d in &dirs[1..] {
        want.push(format!("分类:{}", d.clone().unwrap()));
    }
    for p in &pls {
        want.push(format!("歌单:{}", p));
    }
    want.push("分类:全部".to_string());
    assert_eq!(
        seen, want,
        "] 循环顺序：全部 → 分类树各节点 → 歌单… → 回全部"
    );

    // 现在停在「全部」（已回绕）
    assert_eq!(app.state.playlist_scope, None);
    assert_eq!(app.state.dir_filter, None);

    // 反向：[ 从「全部」先到最后一个歌单（通勤），再到前一个歌单（深夜），再到最后一个分类…
    send(&mut app, "[");
    assert_eq!(app.state.playlist_scope.as_deref(), Some("通勤"));
    let names: Vec<String> = app.state.view.iter().map(|s| s.name.clone()).collect();
    assert_eq!(names, vec!["独角.mp3", "白石溪.mp3", "迷鸟.mp3"]);
    send(&mut app, "[");
    assert_eq!(app.state.playlist_scope.as_deref(), Some("深夜"));
    let names: Vec<String> = app.state.view.iter().map(|s| s.name.clone()).collect();
    assert_eq!(names, vec!["如旧.mp3", "迷鸟.mp3"], "歌单内保持 m3u8 顺序");
    send(&mut app, "[");
    assert_eq!(app.state.playlist_scope, None);
    assert_eq!(app.state.dir_filter, dirs.last().cloned().unwrap());
    // 再 ] 回到「深夜」；在歌单里再 ] 到「通勤」
    send(&mut app, "]");
    assert_eq!(app.state.playlist_scope.as_deref(), Some("深夜"));
    send(&mut app, "]");
    assert_eq!(app.state.playlist_scope.as_deref(), Some("通勤"));
    // 在歌单里按 Esc：回曲库（保留原来的分类过滤）
    send(&mut app, "\x1b");
    assert_eq!(app.state.playlist_scope, None);
    assert_eq!(app.state.dir_filter, dirs.last().cloned().unwrap());
    assert!(app.state.message.contains("已回到曲库"));

    // 旧的 b / a / x 管理键已不存在：不该改变作用域或歌单文件
    let before: Vec<String> = app.state.playlists.iter().map(|p| p.name.clone()).collect();
    let files_before: Vec<String> = before
        .iter()
        .map(|n| std::fs::read_to_string(app.playlists_dir.join(format!("{}.m3u8", n))).unwrap())
        .collect();
    send(&mut app, "bax");
    assert_eq!(app.state.playlist_scope, None);
    let after: Vec<String> = app.state.playlists.iter().map(|p| p.name.clone()).collect();
    assert_eq!(before, after);
    for (n, b) in before.iter().zip(&files_before) {
        assert_eq!(
            &std::fs::read_to_string(app.playlists_dir.join(format!("{}.m3u8", n))).unwrap(),
            b,
            "程序不应改写歌单文件"
        );
    }
}

#[test]
fn external_edits_are_reloaded_on_cycle_and_deleted_scope_falls_back() {
    let Sample { mut app, songs } = sample("external");
    // 进入 深夜（如旧 → 迷鸟）
    let idx = app
        .state
        .playlists
        .iter()
        .position(|p| p.name == "深夜")
        .unwrap();
    app.activate_playlist(idx);
    assert_eq!(
        app.state
            .view
            .iter()
            .map(|s| s.name.clone())
            .collect::<Vec<_>>(),
        vec!["如旧.mp3", "迷鸟.mp3"]
    );
    // 程序外修改当前歌单：顺序变成 白石溪 → 迷鸟（去掉如旧、加白石溪）
    write_playlist(
        &app.playlists_dir,
        "深夜",
        &[("白石溪", &songs[2].path), ("迷鸟", &songs[0].path)],
    );
    // 程序外新增一张歌单
    write_playlist(
        &app.playlists_dir,
        "新歌单",
        &[
            ("独角", &songs[3].path),
            ("迷鸟", &songs[0].path),
            ("如旧", &songs[1].path),
        ],
    );
    // 按 ] 触发重新读盘：排序变成 ["新歌单","深夜","通勤"]；当前 scope=深夜(下标 1) → 下一项是 通勤
    send(&mut app, "]");
    assert_eq!(
        app.state
            .playlists
            .iter()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>(),
        vec!["新歌单".to_string(), "深夜".to_string(), "通勤".to_string()],
        "按 ] 时应重新读 playlists/，看到外部新增的歌单"
    );
    assert_eq!(app.state.playlist_scope.as_deref(), Some("通勤"));
    // 反向 [ 回到 深夜：内容应是外部改过的版本
    send(&mut app, "[");
    assert_eq!(app.state.playlist_scope.as_deref(), Some("深夜"));
    assert_eq!(
        app.state
            .view
            .iter()
            .map(|s| s.name.clone())
            .collect::<Vec<_>>(),
        vec!["白石溪.mp3", "迷鸟.mp3"],
        "外部编辑当前歌单后，再切回来应读到新内容"
    );
    // 外面把当前歌单删掉：再按 ] 重新读盘 → 安静退出作用域并继续走到下一个分类，不崩
    let first_dir = app.state.dirs[0].name.clone();
    std::fs::remove_file(app.playlists_dir.join("深夜.m3u8")).unwrap();
    send(&mut app, "]");
    assert_eq!(app.state.playlist_scope, None);
    assert_eq!(
        app.state
            .playlists
            .iter()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>(),
        vec!["新歌单".to_string(), "通勤".to_string()]
    );
    assert_eq!(
        app.state.dir_filter.as_deref(),
        Some(first_dir.as_str()),
        "从被删的歌单退出后应回到曲库的分类"
    );
    assert!(!app.state.view.is_empty());
    // 外面把目录清空：左栏只剩分类树，提示恢复成「分类」，按 ] 不会崩
    for p in app.state.playlists.clone() {
        std::fs::remove_file(&p.file).unwrap();
    }
    send(&mut app, "]");
    assert!(app.state.playlists.is_empty());
    let d = frame_plain(&app, 140, 30);
    assert!(!d.join("\n").contains("歌单 0 个"));
    assert!(d.last().unwrap().contains("[] 分类"));
    assert!(!d.last().unwrap().contains("分类/歌单"));
}

#[test]
fn playlist_scope_is_remembered_across_restarts_until_esc() {
    let dir = tmp("persist-scope");
    let cfg_path = dir.join("config.json");
    let songs = vec![
        song("迷鸟.mp3", "中V\\眠"),
        song("如旧.mp3", "中V\\眠"),
        song("白石溪.mp3", "中V"),
        song("独角.mp3", "日V"),
    ];
    let make_app = |persist: bool| -> App {
        let cfg = ConfigStore::new(cfg_path.clone());
        let mut a = App::new(Opts::default(), cfg);
        a.cfg.set_persist(persist);
        a.state.songs = songs.clone();
        a.state.local_songs = songs.clone();
        a.state.view = songs.clone();
        a.state.view_mode = "list".to_string();
        a.rebuild_dirs();
        a.state.sel = 0;
        a.refresh_playlists();
        a
    };
    let pls = dir.join("playlists");
    write_playlist(
        &pls,
        "深夜",
        &[("如旧", &songs[1].path), ("迷鸟", &songs[0].path)],
    );
    write_playlist(
        &pls,
        "通勤",
        &[("独角", &songs[3].path), ("迷鸟", &songs[0].path)],
    );

    // 会话 1：用 ] 一路走到 深夜（全部 → 各分类 → 第一张歌单 深夜）；每次切换都立刻写盘
    let mut app = make_app(true);
    app.cfg.load();
    let mut guard = 0;
    while app.state.playlist_scope.as_deref() != Some("深夜") && guard < 20 {
        send(&mut app, "]");
        guard += 1;
    }
    assert_eq!(app.state.playlist_scope.as_deref(), Some("深夜"));
    assert_eq!(
        app.state
            .view
            .iter()
            .map(|s| s.name.clone())
            .collect::<Vec<_>>(),
        vec!["如旧.mp3", "迷鸟.mp3"]
    );
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&cfg_path).unwrap()).unwrap();
    assert_eq!(
        v["playlist"], "深夜",
        "按 ] 进入歌单后应写进 config.playlist: {}",
        v
    );

    // 会话 2（模拟重启）：读配置 → merge → refresh → restore
    let mut app2 = make_app(false);
    let map = app2.cfg.load();
    cli::merge_config_into_opts(&mut app2.opts, &mut app2.state, &map);
    app2.refresh_playlists();
    let saved = map
        .get("playlist")
        .and_then(|v| v.as_str())
        .expect("config 里应有 playlist");
    assert!(app2.restore_playlist_scope(saved));
    assert_eq!(app2.state.playlist_scope.as_deref(), Some("深夜"));
    assert_eq!(
        app2.state
            .view
            .iter()
            .map(|s| s.name.clone())
            .collect::<Vec<_>>(),
        vec!["如旧.mp3", "迷鸟.mp3"],
        "恢复后的歌单顺序应保持 m3u8 顺序"
    );
    assert!(app2.state.message.contains("已恢复上次的歌单"));
    let frame = frame_plain(&app2, 140, 30).join("\n");
    assert!(
        frame.contains("♪ 歌单") && frame.contains("深夜"),
        "{}",
        frame
    );
    assert!(
        frame.contains("歌单 2 个") && frame.contains("全部 4"),
        "左栏应上下两块都在：{}",
        frame
    );

    // Esc 回曲库：作用域清空并落盘 null；下次启动不再进歌单
    app2.cfg.set_persist(true);
    send(&mut app2, "\x1b");
    assert!(app2.state.playlist_scope.is_none());
    assert!(app2.state.message.contains("已回到曲库"));
    assert!(app2.save_play_state(true));
    let v2: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&cfg_path).unwrap()).unwrap();
    assert!(v2["playlist"].is_null(), "回曲库后应清掉 playlist: {}", v2);
    let mut app3 = make_app(false);
    let map3 = app3.cfg.load();
    cli::merge_config_into_opts(&mut app3.opts, &mut app3.state, &map3);
    app3.refresh_playlists();
    assert!(map3.get("playlist").map(|v| v.is_null()).unwrap_or(true));
    assert!(app3.state.playlist_scope.is_none());

    // 歌单被外面删了：恢复失败、安静留在曲库
    std::fs::remove_file(pls.join("深夜.m3u8")).unwrap();
    let mut app4 = make_app(false);
    app4.refresh_playlists();
    assert!(!app4.restore_playlist_scope("深夜"));
    assert!(app4.state.playlist_scope.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn playlist_entries_missing_remote_and_read_only() {
    let songs = vec![song("迷鸟.mp3", "中V\\眠"), song("如旧.mp3", "中V\\眠")];
    let mut app = app_with("mixed", songs.clone());
    let remote = remote_song("日V/远方.flac");
    app.state.remote_songs = vec![remote.clone()];
    let dir = app.playlists_dir.clone();
    let remote_loc = format!(
        "{}{}",
        playlists::REMOTE_PREFIX,
        playlists::percent_encode(&remote.rel_path)
    );
    let file = write_playlist(
        &dir,
        "混合",
        &[
            ("迷鸟", &songs[0].path),
            ("远方", &remote_loc),
            ("不存在的歌", "D:\\Music\\不存在.mp3"),
        ],
    );
    let before = std::fs::read_to_string(&file).unwrap();
    app.refresh_playlists();
    let idx = app
        .state
        .playlists
        .iter()
        .position(|p| p.name == "混合")
        .unwrap();
    app.activate_playlist(idx);
    assert_eq!(app.state.playlist_scope.as_deref(), Some("混合"));
    let names: Vec<String> = app.state.view.iter().map(|s| s.name.clone()).collect();
    assert_eq!(
        names,
        vec!["迷鸟.mp3", "远方.flac"],
        "本地 + 远程按 m3u8 顺序解析"
    );
    assert!(
        app.state.view[1].url.is_some(),
        "远程条目应还原成带 url 的 Song"
    );
    assert!(
        app.state.message.contains("2 首") && app.state.message.contains("1 首找不到"),
        "应有缺失计数：{}",
        app.state.message
    );
    // 文件是只读的：条数按 m3u8 条目算（3），内容一字不动；找不到的条目原样留在文件里
    let d = frame_plain(&app, 140, 30);
    let j = d.join("\n");
    assert!(j.contains("混合 3 首"), "{}", j);
    assert!(j.contains("歌单 · 混合 · 2 首"), "{}", j);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        before,
        "程序不应改写歌单文件"
    );
    // 退出再进，文件仍原样（不因 missing 被重写/清掉）
    send(&mut app, "\x1b");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    assert_eq!(app.state.playlist_scope, None);
}

#[test]
fn playlist_sidebar_layout_is_sane_across_widths_and_long_lists() {
    // 20 张歌单（含长名字）压测：窗口化、不超宽、不超行
    let songs = vec![song("迷鸟.mp3", "中V\\眠"), song("如旧.mp3", "中V\\眠")];
    let mut app = app_with("sane", songs.clone());
    let dir = app.playlists_dir.clone();
    for i in 1..=20 {
        write_playlist(
            &dir,
            &format!("歌单{:02}", i),
            &[("迷鸟", &songs[0].path), ("如旧", &songs[1].path)],
        );
    }
    write_playlist(
        &dir,
        "一个名字特别特别特别特别特别特别长的歌单用来测试截断",
        &[("如旧", &songs[1].path)],
    );
    app.refresh_playlists();
    assert_eq!(app.state.playlists.len(), 21);
    let idx16 = app
        .state
        .playlists
        .iter()
        .position(|p| p.name == "歌单16")
        .unwrap();

    for cols in [140usize, 100, 80, 76, 70, 60, 56, 40, 20] {
        for rows in [30usize, 24, 20, 18, 10] {
            // 曲库视图
            app.state.playlist_scope = None;
            let f = render::render_lines(&app.state, None, &app.opts, cols, rows, 1_000);
            assert_eq!(f.lines.len(), rows, "library {}x{} 行数", cols, rows);
            for l in &f.lines {
                assert!(
                    ui::width(&ui::strip_ansi(l)) <= cols,
                    "library {}x{} 超宽：{:?}",
                    cols,
                    rows,
                    ui::strip_ansi(l)
                );
            }
            // 歌单作用域（当前第 16 张，窗口应围绕它）
            app.activate_playlist(idx16);
            let f = render::render_lines(&app.state, None, &app.opts, cols, rows, 1_000);
            assert_eq!(f.lines.len(), rows, "scope {}x{} 行数", cols, rows);
            for l in &f.lines {
                assert!(
                    ui::width(&ui::strip_ansi(l)) <= cols,
                    "scope {}x{} 超宽：{:?}",
                    cols,
                    rows,
                    ui::strip_ansi(l)
                );
            }
        }
    }
    // 140x30 歌单视图：标题反映窗口位置（当前第 16 / 21）
    app.activate_playlist(idx16);
    let d = frame_plain(&app, 140, 30);
    let j = d.join("\n");
    assert!(
        j.contains("歌单 21 个 · 17/21"),
        "窗口标题应显示当前/总数：\n{}",
        j
    );
    assert!(j.contains("歌单16 2 首"), "{}", j);
    assert!(j.contains("全部 2"), "分类树仍显示：{}", j);
    // 长名字被截断但行不超宽，且仍能看出有「首」
    let raw = frame_raw(&app, 140, 30);
    assert!(raw.iter().any(|l| l.contains("歌单 21 个")));
    // 歌单为 0 时左栏没有歌单区，也没有 分类/歌单 提示
    app.state.playlists.clear();
    app.state.playlist_scope = None;
    let d0 = frame_plain(&app, 140, 30);
    assert!(!d0.join("\n").contains("歌单 "));
    assert!(d0.last().unwrap().contains("[] 分类"));
    assert!(!d0.last().unwrap().contains("分类/歌单"));
}
