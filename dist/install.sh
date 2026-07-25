#!/usr/bin/env bash
# tunnel-manager 安装脚本（macOS · Apple Silicon）
# 把二进制拷到 PATH 目录、去掉 Gatekeeper 隔离标记，并检查运行前提。
set -euo pipefail

BIN_NAME="tunnel-manager"
SRC_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SRC_BIN="$SRC_DIR/$BIN_NAME"

if [[ ! -f "$SRC_BIN" ]]; then
  echo "错误：找不到二进制 $SRC_BIN（请在解压后的目录里运行本脚本）" >&2
  exit 1
fi

# 选安装目录：显式 TM_PREFIX > 可写的 /usr/local/bin > ~/.local/bin
if [[ -n "${TM_PREFIX:-}" ]]; then
  DEST_DIR="$TM_PREFIX"
elif [[ -w /usr/local/bin ]]; then
  DEST_DIR="/usr/local/bin"
else
  DEST_DIR="$HOME/.local/bin"
fi
mkdir -p "$DEST_DIR"

DEST="$DEST_DIR/$BIN_NAME"
cp "$SRC_BIN" "$DEST"
chmod +x "$DEST"
# 若经浏览器/AirDrop/邮件下载，二进制会带隔离标记导致首次运行被 Gatekeeper 拦，去掉它。
xattr -dr com.apple.quarantine "$DEST" 2>/dev/null || true

echo "✓ 已安装到 $DEST"

# 检查安装目录是否在 PATH 里
case ":$PATH:" in
  *":$DEST_DIR:"*) : ;;
  *)
    echo
    echo "⚠ $DEST_DIR 不在 PATH 里。把下面这行加到 ~/.zshrc 末尾后重开终端："
    echo "    export PATH=\"$DEST_DIR:\$PATH\""
    ;;
esac

# 检查 ssh（macOS 一般自带）
if ! command -v ssh >/dev/null 2>&1; then
  echo "⚠ 没找到 ssh（macOS 通常自带，异常情况请检查系统）。"
fi

cat <<'NEXT'

下一步：
  1) 配好 ~/.ssh/config 里的目标主机（如 cz），确保
       ssh cz 'echo ok'
     能【免密】打印 ok（靠已注册的 key / agent forwarding）。
  2) 运行：
       tunnel-manager
     首次会自动在后台拉起 daemon；按 a 新增一条隧道，选中后按 s 启动。
  3) q 退出 TUI（隧道与保活继续在后台跑）；Q 彻底关停 daemon 和所有隧道。

卸载见随附的 README.txt。
NEXT
