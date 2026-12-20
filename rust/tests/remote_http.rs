//! 远程库 HTTP 往返测试（本地 stub 服务器，对应 Node 「远程库 song 形状」与
//! share-music 联调路径：/api/list 递归、/api/lyrics 200/404、401 报错）。

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use tp::library::compare_zh;
use tp::remote::{fetch_text, scan_list, ScanOpts};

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
                    // Windows 上 accept() 出来的套接字继承监听套接字的非阻塞模式，
                    // 先切回阻塞，避免读到 WouldBlock 把请求当成空请求处理。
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

#[test]
fn scan_list_fetches_recursively_and_builds_urls() {
    let root = r#"{"files":[{"path":"a.mp3","name":"a.mp3","size":5}],"dirs":[{"path":"日V"},{"path":"中V"}]}"#;
    let jp = r#"{"files":[{"path":"日V/b.flac","name":"b.flac","size":10}],"dirs":[]}"#;
    let cn =
        r#"{"files":[{"path":"中V/c.mp3","name":"c.mp3","size":20}],"dirs":[{"path":"中V/眠"}]}"#;
    let sleep = r#"{"files":[{"path":"中V/眠/d.flac","name":"d.flac","size":30}],"dirs":[]}"#;
    let stub = start_stub(vec![
        ("/api/list?t=tok", 200, root),
        ("/api/list?t=tok&path=%E6%97%A5V", 200, jp),
        ("/api/list?t=tok&path=%E4%B8%ADV", 200, cn),
        ("/api/list?t=tok&path=%E4%B8%ADV%2F%E7%9C%A0", 200, sleep),
    ]);
    let opts = ScanOpts::new(&stub.base, "tok", true, 96);
    let songs = scan_list(&opts).expect("scan_list");
    let paths: Vec<&str> = songs.iter().map(|s| s.path.as_str()).collect();
    assert_eq!(paths.len(), 4);
    assert!(paths.contains(&"remote:/a.mp3"));
    assert!(paths.contains(&"remote:/日V/b.flac"));
    assert!(paths.contains(&"remote:/中V/c.mp3"));
    assert!(paths.contains(&"remote:/中V/眠/d.flac"));
    // 中V 下的文件在非根目录：rel_dir 应该是「中V」，歌词 URL 带编码后的路径
    let c = songs.iter().find(|s| s.name == "c.mp3").unwrap();
    assert_eq!(c.rel_dir, "中V");
    assert_eq!(c.base, "c");
    assert_eq!(c.ext, ".mp3");
    assert_eq!(c.size, 20);
    assert!(c.url.as_ref().unwrap().contains("mp3=1&br=96&t=tok"));
    let d = songs.iter().find(|s| s.name == "d.flac").unwrap();
    assert!(d
        .lyric_url
        .as_ref()
        .unwrap()
        .contains("/api/lyrics?path=%E4%B8%ADV%2F%E7%9C%A0%2Fd.flac&t=tok"));
    // 与 Node 一致：中文路径按拼音排序（compare_zh 全序）
    for w in songs.windows(2) {
        assert!(
            compare_zh(&w[0].path, &w[1].path) != std::cmp::Ordering::Greater,
            "{:?} 应排在 {:?} 前",
            w[0].path,
            w[1].path
        );
    }
}

#[test]
fn scan_list_reports_http_error_for_bad_token() {
    let stub = start_stub(vec![("/api/list?t=bad", 401, "unauthorized")]);
    let opts = ScanOpts::new(&stub.base, "bad", true, 0);
    let err = scan_list(&opts).unwrap_err();
    assert!(err.starts_with("远程库返回 401"), "err = {}", err);
    assert!(err.contains("unauthorized"));
    // 未给 token / base 的本地校验
    assert_eq!(
        scan_list(&ScanOpts::new("", "t", true, 0)).unwrap_err(),
        "没有远程地址"
    );
    assert_eq!(
        scan_list(&ScanOpts::new("http://x", "", true, 0)).unwrap_err(),
        "没有远程 token"
    );
}

#[test]
fn fetch_text_handles_200_404_and_other_errors() {
    let stub = start_stub(vec![
        (
            "/api/lyrics?path=a&t=tok",
            200,
            "[00:01.00]你好\n[00:02.00]world\n",
        ),
        ("/api/lyrics?path=b&t=tok", 404, "no lyric"),
        ("/api/lyrics?path=c&t=tok", 500, "boom"),
    ]);
    let ok = fetch_text(&format!("{}/api/lyrics?path=a&t=tok", stub.base)).unwrap();
    assert_eq!(ok, Some("[00:01.00]你好\n[00:02.00]world\n".to_string()));
    assert_eq!(
        fetch_text(&format!("{}/api/lyrics?path=b&t=tok", stub.base)).unwrap(),
        None
    );
    let err = fetch_text(&format!("{}/api/lyrics?path=c&t=tok", stub.base)).unwrap_err();
    assert_eq!(err, "歌词请求返回 500");
}
