//! 播放后端：mpv（命名管道 / Unix socket JSON IPC）。
//! 逐条对齐 Node lib/backend-mpv.js：
//! - Windows 走命名管道 `\\.\pipe\term-player-<pid>-<ts>`，其它平台走 Unix socket；
//! - 启动 50 次 × 120ms 重试连 IPC（Android 90 次）；
//! - 命令 3 秒超时、file-loaded 载入超时、400ms 轮询 time-pos；
//! - end-file(eof) 只触发一次 onEnded；管道断开置 stopped 并报一次错。

use crate::eq::{self, EqState};
use crate::toolsearch::{first_file, path_dirs};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Windows Job Object：mpv 子进程挂到「最后一个句柄关闭 → 杀掉全部进程」的作业上。
/// tp 无论正常退出、panic、被 taskkill，还是终端窗口被直接关闭（系统强杀 tp，不跑 Drop），
/// 内核都会在 tp 退出时关闭作业句柄并把 mpv 一并终止，后台不会留下孤儿继续播放。
#[cfg(windows)]
mod job {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;

    #[repr(C)]
    struct BasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    struct ExtendedLimitInformation {
        basic: BasicLimitInformation,
        io: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(attributes: *mut c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(
            job: Handle,
            info_class: i32,
            info: *const c_void,
            len: u32,
        ) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn CloseHandle(object: Handle) -> i32;
    }

    pub struct Job {
        handle: Handle,
    }
    // 句柄本身可以在线程间移动（线程安全由内核保证）；Job 只负责在 Drop 时关闭句柄。
    unsafe impl Send for Job {}

    impl Job {
        pub fn new() -> Option<Job> {
            unsafe {
                let handle = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
                if handle.is_null() {
                    return None;
                }
                let mut info: ExtendedLimitInformation = std::mem::zeroed();
                info.basic.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    handle,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                    &info as *const _ as *const c_void,
                    std::mem::size_of::<ExtendedLimitInformation>() as u32,
                );
                if ok == 0 {
                    CloseHandle(handle);
                    return None;
                }
                Some(Job { handle })
            }
        }

        pub fn assign(&self, process: Handle) -> bool {
            unsafe { AssignProcessToJobObject(self.handle, process) != 0 }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum BackendEvent {
    Ended,
    Error(String),
}

#[derive(Clone, Debug)]
pub struct BackendOpts {
    pub exe: String,
    pub volume: f64,
    pub volume_max: f64,
    pub ao: String,
    pub eq: EqState,
}

impl Default for BackendOpts {
    fn default() -> Self {
        Self {
            exe: String::new(),
            volume: 80.0,
            volume_max: 200.0,
            ao: String::new(),
            eq: EqState::default(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct LoadOpts {
    pub paused: bool,
    pub timeout_ms: u64,
}

enum Pending {
    Reply(Sender<Result<Value, String>>),
    Poll,
    Duration,
}

struct Shared {
    exe: String,
    pipe: String,
    ao: String,
    is_android: bool,
    child: Option<Child>,
    #[cfg(windows)]
    job: Option<job::Job>,
    writer: Option<Box<dyn Write + Send>>,
    alive: bool,
    disposed: bool,
    req_id: u64,
    pending: HashMap<u64, Pending>,
    state: String,
    file: Option<String>,
    duration: f64,
    volume: f64,
    volume_max: f64,
    speed: f64,
    eq: EqState,
    pos: f64,
    pos_at: Instant,
    paused_pos: f64,
    load_gen: u64,
    ended: bool,
    file_loaded: Option<(u64, Sender<Result<(), String>>)>,
    stderr_buf: String,
    exit_info: String,
    events: VecDeque<BackendEvent>,
}

pub struct MpvBackend {
    shared: Arc<Mutex<Shared>>,
}

fn now_ms() -> u64 {
    crate::config::now_ms()
}

fn is_android() -> bool {
    cfg!(target_os = "android")
        || std::env::var("TERMUX_VERSION")
            .map(|v| !v.is_empty())
            .unwrap_or(false)
        || std::env::var("PREFIX")
            .map(|v| v.contains("com.termux"))
            .unwrap_or(false)
}

#[cfg(not(windows))]
fn socket_dir() -> PathBuf {
    // Termux sets PREFIX=<prefix> and TMPDIR, but keep a fallback in case TMPDIR is unset:
    // std::env::temp_dir() on Android may point at /data/local/tmp (not writable for the app).
    if let Ok(prefix) = std::env::var("PREFIX") {
        if prefix.contains("com.termux") {
            let d = PathBuf::from(prefix).join("tmp");
            if d.is_dir() {
                return d;
            }
        }
    }
    std::env::temp_dir()
}

fn pipe_name() -> String {
    let pid = std::process::id();
    let ts = now_ms() % 100000;
    if cfg!(windows) {
        format!(r"\\.\pipe\term-player-{}-{}", pid, ts)
    } else {
        #[cfg(not(windows))]
        let mut p: PathBuf = socket_dir();
        #[cfg(windows)]
        let mut p: PathBuf = std::env::temp_dir();
        p.push(format!("term-player-{}-{}.sock", pid, ts));
        p.to_string_lossy().into_owned()
    }
}

impl Default for MpvBackend {
    fn default() -> Self {
        Self::new(BackendOpts::default())
    }
}

impl MpvBackend {
    pub fn new(opts: BackendOpts) -> Self {
        let volume_max = opts.volume_max.clamp(100.0, 600.0).round();
        let volume = opts.volume.clamp(0.0, volume_max).round();
        let shared = Shared {
            exe: opts.exe,
            pipe: pipe_name(),
            ao: opts.ao,
            is_android: is_android(),
            child: None,
            #[cfg(windows)]
            job: None,
            writer: None,
            alive: false,
            disposed: false,
            req_id: 0,
            pending: HashMap::new(),
            state: "stopped".to_string(),
            file: None,
            duration: 0.0,
            volume,
            volume_max,
            speed: 1.0,
            eq: eq::from_fields(
                opts.eq.on,
                opts.eq.gains,
                opts.eq.preamp,
                opts.eq.bass,
                opts.eq.treble,
                opts.eq.limit,
            ),
            pos: 0.0,
            pos_at: Instant::now(),
            paused_pos: 0.0,
            load_gen: 0,
            ended: false,
            file_loaded: None,
            stderr_buf: String::new(),
            exit_info: String::new(),
            events: VecDeque::new(),
        };
        Self {
            shared: Arc::new(Mutex::new(shared)),
        }
    }

    /// 不启动 mpv 的「空壳」后端：只用于 --rendertest 之类的渲染自检。
    pub fn detached() -> Self {
        Self::new(BackendOpts::default())
    }

    // ---- 只读访问（渲染/状态查询） ----
    pub fn state(&self) -> String {
        self.shared.lock().unwrap().state.clone()
    }
    pub fn file(&self) -> Option<String> {
        self.shared.lock().unwrap().file.clone()
    }
    pub fn duration(&self) -> f64 {
        self.shared.lock().unwrap().duration
    }
    pub fn volume(&self) -> f64 {
        self.shared.lock().unwrap().volume
    }
    pub fn speed(&self) -> f64 {
        self.shared.lock().unwrap().speed
    }
    pub fn position(&self) -> f64 {
        let s = self.shared.lock().unwrap();
        if s.state == "paused" || s.state == "stopped" {
            let p = if s.paused_pos != 0.0 {
                s.paused_pos
            } else {
                s.pos
            };
            let dur = if s.duration > 0.0 {
                s.duration
            } else {
                f64::INFINITY
            };
            return p.min(dur);
        }
        let extra = s.pos_at.elapsed().as_secs_f64() * if s.speed != 0.0 { s.speed } else { 1.0 };
        let dur = if s.duration > 0.0 {
            s.duration
        } else {
            f64::INFINITY
        };
        (s.pos + extra.max(0.0)).min(dur)
    }

    pub fn stderr_tail(&self, n: usize) -> String {
        let s = self.shared.lock().unwrap();
        let lines: Vec<&str> = s
            .stderr_buf
            .trim()
            .split(['\r', '\n'])
            .filter(|l| !l.is_empty())
            .collect();
        let tail: Vec<&str> = lines.iter().rev().take(2).rev().cloned().collect();
        let joined = tail.join(" | ");
        let chars: Vec<char> = joined.chars().collect();
        if chars.len() > n {
            chars[chars.len() - n..].iter().collect()
        } else {
            joined
        }
    }

    /// 取走积压的事件（end-file / 管道错误），由主循环处理。
    pub fn take_events(&self) -> Vec<BackendEvent> {
        let mut s = self.shared.lock().unwrap();
        s.events.drain(..).collect()
    }

    /// 自检渲染用：直接伪造后端状态（不启动 mpv）。
    pub fn debug_set(&self, file: &str, duration: f64, state: &str, pos: f64) {
        let mut s = self.shared.lock().unwrap();
        s.file = Some(file.to_string());
        s.duration = duration;
        s.state = state.to_string();
        s.pos = pos;
        s.paused_pos = pos;
        s.pos_at = Instant::now();
    }

    fn diagnose(s: &Shared, what: &str) -> String {
        let mut parts = vec![what.to_string()];
        if !s.exit_info.is_empty() {
            parts.push(s.exit_info.clone());
        }
        let err = s.stderr_buf.trim();
        if !err.is_empty() {
            let lines: Vec<&str> = err.split(['\r', '\n']).filter(|l| !l.is_empty()).collect();
            let tail: Vec<&str> = lines.iter().rev().take(3).rev().cloned().collect();
            parts.push(format!("mpv 报错: {}", tail.join(" | ")));
        }
        parts.push(format!("exe={}", s.exe));
        parts.join("；")
    }

    fn spawn_once(&self) -> Result<(), String> {
        // 收干净上一轮
        self.kill_child();
        {
            let mut s = self.shared.lock().unwrap();
            s.writer = None;
            s.alive = false;
            s.stderr_buf.clear();
            s.exit_info.clear();
            Self::fail_all(&mut s, "重新连接 mpv");
        }

        let (pipe, exe, ao, android, volume, volume_max, eq_state) = {
            let s = self.shared.lock().unwrap();
            (
                s.pipe.clone(),
                s.exe.clone(),
                s.ao.clone(),
                s.is_android,
                s.volume,
                s.volume_max,
                s.eq.clone(),
            )
        };
        let mut args: Vec<String> = vec![
            format!("--input-ipc-server={}", pipe),
            "--no-video".into(),
            "--no-terminal".into(),
            "--idle=yes".into(),
            "--force-window=no".into(),
            "--cache=yes".into(),
            "--cache-secs=30".into(),
            "--demuxer-readahead-secs=30".into(),
            "--cache-pause=yes".into(),
            "--cache-pause-wait=2".into(),
            "--audio-channels=stereo".into(),
            format!("--volume-max={}", volume_max),
            format!("--volume={}", volume.round()),
        ];
        let af = eq::filter_for(&eq_state);
        if !af.is_empty() {
            args.push(format!("--af={}", af));
        }
        if !ao.is_empty() {
            args.push(format!("--ao={}", ao));
        } else if android {
            args.push("--ao=aaudio,opensles,audiotrack,pulse".into());
            args.push("--no-config".into());
        }

        let mut cmd = Command::new(&exe);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd.spawn().map_err(|e| {
            let mut s = self.shared.lock().unwrap();
            s.exit_info = format!("spawn 失败: {}", e);
            s.events
                .push_back(BackendEvent::Error(format!("spawn 失败: {}", e)));
            format!("spawn 失败: {}", e)
        })?;
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            // 尽早挂进 Job：从这一刻起 mpv 的命就系在 tp 上（正常/异常/被强杀都一起走）。
            if let Some(j) = job::Job::new() {
                if j.assign(child.as_raw_handle()) {
                    // 旧 job（若有）在这里被替换并关闭，其残留进程一并清理。
                    self.shared.lock().unwrap().job = Some(j);
                }
            }
        }
        if let Some(mut stderr) = child.stderr.take() {
            let shared = self.shared.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match stderr.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                            let mut s = shared.lock().unwrap();
                            s.stderr_buf.push_str(&text);
                            if s.stderr_buf.chars().count() > 2000 {
                                let all: Vec<char> = s.stderr_buf.chars().collect();
                                s.stderr_buf = all[all.len() - 2000..].iter().collect();
                            }
                        }
                        Err(_) => break,
                    }
                }
            });
        }
        {
            let mut s = self.shared.lock().unwrap();
            s.child = Some(child);
        }

        // 等管道就绪再连
        let tries = if android { 90 } else { 50 };
        let mut connected = false;
        for _ in 0..tries {
            std::thread::sleep(Duration::from_millis(120));
            {
                let mut s = self.shared.lock().unwrap();
                if s.disposed {
                    break;
                }
                if let Some(c) = s.child.as_mut() {
                    if let Ok(Some(_)) = c.try_wait() {
                        s.exit_info = "mpv 进程已退出".to_string();
                        break;
                    }
                }
            }
            if self.try_connect() {
                connected = true;
                break;
            }
        }
        let alive = self.shared.lock().unwrap().alive;
        if !alive || !connected {
            let s = self.shared.lock().unwrap();
            let sock_info = if std::fs::metadata(&s.pipe).is_ok() {
                "socket 已创建"
            } else if cfg!(windows) {
                "管道未就绪"
            } else {
                "socket 没创建"
            };
            let msg = Self::diagnose(
                &s,
                &format!("连不上 mpv 的 IPC 管道（{}，路径 {}）", sock_info, s.pipe),
            );
            drop(s);
            self.kill_child();
            return Err(msg);
        }
        let _ = self.send_values(&[json!("set_property"), json!("pause"), json!(true)]);
        Ok(())
    }

    fn kill_child(&self) {
        #[cfg(windows)]
        let pid_to_kill;
        {
            let mut s = self.shared.lock().unwrap();
            #[cfg(windows)]
            {
                pid_to_kill = s.child.as_mut().and_then(|c| {
                    if c.try_wait().ok().flatten().is_none() {
                        Some(c.id())
                    } else {
                        None
                    }
                });
            }
            if let Some(mut c) = s.child.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
            #[cfg(windows)]
            {
                // 关闭作业句柄：即使还有漏网子进程，也会被内核终止。
                s.job = None;
            }
            if let Some(w) = s.writer.take() {
                drop(w);
            }
            s.alive = false;
        }
        #[cfg(windows)]
        {
            if let Some(pid) = pid_to_kill {
                let _ = Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .and_then(|mut c| c.wait());
            }
        }
    }

    fn try_connect(&self) -> bool {
        let pipe = self.shared.lock().unwrap().pipe.clone();
        #[cfg(windows)]
        {
            // Windows 同步命名管道：挂起的阻塞读会锁住管道对象，让另一线程的写一直堵住。
            // 所以读线程改用 PeekNamedPipe 轮询，只在有数据时才 ReadFile；写线程用另一个句柄。
            let f = match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&pipe)
            {
                Ok(f) => f,
                Err(_) => return false,
            };
            let f2 = match f.try_clone() {
                Ok(x) => x,
                Err(_) => return false,
            };
            {
                let mut s = self.shared.lock().unwrap();
                s.writer = Some(Box::new(f));
                s.alive = true;
            }
            let shared = self.shared.clone();
            std::thread::spawn(move || {
                reader_loop_win(shared, f2);
            });
            true
        }
        #[cfg(not(windows))]
        {
            let stream = match std::os::unix::net::UnixStream::connect(&pipe) {
                Ok(x) => x,
                Err(_) => return false,
            };
            let s2 = match stream.try_clone() {
                Ok(x) => x,
                Err(_) => return false,
            };
            {
                let mut sh = self.shared.lock().unwrap();
                sh.writer = Some(Box::new(stream));
                sh.alive = true;
            }
            let shared = self.shared.clone();
            std::thread::spawn(move || {
                reader_loop(shared, Box::new(s2));
            });
            true
        }
    }

    fn fail_all(s: &mut Shared, reason: &str) {
        for (_, p) in s.pending.drain() {
            if let Pending::Reply(tx) = p {
                let _ = tx.send(Err(reason.to_string()));
            }
        }
        if let Some((_, tx)) = s.file_loaded.take() {
            let _ = tx.send(Err(reason.to_string()));
        }
    }

    pub fn send(&self, cmd: &[&str]) -> Result<Value, String> {
        let vals: Vec<Value> = cmd
            .iter()
            .map(|s| Value::String((*s).to_string()))
            .collect();
        self.send_values(&vals)
    }

    /// 发送带类型的命令（bool / 数字用 JSON 原生类型，mpv 的 flag 属性必须用 bool）。
    pub fn send_values(&self, cmd: &[Value]) -> Result<Value, String> {
        let rx;
        let id;
        {
            let mut s = self.shared.lock().unwrap();
            if s.writer.is_none() || !s.alive {
                return Err(Self::diagnose(&s, "mpv 未连接"));
            }
            id = {
                s.req_id += 1;
                s.req_id
            };
            let (tx, r) = mpsc::channel();
            s.pending.insert(id, Pending::Reply(tx));
            rx = r;
            let payload = json!({"command": cmd, "request_id": id});
            let line = format!("{}\n", payload);
            let write_res = match s.writer.as_mut() {
                Some(w) => w.write_all(line.as_bytes()).and_then(|_| w.flush()),
                None => Err(std::io::Error::new(
                    std::io::ErrorKind::NotConnected,
                    "no writer",
                )),
            };
            if let Err(e) = write_res {
                s.pending.remove(&id);
                return Err(e.to_string());
            }
        }
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(r) => r,
            Err(_) => {
                let mut s = self.shared.lock().unwrap();
                s.pending.remove(&id);
                Err(format!(
                    "mpv 命令超时: {}",
                    cmd.iter()
                        .map(|v| v.to_string())
                        .collect::<Vec<_>>()
                        .join(" ")
                ))
            }
        }
    }

    fn request_position_async(&self) {
        let mut s = self.shared.lock().unwrap();
        if s.writer.is_none() || !s.alive || s.state != "playing" {
            return;
        }
        let id = {
            s.req_id += 1;
            s.req_id
        };
        s.pending.insert(id, Pending::Poll);
        let payload = json!({"command": ["get_property", "time-pos"], "request_id": id});
        let line = format!("{}\n", payload);
        if let Some(w) = s.writer.as_mut() {
            let _ = w.write_all(line.as_bytes()).and_then(|_| w.flush());
        }
    }

    /// 轮询节拍（主循环调用）：对齐 Node 的 400ms setInterval。
    pub fn poll_tick(&self) {
        let need = {
            let s = self.shared.lock().unwrap();
            s.alive && s.state == "playing" && s.pos_at.elapsed() >= Duration::from_millis(400)
        };
        if need {
            self.request_position_async();
        }
    }

    pub fn start(&self) -> Result<(), String> {
        let already = {
            let s = self.shared.lock().unwrap();
            s.alive && s.writer.is_some()
        };
        if already {
            return Ok(());
        }
        let mut last_err = String::new();
        for attempt in 0..2 {
            match self.spawn_once() {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last_err = e;
                    self.kill_child();
                    if attempt < 1 {
                        std::thread::sleep(Duration::from_millis(400));
                    }
                }
            }
        }
        Err(last_err)
    }

    pub fn load(
        &self,
        file: &str,
        duration: f64,
        start_sec: f64,
        opts: &LoadOpts,
    ) -> Result<(), String> {
        let gen = {
            let mut s = self.shared.lock().unwrap();
            s.load_gen += 1;
            s.load_gen
        };
        self.start()?;
        let cur_gen = self.shared.lock().unwrap().load_gen;
        if gen != cur_gen {
            return Ok(());
        }
        {
            let mut s = self.shared.lock().unwrap();
            s.file = Some(file.to_string());
            s.ended = false;
            s.duration = if duration > 0.0 { duration } else { 0.0 };
            s.pos = if start_sec > 0.0 { start_sec } else { 0.0 };
            s.pos_at = Instant::now();
            s.paused_pos = s.pos;
        }
        let _ = self.send_values(&[json!("set_property"), json!("speed"), json!(self.speed())]);
        if gen != self.shared.lock().unwrap().load_gen {
            return Ok(());
        }
        // 先暂停再 loadfile
        let _ = self.send_values(&[json!("set_property"), json!("pause"), json!(true)]);
        if gen != self.shared.lock().unwrap().load_gen {
            return Ok(());
        }
        // 远程流偶发卡顿、首播转码/建连比平时慢时，30 秒等不到 file-loaded 不代表歌坏了：
        // 同一代内重发 loadfile（换一条新连接；此时服务端转码结果通常已落盘）往往就能接上。
        // 本地文件不重试，4 秒超时就是真失败。
        let timeout_ms = if opts.timeout_ms == 0 {
            4000
        } else {
            opts.timeout_ms
        };
        let timeout = Duration::from_millis(timeout_ms);
        let attempts: u32 = if timeout_ms >= 10_000 { 3 } else { 1 };
        let mut loaded = false;
        for attempt in 1..=attempts {
            // 每一轮都重新挂 file-loaded 监听：上一轮超时/失败后旧等待者作废。
            let (tx, rx) = mpsc::channel::<Result<(), String>>();
            {
                let mut s = self.shared.lock().unwrap();
                if gen != s.load_gen {
                    return Ok(());
                }
                s.file_loaded = Some((gen, tx));
            }
            let r = self.send(&["loadfile", file, "replace"]);
            let resp = r?;
            if let Some(err) = resp.get("error").and_then(|e| e.as_str()) {
                if !err.is_empty() && err != "success" {
                    return Err(format!("loadfile 失败: {}", err));
                }
            }
            if gen != self.shared.lock().unwrap().load_gen {
                return Ok(());
            }
            match rx.recv_timeout(timeout) {
                Ok(Ok(())) => {
                    loaded = true;
                    break;
                }
                Ok(Err(e)) => {
                    if attempt >= attempts {
                        return Err(e);
                    }
                    // 偶发打不开（服务端短暂 429 / 网络刚抖了一下）：稍等再试一次
                    std::thread::sleep(Duration::from_millis(300));
                    if gen != self.shared.lock().unwrap().load_gen {
                        return Ok(());
                    }
                }
                Err(_) => {
                    let mut s = self.shared.lock().unwrap();
                    if gen != s.load_gen {
                        return Ok(());
                    }
                    s.file_loaded = None;
                    drop(s);
                    if attempt >= attempts {
                        return Err("mpv 载入超时".to_string());
                    }
                }
            }
        }
        if !loaded {
            return Err("mpv 载入超时".to_string());
        }
        if gen != self.shared.lock().unwrap().load_gen {
            return Ok(());
        }
        if opts.paused {
            {
                let mut s = self.shared.lock().unwrap();
                s.paused_pos = if start_sec > 0.0 { start_sec } else { 0.0 };
                s.pos = s.paused_pos;
                s.pos_at = Instant::now();
                s.state = "paused".to_string();
            }
            if start_sec > 0.05 {
                let _ = self.send_values(&[json!("seek"), json!(start_sec), json!("absolute")]);
            }
            return Ok(());
        }
        let _ = self.send_values(&[json!("set_property"), json!("pause"), json!(false)]);
        if start_sec > 0.05 {
            let _ = self.send_values(&[json!("seek"), json!(start_sec), json!("absolute")]);
        }
        {
            let mut s = self.shared.lock().unwrap();
            if gen == s.load_gen {
                s.state = "playing".to_string();
            }
        }
        Ok(())
    }

    pub fn pause(&self) {
        let pos = {
            let mut s = self.shared.lock().unwrap();
            if s.state != "playing" {
                return;
            }
            let p = {
                let extra =
                    s.pos_at.elapsed().as_secs_f64() * if s.speed != 0.0 { s.speed } else { 1.0 };
                let dur = if s.duration > 0.0 {
                    s.duration
                } else {
                    f64::INFINITY
                };
                (s.pos + extra.max(0.0)).min(dur)
            };
            s.paused_pos = p;
            s.pos = p;
            s.state = "paused".to_string();
            p
        };
        let _ = pos;
        let _ = self.send_values(&[json!("set_property"), json!("pause"), json!(true)]);
    }

    pub fn resume(&self) {
        {
            let mut s = self.shared.lock().unwrap();
            if s.state == "playing" || s.file.is_none() {
                return;
            }
            s.pos_at = Instant::now();
            s.state = "playing".to_string();
        }
        let _ = self.send_values(&[json!("set_property"), json!("pause"), json!(false)]);
    }

    pub fn toggle(&self) {
        if self.state() == "playing" {
            self.pause();
        } else {
            self.resume();
        }
    }

    pub fn seek(&self, sec: f64) {
        let target = {
            let mut s = self.shared.lock().unwrap();
            if s.file.is_none() {
                return;
            }
            let dur = if s.duration > 0.0 {
                s.duration - 0.05
            } else {
                sec
            };
            let t = sec.clamp(0.0, dur.max(0.0));
            s.pos = t;
            s.pos_at = Instant::now();
            s.paused_pos = t;
            t
        };
        let _ = self.send_values(&[json!("seek"), json!(target), json!("absolute")]);
    }

    pub fn set_volume(&self, v: f64) {
        let vol = {
            let mut s = self.shared.lock().unwrap();
            s.volume = v.clamp(0.0, s.volume_max).round();
            s.volume
        };
        let _ = self.send_values(&[json!("set_property"), json!("volume"), json!(vol)]);
    }

    pub fn set_eq(&self, eq_state: &EqState) -> EqState {
        let normalized = eq::from_fields(
            eq_state.on,
            eq_state.gains,
            eq_state.preamp,
            eq_state.bass,
            eq_state.treble,
            eq_state.limit,
        );
        {
            let mut s = self.shared.lock().unwrap();
            s.eq = normalized.clone();
        }
        let af = eq::filter_for(&normalized);
        let _ = self.send(&["set_property", "af", &af]);
        normalized
    }

    pub fn set_speed(&self, v: f64) -> f64 {
        let sp = {
            let mut s = self.shared.lock().unwrap();
            let cur = {
                let extra =
                    s.pos_at.elapsed().as_secs_f64() * if s.speed != 0.0 { s.speed } else { 1.0 };
                let dur = if s.duration > 0.0 {
                    s.duration
                } else {
                    f64::INFINITY
                };
                (s.pos + extra.max(0.0)).min(dur)
            };
            let nv = if v > 0.0 && v.is_finite() {
                v.clamp(0.25, 4.0)
            } else {
                1.0
            };
            s.speed = nv;
            s.pos = cur;
            s.pos_at = Instant::now();
            nv
        };
        let _ = self.send_values(&[json!("set_property"), json!("speed"), json!(sp)]);
        sp
    }

    pub fn stop(&self) {
        {
            let mut s = self.shared.lock().unwrap();
            s.load_gen += 1;
            s.file = None;
            s.pos = 0.0;
            s.paused_pos = 0.0;
            s.state = "stopped".to_string();
        }
        let _ = self.send(&["stop"]);
    }

    pub fn dispose(&self) {
        {
            let mut s = self.shared.lock().unwrap();
            s.disposed = true;
            s.load_gen += 1;
            Self::fail_all(&mut s, "已释放");
            s.writer = None;
            s.alive = false;
        }
        self.kill_child();
        #[cfg(not(windows))]
        {
            let pipe = self.shared.lock().unwrap().pipe.clone();
            let _ = std::fs::remove_file(pipe);
        }
    }
}

impl Drop for MpvBackend {
    fn drop(&mut self) {
        // 进程退出时兜底清理；显式 dispose 后这里不会重复做破坏性动作
        let disposed = self.shared.lock().unwrap().disposed;
        if !disposed {
            self.dispose();
        }
    }
}

fn feed_reader_bytes(shared: &Arc<Mutex<Shared>>, buf: &mut Vec<u8>, data: &[u8]) {
    buf.extend_from_slice(data);
    while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
        let line_bytes: Vec<u8> = buf.drain(..=pos).collect();
        let line = String::from_utf8_lossy(&line_bytes);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        handle_message(shared, &msg);
    }
}

fn on_reader_closed(shared: &Arc<Mutex<Shared>>) {
    // 读端结束：管道断了但进程可能还活着
    let mut s = shared.lock().unwrap();
    if s.disposed || !s.alive {
        return;
    }
    s.alive = false;
    s.writer = None;
    MpvBackend::fail_all(&mut s, "mpv 管道已关闭");
    if s.state != "stopped" {
        s.state = "stopped".to_string();
        s.events
            .push_back(BackendEvent::Error("mpv 管道已关闭".to_string()));
    }
}

/// Windows 同步命名管道的阻塞读会阻塞同一文件对象上的写：
/// 用 PeekNamedPipe 轮询，有数据时才 ReadFile（立刻返回），避免与写线程互锁。
#[cfg(windows)]
fn reader_loop_win(shared: Arc<Mutex<Shared>>, mut file: std::fs::File) {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    extern "system" {
        fn PeekNamedPipe(
            hnamedpipe: *mut std::ffi::c_void,
            lpbuffer: *mut std::ffi::c_void,
            nbuffersize: u32,
            lpbytesread: *mut u32,
            lptotalbytesavail: *mut u32,
            lpbytesleftthismessage: *mut u32,
        ) -> i32;
    }
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        if shared.lock().unwrap().disposed {
            break;
        }
        let mut avail: u32 = 0;
        let ok = unsafe {
            PeekNamedPipe(
                file.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut avail,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            break;
        }
        if avail == 0 {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => feed_reader_bytes(&shared, &mut buf, &chunk[..n]),
            Err(_) => break,
        }
    }
    on_reader_closed(&shared);
}

#[cfg(not(windows))]
fn reader_loop(shared: Arc<Mutex<Shared>>, mut reader: Box<dyn Read + Send>) {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => break,
        };
        feed_reader_bytes(&shared, &mut buf, &chunk[..n]);
    }
    on_reader_closed(&shared);
}

fn handle_message(shared: &Arc<Mutex<Shared>>, msg: &Value) {
    let mut s = shared.lock().unwrap();
    if let Some(rid) = msg.get("request_id").and_then(|r| r.as_u64()) {
        if let Some(p) = s.pending.remove(&rid) {
            match p {
                Pending::Reply(tx) => {
                    let _ = tx.send(Ok(msg.clone()));
                }
                Pending::Poll => {
                    if let Some(pos) = msg.get("data").and_then(|d| d.as_f64()) {
                        s.pos = pos;
                        s.pos_at = Instant::now();
                    }
                }
                Pending::Duration => {
                    if let Some(d) = msg.get("data").and_then(|d| d.as_f64()) {
                        s.duration = d;
                    }
                }
            }
            return;
        }
    }
    if let Some(ev) = msg.get("event").and_then(|e| e.as_str()) {
        match ev {
            "file-loaded" => {
                if let Some((gen, tx)) = s.file_loaded.take() {
                    if gen == s.load_gen {
                        let _ = tx.send(Ok(()));
                    }
                }
                // 查询时长（异步回复，走 Pending::Duration）
                if s.writer.is_some() && s.alive {
                    s.req_id += 1;
                    let id = s.req_id;
                    s.pending.insert(id, Pending::Duration);
                    let payload =
                        json!({"command": ["get_property", "duration"], "request_id": id});
                    let line = format!("{}\n", payload);
                    if let Some(w) = s.writer.as_mut() {
                        let _ = w.write_all(line.as_bytes()).and_then(|_| w.flush());
                    }
                }
            }
            "end-file" => match msg.get("reason").and_then(|r| r.as_str()).unwrap_or("") {
                "eof" => {
                    if s.disposed || s.file.is_none() || s.ended {
                        return;
                    }
                    s.ended = true;
                    let end = if s.duration > 0.0 { s.duration } else { s.pos };
                    s.pos = end;
                    s.paused_pos = end;
                    s.state = "stopped".to_string();
                    s.events.push_back(BackendEvent::Ended);
                }
                "error" => {
                    let err = "mpv 无法打开该文件".to_string();
                    if let Some((_, tx)) = s.file_loaded.take() {
                        let _ = tx.send(Err(err.clone()));
                    }
                    s.events.push_back(BackendEvent::Error(err));
                }
                _ => {}
            },
            _ => {}
        }
    }
}

/// 找一个可用的 mpv：显式路径 > PATH > 常见安装位置。
pub fn find_mpv(explicit: Option<&str>) -> Option<String> {
    let mut cands: Vec<String> = Vec::new();
    if let Some(e) = explicit {
        if !e.is_empty() {
            cands.push(e.to_string());
        }
    }
    let names: &[&str] = if cfg!(windows) {
        &["mpv.exe", "mpvnet.exe"]
    } else {
        &["mpv"]
    };
    for d in path_dirs() {
        for n in names {
            cands.push(format!("{}{}{}", d, std::path::MAIN_SEPARATOR, n));
        }
    }
    if cfg!(windows) {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        for c in [
            r"D:\software\mpv\mpv.exe".to_string(),
            r"C:\Program Files\mpv\mpv.exe".to_string(),
            r"C:\ffmpeg\bin\mpv.exe".to_string(),
            r"C:\Program Files\mpv.net\mpvnet.exe".to_string(),
            r"D:\software\mpv.net\mpvnet.exe".to_string(),
            format!(r"{}\mpv.net\mpvnet.exe", local),
        ] {
            cands.push(c);
        }
    } else {
        for c in [
            "/usr/bin/mpv",
            "/usr/local/bin/mpv",
            "/data/data/com.termux/files/usr/bin/mpv",
        ] {
            cands.push(c.to_string());
        }
    }
    first_file(&cands)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_interpolates_when_playing() {
        let b = MpvBackend::detached();
        b.debug_set("x.flac", 100.0, "playing", 10.0);
        assert!(b.position() >= 10.0);
        b.pause();
        let p = b.position();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(b.position(), p);
    }

    #[test]
    fn volume_clamps_to_volume_max() {
        let o = BackendOpts {
            volume: 300.0,
            volume_max: 200.0,
            ..Default::default()
        };
        let b = MpvBackend::new(o);
        assert_eq!(b.volume(), 200.0);
        b.set_volume(50.0);
        assert_eq!(b.volume(), 50.0);
    }

    /// 关终端 / tp 被强杀时不会跑 Drop 或 cleanup，mpv 全靠 Job Object 的
    /// KILL_ON_JOB_CLOSE 兜底：句柄一关，作业里的子进程必须被系统终止。
    #[cfg(windows)]
    #[test]
    fn job_object_kills_child_when_handle_closes() {
        use std::os::windows::io::AsRawHandle;

        // 用一个会存活约 30 秒的子进程模拟 mpv（不依赖真实 mpv / 音频设备）。
        let mut child = Command::new("cmd")
            .args(["/c", "ping", "-n", "30", "127.0.0.1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn child");
        let job = job::Job::new().expect("create job object");
        assert!(job.assign(child.as_raw_handle()), "assign child to job");
        assert!(child.try_wait().unwrap().is_none());
        drop(job);

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut exited = false;
        while Instant::now() < deadline {
            if child.try_wait().unwrap().is_some() {
                exited = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if !exited {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert!(exited, "child should die when the job handle closes");
    }
}
