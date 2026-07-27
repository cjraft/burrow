#!/usr/bin/env bash
# burrow installer for macOS (Apple Silicon / Intel)
set -euo pipefail

REPO="${BURROW_REPO:-cjraft/burrow}"
VERSION="${BURROW_VERSION:-latest}"
PREFIX="${BURROW_PREFIX:-}"
# When run via `curl ... | bash` there is no script file, so BASH_SOURCE is
# unset; default it to empty and resolve SCRIPT_DIR only when a path exists.
src="${BASH_SOURCE[0]:-}"
if [[ -n "$src" ]]; then SCRIPT_DIR="$(cd "$(dirname "$src")" && pwd)"; else SCRIPT_DIR=""; fi

if [[ -z "$PREFIX" ]]; then
  if [[ -w /usr/local/bin || ! -e /usr/local/bin ]]; then PREFIX="/usr/local/bin"; else PREFIX="$HOME/.local/bin"; fi
fi
mkdir -p "$PREFIX"

arch="$(uname -m)"
case "$arch" in
  arm64) asset="burrow-macos-arm64.tar.gz" ;;
  x86_64)
    echo "当前 Release 只提供 Apple Silicon (arm64) 版本，未发布 Intel (x86_64) 二进制。" >&2
    echo "请从源码构建：brew install rust && cargo build --release" >&2
    exit 1 ;;
  *) echo "不支持的 macOS 架构：$arch" >&2; exit 1 ;;
esac

stage=""
cleanup() { [[ -n "$stage" && -d "$stage" ]] && rm -rf "$stage"; }
trap cleanup EXIT

if [[ -x "$SCRIPT_DIR/burrow" ]]; then
  bin="$SCRIPT_DIR/burrow"
else
  stage="$(mktemp -d)"
  if [[ "$VERSION" == "latest" ]]; then
    url="https://github.com/$REPO/releases/latest/download/$asset"
  else
    url="https://github.com/$REPO/releases/download/$VERSION/$asset"
  fi
  echo "==> 下载 $url"
  curl --fail --location --progress-bar "$url" -o "$stage/package.tar.gz"
  tar -xzf "$stage/package.tar.gz" -C "$stage"
  bin="$(find "$stage" -type f -name burrow -perm -111 -print -quit)"
  [[ -n "$bin" ]] || { echo "安装包中找不到 burrow" >&2; exit 1; }
fi

install -m 0755 "$bin" "$PREFIX/burrow"
xattr -dr com.apple.quarantine "$PREFIX/burrow" 2>/dev/null || true

# Prefer `bw`, but never shadow an existing command, alias, function or builtin.
command_name=""
for candidate in bw burrow burrow-tui; do
  occupied=0
  # The canonical binary is expected to exist after installation.
  [[ "$candidate" == "burrow" ]] && occupied=0
  command -v "$candidate" >/dev/null 2>&1 && occupied=1
  if [[ "$candidate" == bw ]] && command -v zsh >/dev/null 2>&1; then
    zsh -f -c 'whence -v bw >/dev/null 2>&1' && occupied=1 || true
    zsh -ic 'whence -v bw >/dev/null 2>&1' 2>/dev/null && occupied=1 || true
  fi
  if [[ "$occupied" -eq 0 ]]; then command_name="$candidate"; break; fi
done
[[ -n "$command_name" ]] || command_name="burrow"
if [[ "$command_name" != "burrow" ]]; then
  ln -sfn burrow "$PREFIX/$command_name"
fi

echo "✓ 已安装：$PREFIX/burrow"
echo "✓ 启动命令：$command_name"
case ":$PATH:" in *":$PREFIX:"*) ;; *) echo "⚠ 请将 $PREFIX 加入 PATH：export PATH=\"$PREFIX:\$PATH\"" ;; esac
if ! command -v ssh >/dev/null 2>&1; then echo "⚠ 未找到 ssh；macOS 通常自带 OpenSSH。"; fi
