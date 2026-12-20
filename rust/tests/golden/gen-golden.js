'use strict';
// 生成 golden 帧：用 Node 版 lib/render.js 在**合成状态**上渲染，去掉 ANSI 后存成
// rust/tests/golden/<场景>__<列>x<行>.txt。Rust 版在 tests/golden_frames.rs 里构造
// 同一份合成状态逐行比对。改渲染行为时两边都要同步这些场景。
//
// 运行：node rust/tests/golden/gen-golden.js
const fs = require('fs');
const path = require('path');
const R = require('../../../lib/render.js');
const U = require('../../../lib/ui.js');

// 冻结时间：进度条脉冲相位 & 消息过期判断都依赖 Date.now()
Date.now = () => 0;

const DIRS = [
  { name: '日V', count: 1 },
  { name: '中V', count: 1 },
  { name: '中V\\眠', count: 2 },
];

function mkMeta(extra) {
  return Object.assign({
    ok: true, codec: 'flac', sampleRate: 44100, channels: 2, bitrate: 990000,
    duration: 200, title: '', artist: '', album: '', track: '', date: '', size: 0,
  }, extra || {});
}

function mkSong(id, relDir, base, metaExtra, extra) {
  const name = base + '.flac';
  const s = {
    path: 'X:/m/' + (relDir ? relDir + '/' : '') + name,
    base, name, ext: '.flac', relDir,
    relPath: (relDir ? relDir + '\\' : '') + name,
    size: 12345678, mtime: 1700000000,
    meta: mkMeta(Object.assign({ title: base }, metaExtra || {})),
  };
  return Object.assign(s, extra || {});
}

function mkSongs() {
  return [
    mkSong(1, '中V\\眠', '第一首', {
      title: '第一首', artist: '歌手', album: '专辑', duration: 200,
    }),
    mkSong(2, '中V\\眠', '第二首歌曲名字比较长', {
      title: '第二首歌曲名字比较长', artist: '另一个人', album: '专辑二', duration: 185.5,
      codec: 'mp3', bitrate: 320000, sampleRate: 44100,
    }),
    mkSong(3, '中V', '第三首', {
      title: '第三首', artist: '某某', album: '合辑', duration: 240,
      codec: 'flac', bitrate: 1010000, sampleRate: 48000,
    }),
    mkSong(4, '日V', '第四首', {
      title: '第四首', artist: '歌手', album: '专辑', duration: 150,
      codec: 'vorbis', bitrate: 160000, sampleRate: 44100,
    }),
  ];
}

const LYRIC_TEXTS = [
  '第一句歌词 Gracefully sneaking up on me',
  '第二句歌词 他们偷偷向我靠近',
  '第三句 They just want to tear my feathers',
  '第四句 想要折断我的羽翼',
  '第五句 The golden light of the setting sun',
  '第六句 在夕阳金色的余晖下',
  '第七句 Let me be a hypocrite again',
  '第八句 我再次成为了一个伪君子',
  '第九句 I will be gone before long',
  '第十句 不久以后 我就要离开',
  '第十一句 I know I am wrong',
  '第十二句 我知道我已铸成大错',
];
function mkLrc() {
  return {
    lines: LYRIC_TEXTS.map((text, i) => ({ t: i * 10 + 1, text })),
    meta: {}, file: 'X:/m/中V/眠/第一首.lrc', score: 100,
  };
}

function baseState() {
  const songs = mkSongs();
  return {
    songs: songs.slice(), localSongs: songs.slice(), remoteSongs: [],
    lib: 'local', view: songs.slice(), sel: 1,
    playing: songs[0].slice ? songs[0] : Object.assign({}, songs[0]),
    lyricsIndex: [], lyricsReady: true, lrc: mkLrc(),
    filter: '', dirFilter: null, dirs: DIRS.slice(),
    inputMode: false, eqPanel: null,
    eqOn: false, eqGains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    eqPreamp: 0, eqBass: 0, eqTreble: 0, eqLimit: false,
    viewMode: 'lyrics', backendName: 'mpv', speed: 1, playMode: 'all',
    shuffleDeck: [], resume: null,
    message: '', messageAt: 0, scanning: false, loading: false, dirty: true,
    remoteLoading: false,
  };
}

// dir 用正斜杠：Windows / Linux 的 basename 都得到 'm'
const OPTS = { dir: 'X:/m', lyricsDirs: [], lyricsLines: 0, recursive: true, volume: 80, start: 0 };
const BACKEND = { position: 12.3, duration: 200, state: 'playing', speed: 1, volume: 80 };

function mkEq(gains, preamp, bass, treble, limit) {
  return {
    eqOn: true, eqGains: gains.slice(), eqPreamp: preamp, eqBass: bass,
    eqTreble: treble, eqLimit: limit,
  };
}

const CASES = [];
function add(name, cols, rows, fn) {
  CASES.push({ name, cols, rows, fn });
}

// --- 歌词视图 ---
add('lyrics', 100, 30, (s) => { s.viewMode = 'lyrics'; });
add('lyrics', 80, 24, (s) => { s.viewMode = 'lyrics'; });
add('lyrics', 60, 22, (s) => { s.viewMode = 'lyrics'; });
add('lyrics', 40, 20, (s) => { s.viewMode = 'lyrics'; });
add('lyrics', 200, 30, (s) => { s.viewMode = 'lyrics'; });
add('lyrics-nolrc', 100, 30, (s) => { s.viewMode = 'lyrics'; s.lrc = null; });
add('lyrics-loading', 100, 30, (s) => { s.viewMode = 'lyrics'; s.lrc = null; s.lyricsReady = false; });

// --- 列表视图 ---
add('list', 100, 30, (s) => { s.viewMode = 'list'; });
add('list', 80, 24, (s) => { s.viewMode = 'list'; });
add('list', 76, 24, (s) => { s.viewMode = 'list'; });
add('list', 60, 22, (s) => { s.viewMode = 'list'; });
add('list', 56, 20, (s) => { s.viewMode = 'list'; });
add('list', 40, 20, (s) => { s.viewMode = 'list'; });
add('list', 200, 30, (s) => { s.viewMode = 'list'; });
add('list-filtered', 100, 30, (s) => {
  s.viewMode = 'list'; s.dirFilter = '中V\\眠'; s.view = s.songs.slice(0, 2); s.sel = 1;
});
add('list-search', 80, 24, (s) => {
  s.viewMode = 'list'; s.inputMode = true; s.filter = '第二'; s.view = s.songs.slice(1, 2); s.sel = 0;
});
add('list-scanning', 80, 24, (s) => {
  s.viewMode = 'list'; s.scanning = true; s.message = '已切回本地库（4 首）'; s.messageAt = 5000;
});
add('list-nolrc', 100, 30, (s) => { s.viewMode = 'list'; s.lrc = null; });
add('list-loading', 100, 30, (s) => { s.viewMode = 'list'; s.lrc = null; s.lyricsReady = false; });
add('list-shuffle', 100, 30, (s) => { s.viewMode = 'list'; s.playMode = 'shuffle'; });
add('list-one', 100, 30, (s) => { s.viewMode = 'list'; s.playMode = 'one'; });

// --- 均衡器面板 ---
add('eq-top', 100, 30, (s) => {
  s.eqPanel = { sel: 0 }; Object.assign(s, mkEq([3, -2, 0, 4, -1, 2, 0, -3, 1, 5], -2, 3, -1, true));
});
add('eq-mid', 100, 30, (s) => {
  s.eqPanel = { sel: 5 }; Object.assign(s, mkEq([3, -2, 0, 4, -1, 2, 0, -3, 1, 5], -2, 3, -1, true));
});
add('eq-scroll', 80, 18, (s) => {
  s.eqPanel = { sel: 13 }; Object.assign(s, mkEq([12, -12, 0, 4, -1, 2, 0, -3, 1, 5], 0, 3, -1, false));
});
add('eq-off', 100, 30, (s) => { s.eqPanel = { sel: 2 }; });

// --- 远程库 ---
add('remote-list', 100, 30, (s) => {
  s.viewMode = 'list'; s.lib = 'remote';
  const r1 = mkSong(101, '', '远方的歌', null, { url: 'https://x/media?path=a&mp3=1&t=tok', ext: '.mp3', name: '远方的歌.mp3' });
  r1.meta = null; r1.size = 3456789;
  const r2 = mkSong(102, '子目录', '另一首远程', null, { url: 'https://x/media?path=b&mp3=1&t=tok', ext: '.fle', name: '另一首远程.flac' });
  r2.meta = null; r2.size = 12345678;
  s.remoteSongs = [r1, r2]; s.songs = s.remoteSongs; s.view = s.remoteSongs;
  s.sel = 1; s.playing = r1; s.lrc = null;
  s.dirs = [{ name: '子目录', count: 1 }];
});
add('remote-nolrc', 100, 30, (s) => {
  s.viewMode = 'lyrics'; s.lib = 'remote';
  const r1 = mkSong(101, '', '远方的歌', null, { url: 'https://x/media?path=a&mp3=1&t=tok', ext: '.mp3', name: '远方的歌.mp3' });
  r1.meta = null; r1.size = 3456789;
  s.remoteSongs = [r1]; s.songs = s.remoteSongs; s.view = s.remoteSongs;
  s.sel = 0; s.playing = r1; s.lrc = null;
});

function capture(state, cols, rows) {
  Object.defineProperty(process.stdout, 'columns', { value: cols, configurable: true, writable: true });
  Object.defineProperty(process.stdout, 'rows', { value: rows, configurable: true, writable: true });
  let buf = '';
  const orig = process.stdout.write;
  process.stdout.write = (s) => { buf += typeof s === 'string' ? s : Buffer.from(s).toString('utf8'); return true; };
  try {
    R.setLive(state, BACKEND, OPTS, () => ({ id: state.playMode, label: state.playMode === 'one' ? '单曲' : state.playMode === 'shuffle' ? '随机' : '循环' }));
    R.setFullRedraw(true);
    R.render();
  } finally {
    process.stdout.write = orig;
  }
  return buf;
}

const strip = (s) => s.replace(/\x1b\[[0-9;?]*[a-zA-Z]/g, '');
let written = 0;
for (const c of CASES) {
  const s = baseState();
  c.fn(s);
  const raw = capture(s, c.cols, c.rows);
  const lines = raw.split('\r\n').map((l) => strip(l));
  // 最后一行可能带 render() 末尾写的光标定位/显示隐藏；剥掉 ANSI 后应为空串
  const file = path.join(__dirname, `${c.name}__${c.cols}x${c.rows}.txt`);
  fs.writeFileSync(file, lines.join('\n'), 'utf8');
  written++;
}
console.log(`wrote ${written} golden frames to ${__dirname}`);
