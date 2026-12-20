//! 联调示例：对真实 share-music 跑一次远程库扫描 + 歌词抓取。
//! 用法（PowerShell）：
//!   $env:TP_REMOTE_BASE='https://star.tail055963.ts.net:8443';
//!   $env:TP_REMOTE_TOKEN='<token>';
//!   cargo run --example remote_e2e
//! 错误沿用 Node 远程客户端的分支（401/403/超时等）。

use tp::remote::{fetch_text, scan_list, ScanOpts};

fn main() {
    let base = std::env::var("TP_REMOTE_BASE").expect("TP_REMOTE_BASE");
    let token = std::env::var("TP_REMOTE_TOKEN").expect("TP_REMOTE_TOKEN");
    let t0 = std::time::Instant::now();
    let songs = scan_list(&ScanOpts::new(&base, &token, true, 96)).expect("scan_list");
    println!(
        "scan ok: {} songs in {} ms",
        songs.len(),
        t0.elapsed().as_millis()
    );
    let mut hits = 0;
    let mut missed = 0;
    let mut tried = 0;
    for s in songs.iter() {
        if tried >= 12 || hits >= 3 {
            break;
        }
        if let Some(u) = &s.lyric_url {
            tried += 1;
            match fetch_text(u) {
                Ok(Some(t)) => {
                    hits += 1;
                    println!("lyric ok: {} ({} chars)", s.name, t.chars().count());
                }
                Ok(None) => missed += 1,
                Err(e) => println!("lyric err: {}: {}", s.name, e),
            }
        }
    }
    println!(
        "lyric fetched: {}/{} sampled ({} without lyric)",
        hits, tried, missed
    );
}
