# Tinycast for Windows (Rust + Win32 / WinRT)

Native Windows port of [abue-ammar/tinycast](https://github.com/abue-ammar/tinycast) built in **Rust** directly against **Win32, Direct2D/DirectWrite, DWM, WASAPI, ConPTY, UI Automation, and Windows Runtime (WinRT)** — zero Electron, zero WebView bloat, and strictly modular pure/OS/UI layering.

## Workspace Architecture

| Crate / Path | Layer | Role |
| --- | --- | --- |
| `crates/tinycast-core` | Pure Domain & Protocols | Zero OS-UI dependencies: calculator/units/currencies/dates, `FuzzyMatch` + `LauncherMatch` frecency ranking, `SnippetTemplateEngine`, 39-command `WindowPlacementEngine`, `ClipboardItem` models, `QuicklinkDestination`, `SystemAction` catalog, 2,136-entry `EmojiData`, `ThemeTokens` & `InterfaceMetrics`, Markdown notes parser, AI SSE / secret-redaction / MCP types, `ExtensionWire` 4-byte LE `PipeFraming`, `DictationAudioChunks` / formatter, `SyntaxHighlighter`, and portable `.tinycast-win` backup/LWW sync ledger. |
| `crates/tinycast-win32` | OS Effects & Win32/WinRT | Per-Monitor V2 DPI & Windows 11 Acrylic/Mica DWM chrome, Start Menu `.lnk` + Registry + WinRT `PackageManager` Store app discovery, `ms-settings:` pane catalog, `RegisterHotKey` + `WH_KEYBOARD_LL`/`WH_MOUSE_LL` (CapsLock Hyper Key + live `ToUnicodeEx` snippet listener), `EnumWindows` + `DWMWA_EXTENDED_FRAME_BOUNDS` window mover, SQLite `ClipboardStore` + WinRT `OcrEngine` + `SendInput` `TextInjector`, OneDrive-placeholder-safe file crawler + `ReadDirectoryChangesW` + WinRT `PdfDocument`, WASAPI volume/mic + WinRT Bluetooth Radio + power/Recycle Bin system actions, WinRT SMTC Now Playing + Win32 CPU/RAM/Net metrics, ConPTY + Job Objects shell runner, Credential Manager + DPAPI, Named Pipe single-instance IPC + `tinycast://` protocol handler, UI Automation Menu Search + password-focus guard, WinHTTP streaming AI client, offline SQLite dictionary, WinRT/ICS calendar, and WinRT camera enumeration. |
| `crates/tinycast-app` | Native UI & Multi-Role Binary | Borderless floating Direct2D/DirectWrite + DWM Acrylic Command Palette (750x475 expanded and 56pt compact bar, dark/light scrims, edge-dissolve gradient, keycaps, footer action pill, `Ctrl+K` actions menu), System Tray icon, non-activating floating Notes window, transient Volume/Message HUD, native Settings window (`--role=settings`), helper workers (`--role=clipboard-text-helper`, `--role=file-index-helper`, `--role=dictation-helper`, `--role=color-sampler`), and CLI test harness. |
| `scripts/` | Data & Migration Tooling | `gen_emoji.py` (regenerates `emoji_data.rs` from Tinycast's `EmojiData.generated.swift`), `migrate_macos_tinycast.py` (converts macOS Tinycast `settings.json` and Raycast snippet/quicklink exports), and `build_release.ps1` (release build & portable zip packaging). |

## macOS -> Windows Porting Matrix

| Tinycast Feature | macOS Implementation | Windows Port Implementation |
| --- | --- | --- |
| Command Palette Chrome | `NSPanel` + SwiftUI + Liquid Glass | `WS_POPUP \| WS_EX_TOOLWINDOW \| WS_EX_TOPMOST` + DWM Acrylic (`DWMSBT_TRANSIENTWINDOW`) + Direct2D/DirectWrite |
| Global Hotkeys & Hyper Key | `Carbon.HIToolbox` + `CGEventTap` + `IOKit.hidsystem` | `RegisterHotKey` + `WH_KEYBOARD_LL`/`WH_MOUSE_LL` (`dwExtraInfo` tagged, `CapsLock` -> `Ctrl+Alt+Shift+Win` + quick-tap `Esc`) |
| App & Settings Index | `NSWorkspace` + ExtensionKit `.appex` scan | Start Menu `.lnk` (`IShellLinkW`) + `App Paths` + WinRT `PackageManager` + `ms-settings:` catalog |
| Clipboard History & OCR | `NSPasteboard` poll + SQLite + `Vision` + `PDFKit` | `WM_CLIPBOARDUPDATE` + SQLite WAL + `ExcludeClipboardContentFromMonitorProcessing` + WinRT `OcrEngine` & `PdfDocument` |
| Snippets & Text Injection | `CGEventTap` + `IsSecureEventInputEnabled` + `AXUIElement` | `WH_KEYBOARD_LL` (`ToUnicodeEx`) + UIA `IsPassword` check + `SendInput` (`VK_BACK`, `Ctrl+V` / `KEYEVENTF_UNICODE`, `VK_LEFT`) |
| Window Management | `AXUIElement` + `CGEvent` private Space swipe | `EnumWindows` + `DWMWA_EXTENDED_FRAME_BOUNDS` border compensation + `SetWindowPos` + `Win+Ctrl+Left/Right` desktop switch |
| File Search | `getattrlistbulk` (`IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES`) + `FSEvents` | Metadata crawl skipping OneDrive cloud placeholders (`FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`) + `ReadDirectoryChangesW` |
| Custom Commands | `openpty` + `/bin/zsh` + `kill(-pid)` | Windows **ConPTY** (`CreatePseudoConsole`) + PowerShell + Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) |
| System Actions | `pmset` / AppleScript / `CoreAudio` / `IOBluetooth` | `LockWorkStation`, `SetSuspendState`, `ExitWindowsEx`, WASAPI `IAudioEndpointVolume`, `SHEmptyRecycleBinW`, Registry Theme, WinRT `Radio` |
| Widgets / Now Playing | `NowPlaying.js` (`MediaRemote.framework`) + `mach` stats | WinRT `GlobalSystemMediaTransportControlsSessionManager` + `GetSystemTimes` / `GlobalMemoryStatusEx` / `GetIfTable2` |
| Secrets & Single Instance | Keychain `SecItem*` + `ProcessLink` | Windows Credential Manager (`CredWriteW`) + DPAPI (`CryptProtectData`) + Named Pipe `\\.\pipe\TinycastWindowsIPC` |
| AI & Extensions | `URLSession` + `FoundationModels` + `<id>.tcext` (`PipeFraming`) | WinHTTP streaming SSE + loopback Ollama/OpenAI/Anthropic + same 4-byte LE JSON `PipeFraming` protocol for Windows `.exe` extensions |
| Dictionary / Sync / Backup | `DictionaryServices` SPI / `CloudKit` / `AppleArchive` | Embedded SQLite dictionary + JSON/LWW folder sync (`SyncLedger`) + portable JSON backup |

## Building, Running & Testing

```powershell
# Run all workspace unit & Win32/WinRT integration tests
cargo test --workspace

# Launch the interactive palette + system tray (Press Alt+Space to summon)
cargo run -p tinycast-app

# Run in specific multi-process role modes
cargo run -p tinycast-app -- --role=settings
cargo run -p tinycast-app -- --role=color-sampler
cargo run -p tinycast-app -- --role=clipboard-text-helper --input path\to\image.png
cargo run -p tinycast-app -- --role=file-index-helper --root C:\Users\You\Documents

# CLI headless query smoke check (calculator, emoji, search, apps, windows)
cargo run -p tinycast-app -- --cli "100 usd to eur"
cargo run -p tinycast-app -- --cli "2 + 3 * 4"

# Migrate macOS Tinycast settings or Raycast exports
python scripts/migrate_macos_tinycast.py --input mac_settings.json --output win_settings.json --kind settings
```

## License

Licensed under **AGPL-3.0-or-later**, matching upstream `abue-ammar/tinycast`.
