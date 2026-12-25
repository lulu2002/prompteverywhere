#!/usr/bin/env bash
# 在 Mac 上建置並簽章 PromptEverywhere.app。需要 Rust、Node 和 Xcode Command Line Tools。
#
#   packaging/build-macos.sh            # 只建置
#   packaging/build-macos.sh --install  # 建置後裝進 /Applications(會取代舊版)
#
# macOS 依簽章身分記住麥克風權限。ad-hoc 簽章的身分就是檔案的 hash,每次重新建置都會變成
# 「新的 app」而重問權限;用 Apple 憑證簽章,身分固定是 bundle ID + 憑證,允許一次就好。
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../app"
export PATH="$PATH:$HOME/.cargo/bin"

install=false
case "${1:-}" in
  "") ;;
  --install) install=true ;;
  *) echo "用法:$0 [--install]" >&2; exit 2 ;;
esac

# 可以自己指定 APPLE_SIGNING_IDENTITY;沒指定就從鑰匙圈找,優先用 Developer ID
if [ -z "${APPLE_SIGNING_IDENTITY:-}" ]; then
  identities=$(security find-identity -v -p codesigning)
  for kind in "Developer ID Application" "Apple Development"; do
    APPLE_SIGNING_IDENTITY=$(sed -n "s/.*\"\($kind: .*\)\"/\1/p" <<<"$identities" | head -n 1)
    [ -z "$APPLE_SIGNING_IDENTITY" ] || break
  done
fi
if [ -z "$APPLE_SIGNING_IDENTITY" ]; then
  echo "鑰匙圈裡沒有 Apple 程式碼簽章憑證。用 Xcode 登入 Apple ID 就能免費建立(Settings → Accounts → Manage Certificates)。" >&2
  exit 1
fi
export APPLE_SIGNING_IDENTITY # 蓋過 tauri.conf.json 的 ad-hoc 設定

npx --yes @tauri-apps/cli@2 build --bundles app

app="${CARGO_TARGET_DIR:-$PWD/../target}/release/bundle/macos/PromptEverywhere.app"
codesign --verify --deep --strict "$app"
requirement=$(codesign -d -r- "$app" 2>/dev/null)
if [[ "$requirement" != *'identifier "app.prompteverywhere"'*'anchor apple'* ]]; then
  echo "簽章身分不固定,macOS 會一直重問權限:$requirement" >&2
  exit 1
fi

if $install; then
  dest=/Applications/PromptEverywhere.app
  pkill -f "^$dest/Contents/MacOS/prompteverywhere" || true
  # 先複製完整份再替換,磁碟空間不足時舊版還在
  rm -rf "$dest.new"
  ditto "$app" "$dest.new"
  rm -rf "$dest"
  mv "$dest.new" "$dest"
  app=$dest
fi
echo "完成:$(cd "$app" && pwd)"
