//! App 层远程库流程测试（本地 stub HTTP 服务器）：
//! 对应 Node `test/run-tests.js` 的「本地/远程切换」「远程库 song 形状」
//! 「远程库没有歌词时别说『没有找到歌词文件』」区块。

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use tp::app::App;
use tp::config::ConfigStore;
use tp::library::Song;
use tp::state::Opts;

struct Stub {
    base: String,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// routes: (请求行里的目标, HTTP 状态码, 响应体)。未知目标返回 404。
fn start_stub(routes: Vec<(&'static str, u16, &'static str)>) -> Stub {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let handle = thread::spawn(move || {
        while !stop2.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut st, _)) => {
                    // Windows 上 accept() 出来的套接字会继承监听套接字的非阻塞模式，
                    // 必须先切回阻塞，否则读到 WouldBlock 后当空请求回 404，把客户端连接 RST 掉。
                    st.set_nonblocking(false).unwrap();
                    let _ = st.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut buf = [0u8; 4096];
                    let mut n = 0;
                    while n < buf.len() {
                        let k = st.read(&mut buf[n..]).unwrap_or(0);
                        if k == 0 {
                            break;
                        }
                        n += k;
                        if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let target = req
                        .lines()
                        .next()
                        .and_then(|l| l.split(' ').nth(1))
                        .unwrap_or("");
                    let (status, body) = routes
                        .iter()
                        .find(|(p, _, _)| *p == target)
                        .map(|(_, s, b)| (*s, *b))
                        .unwrap_or((404, "not found"));
                    let resp = format!(
                        "HTTP/1.1 {} X\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        status,
                        body.len(),
                        body
                    );
                    let _ = st.write_all(resp.as_bytes());
                    let _ = st.flush();
                    // Windows：发完立刻 close 会把还没被客户端读完的数据 RST 掉（os error 10053）。
                    // 先半关闭写端，等客户端读完关闭（或短暂超时）再放手，避免竞态性连接中止。
                    let _ = st.shutdown(std::net::Shutdown::Write);
                    let _ = st.set_read_timeout(Some(Duration::from_millis(500)));
                    let mut drain = [0u8; 64];
                    for _ in 0..8 {
                        match st.read(&mut drain) {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {}
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });
    Stub {
        base: format!("http://{}", addr),
        stop,
        handle: Some(handle),
    }
}

fn tmp(tag: &str) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    p.push(format!(
        "tp-rs-remote-app-{}-{}-{}",
        tag,
        std::process::id(),
        nanos
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn local_song() -> Song {
    Song {
        path: "C:/x/local.mp3".to_string(),
        base: "local".to_string(),
        name: "local.mp3".to_string(),
        ext: ".mp3".to_string(),
        rel_path: "local.mp3".to_string(),
        size: 1,
        mtime: 1.0,
        ..Default::default()
    }
}

fn sleep_dir() -> String {
    ["中V", "眠"].join(std::path::MAIN_SEPARATOR_STR)
}

fn wait_ms(ms: u64) {
    thread::sleep(Duration::from_millis(ms));
}

const ROUTES: &[(&str, u16, &str)] = &[
    (
        "/api/list?t=tok",
        200,
        r#"{"files":[{"path":"a.mp3","name":"a.mp3","size":5}],"dirs":[{"path":"日V"},{"path":"中V"}]}"#,
    ),
    (
        "/api/list?t=tok&path=%E6%97%A5V",
        200,
        r#"{"files":[{"path":"日V/b.flac","name":"b.flac","size":10}],"dirs":[]}"#,
    ),
    (
        "/api/list?t=tok&path=%E4%B8%ADV",
        200,
        r#"{"files":[{"path":"中V/c.flac","name":"c.flac","size":20}],"dirs":[{"path":"中V/眠"}]}"#,
    ),
    (
        "/api/list?t=tok&path=%E4%B8%ADV%2F%E7%9C%A0",
        200,
        r#"{"files":[{"path":"中V/眠/d.flac","name":"d.flac","size":30}],"dirs":[]}"#,
    ),
    (
        "/api/lyrics?path=%E4%B8%ADV%2Fc.flac&t=tok",
        200,
        "[00:01.00]你好\n[00:02.00]world\n",
    ),
];

#[test]
fn lazy_remote_load_then_switch_library_and_lyrics() {
    let stub = start_stub(ROUTES.to_vec());
    let root = tmp("lazy");
    let opts = Opts {
        remote: Some(stub.base.clone()),
        remote_token: Some("tok".to_string()),
        ..Default::default()
    };
    let mut app = App::new(opts, ConfigStore::new(root.join("config.json")));
    app.cfg.set_persist(false);
    app.state.songs = vec![local_song()];
    app.state.local_songs = vec![local_song()];
    app.rebuild_dirs();
    app.apply_filter();
    app.state.sel = 0;
    assert_eq!(app.state.lib, "local");
    assert!(app.state.remote_songs.is_empty());

    // 第一次 r：远程库为空 → 不切库，只发起后台扫描
    app.handle_key("r");
    assert!(app.state.remote_loading, "应进入远程库加载中");
    assert_eq!(app.state.lib, "local", "加载完成前不应切走");
    assert_eq!(app.state.message, "正在连接远程库…");
    // 加载中再按 r → 只提示等待，不重复请求
    app.handle_key("r");
    assert_eq!(app.state.message, "远程库还在连，稍等一下…");
    assert!(app.state.remote_loading);

    // 后台扫描完成：先写入 remote_songs，因为 announce=true 再 switch_lib() 切过去
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && app.state.remote_loading {
        app.poll_remote();
        wait_ms(5);
    }
    assert!(!app.state.remote_loading, "远程扫描应在 5 秒内完成");
    assert_eq!(app.state.lib, "remote");
    assert_eq!(app.state.songs.len(), 4);
    assert_eq!(app.state.remote_songs.len(), 4);
    assert_eq!(app.state.message, "已切到远程库（4 首）");
    // 分类树：根目录文件进「(根目录)」桶且排最前，其后拼音排序 + 父子相邻（日V < 中V < 中V\眠）
    let names: Vec<&str> = app.state.dirs.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            tp::library::ROOT_DIR_NAME,
            "日V",
            "中V",
            sleep_dir().as_str()
        ]
    );
    // 目录顺序：中V 在前，中V\眠 紧随父目录
    let remote = app.state.remote_songs.clone();
    let c = remote.iter().find(|s| s.name == "c.flac").unwrap();
    assert!(c.url.as_deref().unwrap().contains("/media?path="));
    assert!(c.url.as_deref().unwrap().contains("mp3=1&t=tok"));
    assert!(c
        .lyric_url
        .as_deref()
        .unwrap()
        .contains("/api/lyrics?path="));

    // 远程歌词：200 → 解析成 2 行并写入缓存
    app.state.playing = Some(c.clone());
    app.state.lrc = None;
    app.load_lyrics_for(c);
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && app.state.lrc.is_none() {
        app.poll_lyrics();
        wait_ms(5);
    }
    let lrc = app
        .state
        .lrc
        .as_ref()
        .unwrap_or_else(|| panic!("远程歌词应已加载，message = {:?}", app.state.message));
    assert_eq!(lrc.lines.len(), 2);
    assert_eq!(lrc.lines[0].text, "你好");
    assert_eq!(lrc.lines[1].text, "world");
    assert_eq!(lrc.score, 100);
    assert!(lrc.file.is_none());
    assert!(app.remote_lyrics.contains_key(&c.path));

    // 再取一次走缓存（无待收请求）
    app.state.lrc = None;
    app.load_lyrics_for(c);
    assert_eq!(app.state.lrc.as_ref().unwrap().lines.len(), 2);
    assert!(app.pending_lyrics.is_empty());

    // 404 歌词：结果缓存为 None，界面显示「远程库没有歌词」而不是「没有找到歌词文件」
    let a = remote.iter().find(|s| s.name == "a.mp3").unwrap();
    app.state.playing = Some(a.clone());
    app.state.lrc = None;
    app.load_lyrics_for(a);
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !app.pending_lyrics.is_empty() {
        app.poll_lyrics();
        wait_ms(5);
    }
    assert!(app.state.lrc.is_none());
    assert!(
        matches!(app.remote_lyrics.get(&a.path), Some(None)),
        "message = {:?}, keys = {:?}",
        app.state.message,
        app.remote_lyrics.keys().collect::<Vec<_>>()
    );
    let frame = tp::render::render_lines(&app.state, None, &app.opts, 100, 30, 0);
    let all = frame.lines.join("\n");
    assert!(all.contains("远程库没有歌词"), "应提示远程库没有歌词");
    assert!(
        !all.contains("没有找到歌词文件"),
        "远程歌不应提示本地没有歌词文件"
    );

    // r：切回本地库，分类只剩本地根目录，不触网
    app.handle_key("r");
    assert_eq!(app.state.lib, "local");
    assert_eq!(app.state.songs.len(), 1);
    assert!(!app.state.remote_loading);
    assert_eq!(app.state.message, "已切回本地库（1 首）");
    // r：再切回远程库立即生效（不重新扫描）
    app.handle_key("r");
    assert_eq!(app.state.lib, "remote");
    assert_eq!(app.state.songs.len(), 4);
    assert!(!app.state.remote_loading);
    assert_eq!(app.state.message, "已切到远程库（4 首）");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn switch_without_remote_config_and_missing_token_messages() {
    // 没配置远程：r 只提示，不加载
    let root = tmp("noremote");
    let mut app = App::new(Opts::default(), ConfigStore::new(root.join("config.json")));
    app.cfg.set_persist(false);
    app.handle_key("r");
    assert_eq!(
        app.state.message,
        "没有配置远程库（用 tp --set-remote <地址> 设置）"
    );
    assert!(!app.state.remote_loading);

    // 配了地址但没 token：后台扫描报错，不切库，提示连不上
    let stub = start_stub(ROUTES.to_vec());
    let root2 = tmp("notoken");
    let opts = Opts {
        remote: Some(stub.base.clone()),
        remote_token: None,
        ..Default::default()
    };
    let mut app = App::new(opts, ConfigStore::new(root2.join("config.json")));
    app.cfg.set_persist(false);
    app.state.songs = vec![local_song()];
    app.state.local_songs = vec![local_song()];
    app.handle_key("r");
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && app.state.remote_loading {
        app.poll_remote();
        wait_ms(5);
    }
    assert!(!app.state.remote_loading);
    assert_eq!(app.state.lib, "local");
    assert!(
        app.state.message.starts_with("连不上远程库："),
        "message = {}",
        app.state.message
    );
    assert!(
        app.state.message.contains("没有远程 token"),
        "message = {}",
        app.state.message
    );
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&root2);
}

#[test]
fn silent_remote_failure_is_shown_as_message_not_raw_stderr() {
    // 回归：启动时静默预取远程库失败（例如 share-music 没开/Tailscale 断 → 502/超时）曾经走 eprintln，
    // 在备用屏里裸写会把整屏顶滚，随后差分重绘按旧坐标覆盖 → 出现两行进度条、列表错位的残影。
    let stub = start_stub(vec![("/api/list?t=tok", 502, "bad gateway")]);
    let root = tmp("silent-fail");
    let opts = Opts {
        remote: Some(stub.base.clone()),
        remote_token: Some("tok".to_string()),
        ..Default::default()
    };
    let mut app = App::new(opts, ConfigStore::new(root.join("config.json")));
    app.cfg.set_persist(false);
    app.state.songs = vec![local_song()];
    app.state.local_songs = vec![local_song()];
    app.rebuild_dirs();
    app.apply_filter();
    app.state.message.clear();
    app.state.message_at = 0;
    app.state.dirty = false;

    assert!(app.load_remote_library(false), "应发起后台预取");
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && app.state.remote_loading {
        app.poll_remote();
        wait_ms(5);
    }
    assert!(!app.state.remote_loading, "预取应在 5 秒内结束");
    assert!(app.state.remote_songs.is_empty());
    assert_eq!(app.state.lib, "local", "预取失败不应切走本地库");
    assert!(
        app.state.message.starts_with("连不上远程库："),
        "失败应写到顶部消息（TUI 安全），实际 message={:?}",
        app.state.message
    );
    assert!(
        app.state.message.contains("502"),
        "message={:?}",
        app.state.message
    );
    assert!(app.state.dirty, "提示应触发一次重绘");
    assert!(app.state.message_at > 0);
    let _ = root;
}
