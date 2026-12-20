#!/usr/bin/env python3
"""Compare real TUI time-to-first-frame: Node player.js vs Rust tp (Windows ConPTY).

Measures, from spawning the player in a pseudo terminal to:
  setup_ms  first byte written (terminal setup / queries)
  alt_ms    entering the alternate screen (ESC[?1049h)
  frame_ms  the first frame's header marker '♪' arriving

Requires: Python 3 + pywinpty (pip install pywinpty).
Each side runs in a throw-away copy, so the repository config/meta-cache is untouched.

Usage:
  python rust/scripts/bench-firstframe.py                 # library defaults to D:\\glx\\Music
  python rust/scripts/bench-firstframe.py --runs 5 --rows 40 --cols 140
  python rust/scripts/bench-firstframe.py --library D:\\glx\\Music --work-src <dir>
"""
import argparse
import os
import re
import shutil
import statistics
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
RUST_DIR = os.path.dirname(HERE)
REPO = os.path.dirname(RUST_DIR)
DEFAULT_RUST = os.path.join(RUST_DIR, 'target', 'release', 'tp.exe')
FRAME_MARK = '♪'
ALT_MARK = '\x1b[?1049h'


def setup_workspace(work, library):
    """Create fresh nodeapp / rustcfg copies; return (rustcfg, nodeapp)."""
    rustcfg = os.path.join(work, 'rustcfg')
    nodeapp = os.path.join(work, 'nodeapp')
    if os.path.isdir(nodeapp):
        shutil.rmtree(nodeapp)
    if os.path.isdir(rustcfg):
        shutil.rmtree(rustcfg)
    os.makedirs(rustcfg)
    os.makedirs(os.path.join(nodeapp, 'lib'))
    cfg = os.path.join(REPO, 'config.json')
    if os.path.isfile(cfg):
        shutil.copyfile(cfg, os.path.join(rustcfg, 'config.json'))
        shutil.copyfile(cfg, os.path.join(nodeapp, 'config.json'))
    else:
        with open(os.path.join(rustcfg, 'config.json'), 'w', encoding='utf-8') as f:
            f.write('{}')
        with open(os.path.join(nodeapp, 'config.json'), 'w', encoding='utf-8') as f:
            f.write('{}')
    shutil.copyfile(os.path.join(REPO, 'player.js'), os.path.join(nodeapp, 'player.js'))
    for n in os.listdir(os.path.join(REPO, 'lib')):
        if n.endswith('.js'):
            shutil.copyfile(os.path.join(REPO, 'lib', n), os.path.join(nodeapp, 'lib', n))
    for extra in ('package.json', 'node_modules'):
        src = os.path.join(REPO, extra)
        dst = os.path.join(nodeapp, extra)
        if os.path.isdir(src):
            try:
                os.symlink(src, dst)
            except OSError:
                shutil.copytree(src, dst)
        elif os.path.isfile(src):
            shutil.copyfile(src, dst)
    return rustcfg, nodeapp


def measure(kind, rust_exe, node_exe, node_script, library, rustcfg, rows, cols, timeout=15.0):
    from winpty import PtyProcess
    env = dict(os.environ)
    env['TERM'] = 'xterm-256color'
    if kind == 'rust':
        env['TP_CONFIG_DIR'] = rustcfg
        argv, cwd = [rust_exe, library], rustcfg
    else:
        argv, cwd = [node_exe, node_script, library], os.path.dirname(node_script)
    p = PtyProcess.spawn(argv, cwd=cwd, env=env, dimensions=(rows, cols))
    t0 = time.perf_counter()
    r = {'setup': None, 'alt': None, 'frame': None}
    got_frame = threading.Event()

    def reader():
        while True:
            try:
                d = p.read(4096)
            except Exception:
                break
            if not d:
                break
            now = (time.perf_counter() - t0) * 1000.0
            if r['setup'] is None:
                r['setup'] = now
            if r['alt'] is None and ALT_MARK in d:
                r['alt'] = now
            if r['frame'] is None and FRAME_MARK in d:
                r['frame'] = now
                got_frame.set()
                break

    th = threading.Thread(target=reader, daemon=True)
    th.start()
    got_frame.wait(timeout)
    time.sleep(0.15)
    try:
        p.write('q')
    except Exception:
        pass
    for _ in range(60):
        time.sleep(0.05)
        if not p.isalive():
            break
    else:
        try:
            p.kill()
        except Exception:
            pass
    if r['frame'] is None:
        raise RuntimeError('%s: no first frame within %.1fs' % (kind, timeout))
    return r


def fmt(r):
    return 'setup %.1f  alt %.1f  frame %.1f ms' % (r['setup'], r['alt'], r['frame'])


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument('--library', default=r'D:\glx\Music')
    ap.add_argument('--rust', default=DEFAULT_RUST)
    ap.add_argument('--node', default=shutil.which('node') or 'node')
    ap.add_argument('--runs', type=int, default=5)
    ap.add_argument('--rows', type=int, default=40)
    ap.add_argument('--cols', type=int, default=140)
    ap.add_argument('--work', default=os.path.join(os.environ.get('TEMP', '.'), 'tp-firstframe-bench'))
    ap.add_argument('--cold', action='store_true', help='also print one cold (no meta-cache) run per side')
    a = ap.parse_args()
    if not os.path.isfile(a.rust):
        sys.exit('missing %s (run cargo build --release first)' % a.rust)
    if not os.path.isdir(a.library):
        sys.exit('library not found: %s' % a.library)
    node_exe = shutil.which(a.node) or a.node
    rustcfg, nodeapp = setup_workspace(a.work, a.library)
    node_script = os.path.join(nodeapp, 'player.js')
    results = {'rust': [], 'node': []}

    if a.cold:
        for name in ('rustcfg', 'nodeapp'):
            m = os.path.join(a.work, name, 'meta-cache.json')
            if os.path.exists(m):
                os.remove(m)
        print('== cold (no meta-cache) ==')
        for kind in ('rust', 'node'):
            r = measure(kind, a.rust, node_exe, node_script, a.library, rustcfg, a.rows, a.cols)
            print('%-4s %s' % (kind, fmt(r)))

    for kind in ('rust', 'node'):
        r = measure(kind, a.rust, node_exe, node_script, a.library, rustcfg, a.rows, a.cols)
        print('%s warm-up: %s' % (kind, fmt(r)))
    for i in range(a.runs):
        for kind in ('rust', 'node'):
            r = measure(kind, a.rust, node_exe, node_script, a.library, rustcfg, a.rows, a.cols)
            results[kind].append(r)
            print('%d %-4s %s' % (i + 1, kind, fmt(r)))
    print('== median (%d runs, %dx%d, warm meta-cache) ==' % (a.runs, a.cols, a.rows))
    for kind in ('rust', 'node'):
        med = {k: statistics.median(x[k] for x in results[kind]) for k in ('setup', 'alt', 'frame')}
        print('%-4s setup %.1f  alt %.1f  frame %.1f ms' % (kind, med['setup'], med['alt'], med['frame']))


if __name__ == '__main__':
    main()
