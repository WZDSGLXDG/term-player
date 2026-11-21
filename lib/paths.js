'use strict';
// 路径规范化：缓存键、续播匹配都用同一个写法。
// Windows 文件名大小写不敏感，D:\Glx\Music 和 D:\glx\Music 是同一个文件；
// 不统一的话缓存会存成两份（各自命中不了）、上次听到哪也对不上。
const path = require('path');

const CASE_INSENSITIVE = process.platform === 'win32';

function pathKey(p) {
  const abs = path.resolve(String(p || ''));
  return CASE_INSENSITIVE ? abs.toLowerCase() : abs;
}

module.exports = { pathKey, CASE_INSENSITIVE };
