//! 命令行入口与启动流程：参数解析（`parse_args`）、配置合并（`merge_config_into_opts`）、
//! 帮助/一次性选项（`--show-config` / `--set-dir` / `--set-remote` / `--forget` / `--help`）与 `run_main`。
//! 运行时状态机在 app.rs；这里只负责把命令行/配置文件翻译成 Opts/State 并把 App 跑起来。

use std::io::IsTerminal;
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::app::{App, PLAY_MODES};
use crate::backend::{find_mpv, BackendOpts, MpvBackend};
use crate::config::{self, ConfigStore};
use crate::eq::{self, EqState};
use crate::paths;
use crate::state::{Opts, Resume, State};
use crate::ui as U;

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
