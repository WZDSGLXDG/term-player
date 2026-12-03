'use strict';
// 远程库客户端：把 share-music 的 /api/list 递归抓成本地扫描同形的 song 列表，
// 每首歌带 url（/media?...&mp3=1&t=...），播放交给 mpv 直接拉流。
const path = require('path');

const REMOTE_PREFIX = 'remote:/';

function baseOf(base) {
  return String(base || '').replace(/\/+$/, '');
}

async function getJson(base, token, rel) {
  const u = new URL(baseOf(base) + '/api/list');
  u.searchParams.set('t', token);
  if (rel) u.searchParams.set('path', rel);
  // 服务挂了/网络卡住时别把整个启动拖死：每个请求 15 秒
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), 15000);
  try {
    const r = await fetch(u, { signal: ctrl.signal, headers: { accept: 'application/json' } });
    if (!r.ok) {
      const txt = await r.text().catch(() => '');
      throw new Error(`远程库返回 ${r.status}${txt ? '：' + txt.slice(0, 80) : ''}`);
    }
    return await r.json();
  } catch (e) {
    if (e && e.name === 'AbortError') throw new Error('远程库超时（15 秒没响应）');
    throw e;
  } finally {
    clearTimeout(timer);
  }
}

function toSong(base, token, mp3, relDirPosix, f, bitrate) {
  const rel = f.path;
  const name = f.name;
  const dot = name.lastIndexOf('.');
  const ext = dot > 0 ? name.slice(dot).toLowerCase() : '';
  const baseName = dot > 0 ? name.slice(0, dot) : name;
  const br = Number.isFinite(Number(bitrate)) && Number(bitrate) > 0 ? '&br=' + Math.round(Number(bitrate)) : '';
  const url = baseOf(base) + '/media?path=' + encodeURIComponent(rel) + (mp3 ? '&mp3=1' : '') + br + '&t=' + encodeURIComponent(token);
  const lyricUrl = baseOf(base) + '/api/lyrics?path=' + encodeURIComponent(rel) + '&t=' + encodeURIComponent(token);
  return {
    path: REMOTE_PREFIX + rel,
    base: baseName,
    name,
    ext,
    relDir: relDirPosix ? relDirPosix.split('/').join(path.sep) : '',
    relPath: rel,
    size: f.size || 0,
    mtime: 0,
    url,
    lyricUrl,
  };
}

// 取歌词原文：404 表示这首没有（返回 null），其余错误抛出去
async function fetchText(url) {
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), 15000);
  try {
    const r = await fetch(url, { signal: ctrl.signal, headers: { accept: 'text/plain' } });
    if (r.status === 404) return null;
    if (!r.ok) throw new Error(`歌词请求返回 ${r.status}`);
    return await r.text();
  } catch (e) {
    if (e && e.name === 'AbortError') throw new Error('歌词请求超时（15 秒没响应）');
    throw e;
  } finally {
    clearTimeout(timer);
  }
}

// 广度优先逐目录抓；单目录失败不致命（跳过继续），深度/数量都有上限防跑飞
async function scanList({ base, token, mp3 = true, bitrate = 0, depth = 12, onProgress } = {}) {
  if (!base) throw new Error('没有远程地址');
  if (!token) throw new Error('没有远程 token');
  const first = await getJson(base, token, '');
  const queue = [{ rel: '', data: first }];
  const out = [];
  while (queue.length) {
    const { rel, data } = queue.shift();
    for (const f of data.files || []) out.push(toSong(base, token, mp3, rel, f, bitrate));
    if (out.length > 20000) break;
    const segs = rel ? rel.split('/').length : 0;
    if (segs >= depth) continue;
    for (const d of data.dirs || []) {
      try {
        queue.push({ rel: d.path, data: await getJson(base, token, d.path) });
      } catch { /* 单个目录失败先跳过 */ }
    }
    if (onProgress && out.length) onProgress(out.length);
  }
  out.sort((a, b) => a.path.localeCompare(b.path, 'zh-Hans-CN', { numeric: true }));
  return out;
}

module.exports = { scanList, toSong, fetchText };
