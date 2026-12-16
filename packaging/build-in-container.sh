#!/usr/bin/env bash
# 在容器裡建置 PromptEverywhere,主機不需要安裝任何 -devel 套件,也不需要 sudo。
#
#   packaging/build-in-container.sh            # 出 rpm(在 target/container/release/bundle/rpm/)
#   packaging/build-in-container.sh cargo test # 在容器裡跑任意指令
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

IMAGE=prompteverywhere-build:f44
if ! podman image exists "$IMAGE"; then
  podman build -t "$IMAGE" -f packaging/Containerfile.build packaging/
fi

if [ $# -eq 0 ]; then
  set -- cargo tauri build --bundles rpm,deb
fi

# label=disable:不要為了掛載而改動專案資料夾的 SELinux 標籤
exec podman run --rm -it \
  --security-opt label=disable \
  -v "$PWD":/src -w /src/app \
  -v prompteverywhere-cargo:/opt/cargo/registry \
  -e CARGO_TARGET_DIR=/src/target/container \
  "$IMAGE" "$@"
