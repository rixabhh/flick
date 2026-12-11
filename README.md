# Flick

**Stay in flow. Say it better.**

A private, AI-powered writing companion for Windows. Select text anywhere, type a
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
  OpenAI-compatible endpoint. Keys are stored locally and rotated automatically.
- **Fast, keyboard-first** — starts with Windows if you want, lives in the tray,
  and pauses with one click.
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

## Build

Requires Rust 1.85+ (edition 2024) and the MSVC toolchain.

```bash
cargo build --release
./target/release/flick.exe
```

Data lives in `%USERPROFILE%\.flick`:

- `config.json` — provider, model, keys, behavior
- `commands.json` — your commands
- `analytics.json` — per-day command counts
- `flick.log` — local log

## Architecture

- `src/main.rs` — Slint window, state, callbacks
- `src/ui/app.slint` — the whole interface
- `src/engine.rs` — raw keyboard hook, trigger buffer, command execution
- `src/api.rs` / `src/providers.rs` — provider catalog and model calls
- `src/actions.rs` — grab, rewrite, replace, undo, clipboard flow
- `src/win.rs` — Win32 clipboard, keystroke injection, tray
- `src/config.rs` / `src/shared.rs` — persistence, logs, toasts
- `src/analytics.rs` — command analytics

## Roadmap to v2 parity

- [x] Global trigger hook, clipboard grab, in-place replace, undo
- [x] Provider catalog, live model fetch, key rotation and retry
- [x] Custom AI/local commands, search and analytics
- [x] Frameless compact utility window, tray, pause/resume, hot-reload config
- [ ] Reply composer (selection → tone → draft → copy/insert)
- [ ] Dictation (microphone capture, local or cloud transcription)
- [ ] Global shortcuts with conflict validation
- [ ] Local history, saved entries, copy last result
- [ ] Diagnostics export, app exclusions, import/export commands

## License

MIT. Speech models keep their upstream licenses; Flick links to them from the
Models screen when that lands.
