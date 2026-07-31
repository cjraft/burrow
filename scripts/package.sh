#!/usr/bin/env bash
# 打包分发物：构建 release 二进制，连同 install.sh / README.txt 打成 tar.gz。
# 产物：dist/burrow-{macos-arm64|linux-x86_64}.tar.gz
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."   # 切到项目根
export PATH="/opt/homebrew/bin:$PATH"

case "$(uname -s):$(uname -m)" in
  Darwin:arm64) PLATFORM="macos-arm64" ;;
  Linux:x86_64) PLATFORM="linux-x86_64" ;;
  *) echo "不支持的平台：$(uname -s)/$(uname -m)" >&2; exit 1 ;;
esac

echo "==> 构建 release（当前平台 = ${PLATFORM}）"
cargo build --release

STAGE_NAME="burrow-$PLATFORM"
STAGE="dist/$STAGE_NAME"
rm -rf "$STAGE"
mkdir -p "$STAGE"

cp target/release/burrow "$STAGE/"
cp dist/install.sh "$STAGE/"
cp dist/README.txt "$STAGE/"
chmod +x "$STAGE/install.sh" "$STAGE/burrow"

TARBALL="dist/$STAGE_NAME.tar.gz"
tar -czf "$TARBALL" -C dist "$STAGE_NAME"
rm -rf "$STAGE"

echo "==> 打包完成：$TARBALL"
echo "内容："
tar -tzf "$TARBALL"
echo
echo "发布：把 $TARBALL 上传到同名 GitHub Release asset；用户可用 curl 安装脚本安装。"
