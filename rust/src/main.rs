fn main() {
    // panic 兜底：恢复终端（退出 alt screen / 光标 / raw mode），再交给默认 hook 打印。
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = crossterm::terminal::disable_raw_mode();
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = write!(out, "{}{}", tp::ui::SHOW_CURSOR, tp::ui::LEAVE_ALT);
        let _ = out.flush();
        default_hook(info);
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = tp::app::run_main(&args);
    std::process::exit(code);
}
