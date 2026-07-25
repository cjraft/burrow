#!/usr/bin/env bash
# 打包分发物：构建 release 二进制，连同 install.sh / README.txt 打成 tar.gz。
# 产物：dist/tunnel-manager-macos-arm64.tar.gz
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."   # 切到项目根
export PATH="/opt/homebrew/bin:$PATH"

echo "==> 构建 release（当前 host = arm64）"
cargo build --release

STAGE_NAME="tunnel-manager-macos-arm64"
STAGE="dist/$STAGE_NAME"
rm -rf "$STAGE"
mkdir -p "$STAGE"

cp target/release/tunnel-manager "$STAGE/"
cp dist/install.sh "$STAGE/"
cp dist/README.txt "$STAGE/"
chmod +x "$STAGE/install.sh" "$STAGE/tunnel-manager"

TARBALL="dist/$STAGE_NAME.tar.gz"
tar -czf "$TARBALL" -C dist "$STAGE_NAME"
rm -rf "$STAGE"

echo "==> 打包完成：$TARBALL"
echo "内容："
tar -tzf "$TARBALL"
echo
echo "分发：把 $TARBALL 发给同事（内网 scp / 飞书均可），对方解压后运行 install.sh。"
