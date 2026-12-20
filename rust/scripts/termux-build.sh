#!/data/data/com.termux/files/usr/bin/sh
# 在 Termux 内原生构建 Rust 版 tp（cargo build --release）。
#
# 为什么需要这个脚本：非 Windows 平台的 TLS 用 rustls + ring，ring 的
# cc-rs 构建脚本会调用 `<target>-clang` 并传不带 API 级别的三元组
# （如 x86_64-linux-android）；而 Termux 的 bionic 头文件要求带 API 级别
# （如 x86_64-unknown-linux-android24），否则报
# "Unversioned target triples are not supported!"。
# 这里生成一个包装 clang 的脚本，把 --target=<rust host 三元组> 换成
# `clang -dumpmachine` 给出的 Termux 默认三元组，并设置 CC_/AR_ 环境变量。
#
# 用法（在仓库 rust/ 目录或任意目录执行均可）：
#   sh rust/scripts/termux-build.sh            # 等同 cargo build --release -j 1
#   sh rust/scripts/termux-build.sh --offline  # 离线构建（已 vendor 依赖时）
# 低内存设备（<= 6 GB）建议并行度 1，可用 TP_BUILD_JOBS 覆盖。
set -eu
cd "$(dirname "$0")/.."

HOST="$(rustc -vV | sed -n 's/^host: //p')"
[ -n "$HOST" ] || { echo "termux-build: 找不到 rustc host 三元组" >&2; exit 1; }
ENVNAME="$(printf '%s' "$HOST" | tr '-' '_')"       # x86_64_linux_android / aarch64_linux_android
VER_TRIPLE="$(clang -dumpmachine)"                  # 例：x86_64-unknown-linux-android24
WRAP="${TMPDIR:-$PREFIX/tmp}/tp-cc-wrapper.sh"

printf '%s\n' \
  '#!/system/bin/sh' \
  'n=$#' \
  'i=0' \
  'while [ $i -lt $n ]; do' \
  '  a=$1; shift' \
  '  case "$a" in' \
  "    --target=$HOST) a=\"--target=$VER_TRIPLE\" ;;" \
  '  esac' \
  '  set -- "$@" "$a"' \
  '  i=$((i+1))' \
  'done' \
  'exec clang "$@"' > "$WRAP"
chmod 755 "$WRAP"

export "CC_$ENVNAME=$WRAP"
export "AR_$ENVNAME=llvm-ar"
exec cargo build --release -j "${TP_BUILD_JOBS:-1}" "$@"
