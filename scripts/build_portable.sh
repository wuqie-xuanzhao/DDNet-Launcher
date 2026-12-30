#!/usr/bin/env bash
# 构建 Linux / macOS 便携版 tar.xz 发布包与 SHA-256 校验文件。
# Windows 仍使用 scripts/build_portable.ps1（zip 包与 Inno 安装包）。
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

version="${VERSION:-}"
if [[ -z "$version" ]]; then
    version="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)"
fi
if [[ -z "$version" ]]; then
    echo "无法从 Cargo.toml 读取版本号" >&2
    exit 1
fi

case "$(uname -s)" in
    Linux) os="linux" ;;
    Darwin) os="macos" ;;
    *)
        echo "不支持的构建平台：$(uname -s)" >&2
        exit 1
        ;;
esac

case "$(uname -m)" in
    x86_64|amd64) arch="x64" ;;
    arm64|aarch64) arch="arm64" ;;
    *)
        echo "不支持的 CPU 架构：$(uname -m)" >&2
        exit 1
        ;;
esac

output_dir="${OUTPUT_DIR:-$repo_root/dist}"
binary="$repo_root/target/release/ddnet-launcher"
if [[ ! -f "$binary" ]]; then
    echo "发布二进制不存在：$binary，请先运行 cargo build --release --bin ddnet-launcher" >&2
    exit 1
fi

mkdir -p "$output_dir"
stage_dir="$(mktemp -d)"
cleanup() {
    rm -rf "$stage_dir"
}
trap cleanup EXIT

cp "$binary" "$stage_dir/ddnet-launcher"
chmod 755 "$stage_dir/ddnet-launcher"
: > "$stage_dir/.portable"

archive="$output_dir/ddnet-launcher-$version-$os-$arch-portable.tar.xz"
rm -f "$archive"
tar -C "$stage_dir" -cJf "$archive" ddnet-launcher .portable

if command -v sha256sum >/dev/null 2>&1; then
    (cd "$output_dir" && sha256sum "$(basename "$archive")" > "$(basename "$archive").sha256")
else
    (cd "$output_dir" && shasum -a 256 "$(basename "$archive")" > "$(basename "$archive").sha256")
fi

echo "Portable: $archive"
cat "$archive.sha256"
