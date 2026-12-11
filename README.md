# Flick

**Stay in flow. Say it better.**

A private, AI-powered writing companion for Windows, macOS, and Linux. Select text anywhere, type a
short command, and Flick rewrites it in place — no tab switching, no copy-paste
dance. Built as a native Rust desktop app with [Slint](https://slint.dev).

> **Status:** this branch is the native Rust + Slint rewrite. The v2 Tauri/Svelte
> implementation remains available in the repository history. Feature parity work
> is tracked below.

## What Flick does

- **Rewrite anywhere** — type `!fix`, `!formal`, `!shorter`, or your own command
  after any text in any app. Flick grabs the text, sends only that text to your
  chosen provider, and replaces it in place.
- **Bring your own key** — Google Gemini, Groq, OpenRouter, NVIDIA NIM, Cerebras,
  Mistral, SambaNova, Hugging Face, Together AI, OpenCode Zen, or any
  OpenAI-compatible endpoint. Keys live in the operating system credential
  manager and are rotated automatically.
- **Fast, keyboard-first** — native Rust input adapters keep the app light and
  avoid a browser runtime.
- **Private by default** — no telemetry. Text is only sent to the provider you
  configure, and only when you run a command.

## Commands

| Command | What it does |
| --- | --- |
| `!fix` | Fix grammar, spelling, and punctuation |
| `!formal` | Make the wording professional |
| `!casual` | Make the wording relaxed |
| `!shorter` | Make the writing concise |
| `!longer` | Add useful detail |
| `!rephrase` | Express the same idea more clearly |
| `!bullet` | Turn text into a list |
| `!translate:spanish` | Translate into the named language |

Local commands insert fixed text instead of calling a model. Create and edit
commands on the **Commands** page.

## Build and platform prerequisites

Requires stable Rust with edition 2024 support. Windows uses the MSVC toolchain.
macOS global triggers require Accessibility permission. Linux builds require
X11 development libraries; the current global listener supports X11 sessions,
while Wayland global-input support remains a release blocker.

```bash
cargo build --release
cargo test --locked
```

Run `target/release/flick.exe` on Windows or `target/release/flick` on macOS/Linux.
Data lives in `~/.flick` (`%USERPROFILE%\.flick` on Windows):

- `config.json` — non-secret provider, model, and behavior settings
- `commands.json` — your commands
- `analytics.json` — per-day command counts
- `flick.log` — local log

## Architecture

- `src/main.rs` — Slint window, state, callbacks
- `src/ui/app.slint` — the whole interface
- `src/engine.rs` — native Windows raw-input engine
- `src/engine_portable.rs` — macOS/Linux layout-aware trigger engine
- `src/api.rs` / `src/providers.rs` — provider catalog and model calls
- `src/secrets.rs` — OS-native credential storage and legacy key migration
- `src/actions.rs` — grab, rewrite, replace, undo, clipboard flow
- `src/win.rs` — Win32 clipboard, keystroke injection, tray
- `src/win_portable.rs` — macOS/Linux clipboard, focus guard, and input injection
- `src/config.rs` / `src/shared.rs` — persistence, logs, toasts
- `src/analytics.rs` — command analytics

## Roadmap to v2 parity

- [x] Global trigger hook, clipboard grab, in-place replace, undo
- [x] Provider catalog, live model fetch, key rotation and retry
- [x] Custom AI/local commands, search and analytics
- [x] Frameless compact utility window, tray, pause/resume, hot-reload config
- [x] Reply composer (selection → tone → draft → copy/verified insert)
- [ ] Dictation (microphone capture, local or cloud transcription)
- [ ] Global shortcuts with conflict validation
- [ ] Local history, saved entries, copy last result
- [ ] Diagnostics export, app exclusions, import/export commands

## Downloads and releases

The release workflow builds native artifacts on each operating system:

- Windows x64: signed NSIS `.exe` and WiX `.msi`
- macOS: signed and notarized `.app` and `.dmg` for Apple Silicon and Intel
- Linux x64: `.AppImage` and `.deb`

Manual workflow runs create test packages but do not publish a release. A `v*`
tag only publishes after every native build succeeds, the tag matches the Cargo
version, Windows Authenticode secrets are present, Apple Developer ID signing and
notarization succeed, and SHA-256 checksums are generated.

## License

MIT. Speech models keep their upstream licenses; Flick links to them from the
Models screen when that lands.
