//! 一次性配置写入（--set-dir / --set-remote / --forget）：
//! 写盘失败时必须以非零码退出，且不能打印"已设置/已记住"之类的成功提示。
//! 读坏的 config.json 不会被成功覆盖（对应 Node `test/run-tests.js` 新增的 8 条断言）。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn temp_dir(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("tp-oneshot-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn run_tp(cfg_dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tp"))
        .env("TP_CONFIG_DIR", cfg_dir)
        .args(args)
        .output()
        .unwrap()
}

fn stdout_str(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn set_dir_broken_config_exits_nonzero_and_stays_silent_on_success() {
    let dir = temp_dir("set-dir");
    let music = dir.join("music");
    fs::create_dir_all(&music).unwrap();
    let cfg = dir.join("config.json");
    fs::write(&cfg, "{坏配置").unwrap();

    let out = run_tp(&dir, &["--set-dir", music.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(1));
    assert!(!stdout_str(&out).contains("默认音乐目录已设为"));
    assert_eq!(fs::read_to_string(&cfg).unwrap(), "{坏配置");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn set_remote_broken_config_exits_nonzero_and_stays_silent_on_success() {
    let dir = temp_dir("set-remote");
    let cfg = dir.join("config.json");
    fs::write(&cfg, "{坏配置").unwrap();

    let out = run_tp(
        &dir,
        &[
            "--set-remote",
            "http://example.test/",
            "--remote-token",
            "t",
        ],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(!stdout_str(&out).contains("远程库已设为"));
    assert_eq!(fs::read_to_string(&cfg).unwrap(), "{坏配置");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn forget_broken_config_exits_nonzero_and_stays_silent_on_success() {
    let dir = temp_dir("forget");
    let cfg = dir.join("config.json");
    fs::write(&cfg, "{坏配置").unwrap();

    let out = run_tp(&dir, &["--forget"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(!stdout_str(&out).contains("已忘掉上次播放进度"));
    assert_eq!(fs::read_to_string(&cfg).unwrap(), "{坏配置");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn one_shot_writes_succeed_on_fresh_config() {
    let dir = temp_dir("ok");
    let music = dir.join("music");
    fs::create_dir_all(&music).unwrap();

    let out = run_tp(
        &dir,
        &[
            "--set-remote",
            "https://example.test/",
            "--remote-token",
            "tok",
            "--remote-bitrate",
            "96",
        ],
    );
    assert_eq!(out.status.code(), Some(0));
    assert!(stdout_str(&out).contains("远程库已设为"));
    let cfg: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("config.json")).unwrap()).unwrap();
    assert_eq!(cfg["remoteBase"], "https://example.test");
    assert_eq!(cfg["remoteToken"], "tok");
    assert_eq!(cfg["remoteBitrate"], 96);

    let out = run_tp(&dir, &["--set-dir", music.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(0));
    let cfg: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("config.json")).unwrap()).unwrap();
    assert_eq!(cfg["musicDir"], music.to_string_lossy().as_ref());
    assert_eq!(cfg["remoteBase"], "https://example.test");

    let out = run_tp(&dir, &["--forget"]);
    assert_eq!(out.status.code(), Some(0));
    let cfg: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("config.json")).unwrap()).unwrap();
    assert!(cfg["last"].is_null());
    assert_eq!(cfg["remoteToken"], "tok");
    let _ = fs::remove_dir_all(&dir);
}
