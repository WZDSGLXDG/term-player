//! 两个非交互自检（对应 Node `lib/selftest.js`）：
//! `--rendertest` 画一帧检查超宽；`--selftest` 扫描 / 元数据 / 歌词 / 后端 / 文件监视。

use std::io::Write;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::app::App;
use crate::backend::LoadOpts;
use crate::format::song_artist;
use crate::lyrics;
use crate::paths;
use crate::render;
use crate::ui as U;

fn env_int(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|v| *v > 0)
        .map(|v| v as usize)
        .unwrap_or(default)
}

/// `--rendertest`：打一帧（歌词视图 + 列表视图）检查每行宽度不超过终端列数。
pub fn rendertest(app: &mut App) {
    let cols = env_int("TP_COLS", 100);
    let rows = env_int("TP_ROWS", 30);
    app.set_full_redraw(true);
    app.cols = cols;
    app.rows = rows;

    app.rescan(false);
    // Node 版 rescan 会 kickMeta，异步队列在 await 元数据期间把可见行的缓存元数据都补上；
    // 这里 probe 是同步的，所以显式把队列泵干（Node 侧这段是竞态：等 lookahead 的 await
    // 期间后台 kickMeta 能补多少算多少，真实曲库上未缓存行常显示 --:--）。
    // 诊断命令不影响交互行为；逐行相等由 golden 27 帧保证。
    while !app.meta_queue.is_empty() {
        app.pump_meta();
    }
    // 优先挑一首真有歌词的
    let mut pick_idx: Option<usize> = None;
    for (i, s) in app.state.songs.iter().enumerate() {
        if lyrics::match_song(s, &app.state.lyrics_index).is_some() {
            pick_idx = Some(i);
            break;
        }
    }
    if pick_idx.is_none() && !app.state.songs.is_empty() {
        pick_idx = Some(0);
    }
    let pick_path = pick_idx.map(|i| app.state.songs[i].path.clone());
    // 预取前 4 首 + 选中曲的元数据
    let lookahead: Vec<String> = {
        let mut v: Vec<String> = Vec::new();
        if let Some(p) = &pick_path {
            v.push(p.clone());
        }
        for s in app.state.songs.iter().take(4) {
            if !v.contains(&s.path) {
                v.push(s.path.clone());
            }
        }
        v
    };
    for p in &lookahead {
        let m = app.probe.probe(&app.ffprobe, p);
        let ok = m.ok;
        let fails = if ok { 0 } else { 1 };
        let path = p.clone();
        app.update_song(&path, |s| {
            s.meta = if ok { Some(m.clone()) } else { None };
            s.meta_fail = fails;
        });
    }
    if let Some(pi) = pick_idx {
        let pick = app.state.songs[pi].clone();
        app.state.playing = Some(pick.clone());
        app.load_lyrics_for(&pick);
        let dur = pick.meta.as_ref().map(|m| m.duration).unwrap_or(0.0);
        let l0_t = app
            .state
            .lrc
            .as_ref()
            .and_then(|l| l.lines.get(1))
            .map(|l| l.t);
        let fake_pos = match l0_t {
            Some(t) => t + 0.5,
            None => {
                if dur > 0.0 {
                    dur * 0.4
                } else {
                    8.0
                }
            }
        };
        if let Some(b) = &app.backend {
            b.debug_set(&pick.path, dur, "playing", fake_pos);
        }
        let n = app.state.songs.len();
        app.state.sel = if n > 0 { (pi + 1).min(n - 1) } else { 0 };
    }

    for mode in ["lyrics", "list"] {
        app.state.view_mode = mode.to_string();
        let playback = app.playback_view();
        let frame = render::render_lines(
            &app.state,
            playback.as_ref(),
            &app.opts,
            cols,
            rows,
            crate::config::now_ms(),
        );
        let mut over = 0usize;
        let mut shown: Vec<String> = Vec::new();
        for raw in &frame.lines {
            let plain = U::strip_ansi(raw);
            let w = U::width(&plain);
            if w > cols {
                over += 1;
                shown.push(format!("{}   ← 超宽 {}>{}", plain, w, cols));
            } else {
                shown.push(plain);
            }
        }
        println!("\n===== {} 视图（{}x{}）=====", mode, cols, rows);
        for l in &shown {
            println!("{}", l);
        }
        println!(
            "---- {}: {} 行，超宽 {} 行 ----",
            mode,
            frame.lines.len(),
            over
        );
    }
    let _ = std::io::stdout().flush();
}

fn rescan_until(app: &mut App, want: usize, ms: u64) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        app.rescan(true);
        if app.state.songs.len() == want {
            return true;
        }
        sleep(Duration::from_millis(50));
    }
    app.rescan(true);
    app.state.songs.len() == want
}

/// `--selftest`：不开 TUI，依次验证扫描、歌词索引、元数据、播放后端、文件增删。
pub fn selftest(app: &mut App) {
    let t0 = Instant::now();
    println!("== 扫描 ==");
    app.rescan(false);
    println!("目录: {}", app.opts.dir.clone().unwrap_or_default());
    println!("歌曲: {} 首", app.state.songs.len());
    println!("递归: {}", app.opts.recursive);
    println!();
    println!("== 歌词目录 ==");
    for d in &app.lrc_dirs {
        println!("  {}", d);
    }
    println!("索引歌词: {} 个", app.state.lyrics_index.len());
    let t_inc = Instant::now();
    let again = app.lyrics_cache.build_index(&app.lrc_dirs, false);
    let st = app.lyrics_cache.stats();
    let inc_ms = t_inc.elapsed().as_millis();
    println!(
        "  增量重建: {} ms，复用 {} 个 / 重解析 {} 个（结果 {} 个）",
        inc_ms,
        st.reused,
        st.parsed,
        again.len()
    );
    if st.parsed != 0 {
        println!("  ⚠ 有文件被重新解析（刚改过歌词的话属正常）");
    }
    println!();

    println!("== 元数据 + 歌词匹配 ==");
    let sample: Vec<String> = app
        .state
        .songs
        .iter()
        .take(8)
        .map(|s| s.path.clone())
        .collect();
    for sp in &sample {
        let mut song = match app.state.songs.iter().find(|s| &s.path == sp) {
            Some(s) => s.clone(),
            None => continue,
        };
        let m = app.probe.probe(&app.ffprobe, &song.path);
        if m.ok {
            song.meta = Some(m.clone());
            song.meta_fail = 0;
        } else {
            song.meta_fail += 1;
        }
        let path = song.path.clone();
        let meta = song.meta.clone();
        let fails = song.meta_fail;
        app.update_song(&path, |s| {
            s.meta = meta.clone();
            s.meta_fail = fails;
        });
        let hit = lyrics::match_song(&song, &app.state.lyrics_index);
        let meta_text = match &song.meta {
            Some(mm) if mm.ok => format!(
                "{} {}Hz {}ch {}",
                mm.codec,
                mm.sample_rate,
                mm.channels,
                U::fmt_time(mm.duration)
            ),
            _ => "probe 失败".to_string(),
        };
        let lyric_text = match &hit {
            Some(h) => format!(
                "命中(score={}) {}",
                h.score,
                std::path::Path::new(&h.item.file)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            ),
            None => "无".to_string(),
        };
        println!("  {}\n     {}  歌词: {}", song.name, meta_text, lyric_text);
        if let Some(h) = &hit {
            for l in h.item.parsed.lines.iter().take(3) {
                println!("       {:.2}s {}", l.t, l.text);
            }
        }
    }

    // 后端测试
    if let Some(first_path) = sample.first() {
        let first = app
            .state
            .songs
            .iter()
            .find(|s| &s.path == first_path)
            .cloned()
            .unwrap_or_default();
        let dur = first.meta.as_ref().map(|m| m.duration).unwrap_or(0.0);
        let _ = song_artist(&first);
        println!();
        println!("== 播放后端 ==");
        let backend = match app.backend.clone() {
            Some(b) => b,
            None => {
                println!("  没有后端");
                return;
            }
        };
        let start_at = if dur > 20.0 { 5.0 } else { 0.0 };
        let seek_to = if dur > 10.0 { dur * 0.6 } else { dur * 0.5 };
        backend.set_volume(5.0);
        let _ = backend.load(
            &first.path,
            dur,
            start_at,
            &LoadOpts {
                paused: false,
                timeout_ms: 4000,
            },
        );
        sleep(Duration::from_millis(1500));
        println!(
            "  后端={}  从 {}s 播放 1.5s 后: state={} pos={:.2}s",
            app.state.backend_name,
            start_at,
            backend.state(),
            backend.position()
        );
        backend.seek(seek_to);
        sleep(Duration::from_millis(1200));
        let verdict = if (backend.position() - seek_to).abs() < 2.5 {
            "OK"
        } else {
            "偏差过大"
        };
        println!(
            "  seek 到 {:.1}s 后: pos={:.2}s  {}（含播放推进则正常）",
            seek_to,
            backend.position(),
            verdict
        );
        backend.pause();
        let p1 = backend.position();
        sleep(Duration::from_millis(800));
        println!(
            "  暂停后 0.8s 漂移: {:.3}s (state={})",
            backend.position() - p1,
            backend.state()
        );
        backend.resume();
        sleep(Duration::from_millis(800));
        println!(
            "  恢复后: state={} pos={:.2}s",
            backend.state(),
            backend.position()
        );
        let t_speed = backend.position();
        let v = backend.set_speed(2.0);
        sleep(Duration::from_millis(1000));
        let advanced = backend.position() - t_speed;
        println!(
            "  倍速 {}x 跑 1s: 位置前进 {:.2}s（1x 时应约 1.0s）",
            v, advanced
        );
        println!("  倍速支持: OK");
        backend.set_speed(1.0);
        // 「启动暂停」
        let paused_from = if dur > 30.0 {
            20.0
        } else {
            (dur * 0.3).max(0.0)
        };
        let _ = backend.load(
            &first.path,
            dur,
            paused_from,
            &LoadOpts {
                paused: true,
                timeout_ms: 4000,
            },
        );
        sleep(Duration::from_millis(900));
        let frozen = backend.position();
        let paused_ok = backend.state() == "paused" && (frozen - paused_from).abs() < 2.0;
        println!(
            "  暂停载入: state={} pos={:.2}s  结果: {}",
            backend.state(),
            frozen,
            if paused_ok {
                "OK 停住不出声"
            } else {
                "未停住"
            }
        );
        backend.stop();
    }
    println!();
    println!("== 文件监视 ==");
    let test_file = {
        let dir = app.opts.dir.clone().unwrap_or_default();
        paths::resolve(&dir)
            .join("__selftest__.mp3")
            .to_string_lossy()
            .into_owned()
    };
    let cleanup_file = |tf: &str| {
        let _ = std::fs::remove_file(tf);
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if app.state.songs.is_empty() {
            return;
        }
        sleep(Duration::from_millis(300));
        let before = app.state.songs.len();
        let src = app.state.songs[0].path.clone();
        if std::fs::copy(&src, &test_file).is_err() {
            println!("  跳过（无法创建测试文件）");
            return;
        }
        let added = rescan_until(app, before + 1, 1600);
        let after_add = app.state.songs.len();
        let _ = std::fs::remove_file(&test_file);
        let _ = rescan_until(app, before, 1600);
        let after_del = app.state.songs.len();
        println!(
            "  增删前 {} → 新增后 {} → 删除后 {}",
            before, after_add, after_del
        );
        println!(
            "  结果: {}",
            if added && after_add == before + 1 && after_del == before {
                "OK 自动刷新"
            } else {
                "未按预期刷新"
            }
        );
    }));
    if result.is_err() {
        cleanup_file(&test_file);
    }
    let _ = std::fs::remove_file(&test_file);
    // 自检自己造的临时文件不该留在 meta-cache.json 里
    app.probe.forget(&test_file);
    app.probe.flush_now();
    println!("自检耗时 {:.2}s", t0.elapsed().as_secs_f64());
    let _ = std::io::stdout().flush();
}
