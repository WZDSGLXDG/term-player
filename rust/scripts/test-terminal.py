#!/usr/bin/env python3
"""Terminal-boundary checks for the Rust player on Windows (ConPTY via pywinpty).

Verifies:
  1. non-TTY startup: prints the friendly hint, exit code 1, no alt-screen output;
  2. Ctrl+C inside the TUI: leaves alt screen, shows cursor and exits 0 quickly;
  3. resize while running: the player redraws for the new size, then q exits 0 cleanly.
  4. q while playing: the program writes nothing after leaving the alt screen
     (a frame rendered after LEAVE_ALT used to leave the progress bar on the shell screen).

Requires: Python 3 + pywinpty (pip install pywinpty).
Config is isolated in a temporary TP_CONFIG_DIR so the repository config is untouched.

Usage: python rust/scripts/test-terminal.py [--rust path] [--library dir]
"""
import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
RUST_DIR = os.path.dirname(HERE)
DEFAULT_RUST = os.path.join(RUST_DIR, 'target', 'release', 'tp.exe')
ALT_ENTER = '\x1b[?1049h'
ALT_LEAVE = '\x1b[?1049l'
CURSOR_SHOW = '\x1b[?25h'


class Tui:
    def __init__(self, argv, cwd, env, rows, cols):
        from winpty import PtyProcess
        self.p = PtyProcess.spawn(argv, cwd=cwd, env=env, dimensions=(rows, cols))
        self.t0 = time.perf_counter()
        self.chunks = []
        self.lock = threading.Lock()
        self._th = threading.Thread(target=self._reader, daemon=True)
        self._th.start()

    def _reader(self):
        while True:
            try:
                d = self.p.read(4096)
            except Exception:
                break
            if not d:
                break
            with self.lock:
                self.chunks.append(((time.perf_counter() - self.t0) * 1000.0, d))

    def text(self):
        with self.lock:
            return ''.join(d for _, d in self.chunks)

    def chunks_since(self, n):
        with self.lock:
            return len(self.chunks) - n

    def wait_for(self, needle, timeout, start=0):
        end = time.perf_counter() + timeout
        while time.perf_counter() < end:
            if needle in self.text():
                return True
            if not self.p.isalive():
                break
            time.sleep(0.02)
        return needle in self.text()

    def count(self):
        with self.lock:
            return len(self.chunks)

    def text_since(self, n):
        with self.lock:
            return ''.join(d for _, d in self.chunks[n:])

    def wait_for_since(self, n, needle, timeout):
        end = time.perf_counter() + timeout
        while time.perf_counter() < end:
            if needle in self.text_since(n):
                return True
            time.sleep(0.02)
        return needle in self.text_since(n)

    def wait_exit(self, timeout):
        end = time.perf_counter() + timeout
        while time.perf_counter() < end:
            if not self.p.isalive():
                self._th.join(timeout=1.0)
                return True
            time.sleep(0.02)
        return False

    def kill(self):
        try:
            self.p.kill()
        except Exception:
            pass


def setup_cfg():
    d = tempfile.mkdtemp(prefix='tp-term-')
    cfg = os.path.join(RUST_DIR, '..', 'config.json')
    if os.path.isfile(cfg):
        shutil.copyfile(cfg, os.path.join(d, 'config.json'))
    return d


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--rust', default=DEFAULT_RUST)
    ap.add_argument('--library', default=r'D:\glx\Music')
    a = ap.parse_args()
    if not os.path.isfile(a.rust):
        sys.exit('missing %s (run cargo build --release first)' % a.rust)
    if not os.path.isdir(a.library):
        sys.exit('library not found: %s' % a.library)
    cfgdir = setup_cfg()
    base_env = dict(os.environ)
    base_env['TERM'] = 'xterm-256color'
    base_env['TP_CONFIG_DIR'] = cfgdir
    fails = []

    # 1. non-TTY
    try:
        r = subprocess.run([a.rust, a.library], stdin=subprocess.DEVNULL,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                           env=base_env, timeout=15)
        err = r.stderr.decode('utf-8', 'replace')
        out = r.stdout.decode('utf-8', 'replace')
        ok = r.returncode == 1 and '需要在交互式终端里运行' in err \
            and ALT_ENTER not in out and ALT_ENTER not in err
        print('[%s] non-TTY: rc=%d, friendly hint=%s, no alt-screen=%s' % (
            'PASS' if ok else 'FAIL', r.returncode,
            '需要在交互式终端里运行' in err,
            ALT_ENTER not in out and ALT_ENTER not in err))
        if not ok:
            fails.append('non-TTY'); print(err[:300])
    except Exception as e:
        fails.append('non-TTY'); print('[FAIL] non-TTY:', e)

    # 2. Ctrl+C
    t = None
    try:
        t = Tui([a.rust, a.library], cfgdir, base_env, 40, 140)
        frame = t.wait_for('♪', 10.0)
        t0 = time.perf_counter()
        t.p.write('\x03')
        exited = t.wait_exit(3.0)
        dt = (time.perf_counter() - t0) * 1000.0
        raw = t.text()
        status = t.p.exitstatus if exited else None
        ok = frame and exited and status == 0 and ALT_ENTER in raw and ALT_LEAVE in raw \
            and CURSOR_SHOW in raw and 'panicked' not in raw
        print('[%s] Ctrl+C: frame=%s exit=%s status=%s alt-left=%s cursor-shown=%s (%.0f ms)' % (
            'PASS' if ok else 'FAIL', frame, exited, status, ALT_LEAVE in raw,
            CURSOR_SHOW in raw, dt))
        if not ok:
            fails.append('Ctrl+C')
    except Exception as e:
        fails.append('Ctrl+C'); print('[FAIL] Ctrl+C:', e)
    finally:
        if t:
            t.kill()

    # 3. resize
    t = None
    try:
        t = Tui([a.rust, a.library], cfgdir, base_env, 40, 140)
        frame = t.wait_for('♪', 10.0)
        time.sleep(0.6)
        before = t.count()
        t.p.setwinsize(30, 100)
        redrew = t.wait_for_since(before, '♪ Music', 5.0)
        time.sleep(0.4)
        part = t.text_since(before)
        rows = [int(x) for x in re.findall(r'\x1b\[(\d+);1H', part)]
        maxrow = max(rows) if rows else 0
        footer = '空格' in part
        t.p.write('q')
        exited = t.wait_exit(3.0)
        raw = t.text()
        status = t.p.exitstatus if exited else None
        ok = frame and redrew and maxrow <= 30 and maxrow >= 20 and footer \
            and exited and status == 0 and ALT_LEAVE in raw and CURSOR_SHOW in raw
        print('[%s] resize 140x40->100x30: frame=%s redrew=%s max-row=%d footer=%s exit=%s status=%s alt-left=%s' % (
            'PASS' if ok else 'FAIL', frame, redrew, maxrow, footer, exited, status, ALT_LEAVE in raw))
        if not ok:
            fails.append('resize')
    except Exception as e:
        fails.append('resize'); print('[FAIL] resize:', e)
    finally:
        if t:
            t.kill()

    # 4. quit while playing: no output may follow leaving the alt screen
    t = None
    try:
        t = Tui([a.rust, a.library], cfgdir, base_env, 40, 140)
        frame = t.wait_for('♪', 10.0)
        time.sleep(0.5)
        t.p.write(' ')  # start playback: the progress bar is redrawn on every tick while playing
        time.sleep(1.3)
        t.p.write('q')
        exited = t.wait_exit(3.0)
        time.sleep(0.3)
        raw = t.text()
        status = t.p.exitstatus if exited else None
        i = raw.rfind(ALT_LEAVE)
        after = raw[i + len(ALT_LEAVE):] if i >= 0 else None
        ok = frame and exited and status == 0 and i >= 0 and CURSOR_SHOW in raw \
            and after == '' and 'panicked' not in raw
        print('[%s] q while playing: frame=%s exit=%s status=%s alt-left=%s trailing-bytes=%s' % (
            'PASS' if ok else 'FAIL', frame, exited, status, i >= 0,
            len(after) if after is not None else None))
        if not ok:
            fails.append('quit-while-playing')
            print('    bytes after LEAVE_ALT: %r' % (after[:200] if after else after))
    except Exception as e:
        fails.append('quit-while-playing'); print('[FAIL] quit-while-playing:', e)
    finally:
        if t:
            t.kill()

    shutil.rmtree(cfgdir, ignore_errors=True)
    print('terminal checks: %d passed, %d failed' % (4 - len(fails), len(fails)))
    sys.exit(1 if fails else 0)


if __name__ == '__main__':
    main()
