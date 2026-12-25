# 隨地語音 Prompt(PromptEverywhere)

在任何視窗按一個快捷鍵就開始講話,邊講邊出現即時字幕。講完再按一次,文字就進剪貼簿,也可以設定成自動貼上。
支援 Windows、macOS、Linux,常駐在系統匣,所有設定都在圖形介面裡調整。

## 安裝

到 [Releases](../../releases) 下載對應平台的安裝包:

| 平台 | 檔案 | 備註 |
|---|---|---|
| Windows 10/11 | `*-setup.exe` 或 `*.msi` | 還沒有程式碼簽章:SmartScreen 出現警告時,點「其他資訊 → 仍要執行」 |
| macOS | `*.dmg` | 先把 app 拖進「應用程式」再打開。還沒有 Apple 開發者簽章:第一次開啟被擋下時,到「系統設定 → 隱私權與安全性」按「強制打開」。第一次錄音會詢問麥克風權限,每次更新版本後會再問一次 |
| Fedora / RHEL | `*.rpm` | `sudo dnf install ./PromptEverywhere-*.rpm` |
| Ubuntu / Debian | `*.deb` | `sudo apt install ./PromptEverywhere_*.deb` |
| 其他 Linux | `*.AppImage` | `chmod +x` 後直接執行 |

macOS 版目前是實驗性質,還沒有在實機上測試過。

## 第一次使用

打開 app 後,精靈會帶你完成 4 步:

1. **選辨識服務**:
   - 願意付一點錢:選 **Soniox**,最準,每小時約 US$0.12。
   - 想先免費用:選 **Deepgram**,註冊送 US$200 試用額度。
   - 想完全離線:選**本機模型**(即將推出)。
2. **貼上 API key** 並驗證。
3. **設定快捷鍵**。預設值:Linux `Meta+H`、Windows `Ctrl+Alt+Space`、macOS `⌥Space`。
4. **試講一句**。

之後點系統匣圖示可以開始聆聽、複製最近的紀錄、切換辨識服務或打開設定。

從舊版 kde-voice-input 升級的話,`~/.config/kde-voice-input/config.ini` 會在第一次啟動時自動轉過來,包括 API key。

## 功能與平台差異

| 功能 | Linux(KDE Wayland) | Windows | macOS |
|---|---|---|---|
| 全域快捷鍵、即時字幕、剪貼簿 | ✓ | ✓ | ✓ |
| 錄音時暫停音樂、靜音耳機 | ✓ | 開發中 | 開發中 |
| 錄音時靜音 Discord 等 app 的麥克風 | ✓ | 開發中 | ✗(系統不允許) |
| 自動貼上 | 需要 ydotool | 開發中 | 開發中 |

## 問題回報

執行紀錄存在資料夾的 `app.log`。Linux 是 `~/.local/share/prompteverywhere/app.log`。

## 開發

```
crates/core      辨識服務、斷句、繁體轉換、設定、紀錄(不碰 UI 與作業系統)
crates/platform  跟作業系統有關的整合(錄音時暫停媒體、靜音)
app/             Tauri 2 app:tray、視窗、快捷鍵、錄音;app/ui 是介面(純 HTML/JS,無建置步驟)
legacy/          舊版 Python 實作(kde-voice-input),僅供參考
```

- 測試:`cargo test --workspace`
- 介面預覽:直接用瀏覽器開 `app/ui/settings.html`,會自動改用假資料。
- 比較各辨識服務:`cargo run -p voice-core --example compare -- 錄音.wav`
- Linux 上建置 rpm/deb,不需要在主機安裝任何 `-devel` 套件,也不需要 sudo:`packaging/build-in-container.sh`(rootless podman)
- Mac 上建置並安裝到「應用程式」:`packaging/build-macos.sh --install`。會用鑰匙圈裡的 Apple 憑證簽章,之後重新建置不會再重問麥克風權限(CI 的 dmg 是 ad-hoc 簽章,每個版本仍會問一次)。
- CI:每次 push 都會建置三個平台的安裝包,放在 Actions 的 artifacts。推 `v*` tag 會建立 Release:三個平台都建置成功後才公開。
- 新增辨識服務:實作 `crates/core/src/providers` 的 `Provider` trait,再加進 `CATALOG`。
