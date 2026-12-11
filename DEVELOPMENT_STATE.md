# Flick Native Rewrite — Development State

The active rewrite is `C:\Users\Rishabh Singh\Flick`. The legacy implementation
in `D:\PROJECTS\flick` remains read-only reference material for behavior, edge
cases, tests, and release requirements.

## Architecture boundary

The product is pure Rust + Slint. Tauri, Svelte, webviews, GPUI, and any legacy
frontend/runtime code are explicitly out of scope. Legacy modules are used to
identify capabilities and failure modes only; each capability is rebuilt behind
small Rust service and platform-adapter boundaries suitable for a fast, minimal,
premium desktop utility.

## Feature parity matrix

| Capability | Rewrite status | Legacy reference | Required direction |
| --- | --- | --- | --- |
| Typed `!command` detection | Implemented | `trigger.rs`, `key_hook.rs` | Keep, then isolate behind platform input adapter |
| Safe capture/replace/undo | Partial | `active_target.rs`, `replacer.rs` | Content-free active-window identity and strict matching are implemented; protected-field handling and transaction wiring remain |
| AI providers and key rotation | Implemented | `ai_client.rs` | Preserve provider coverage; move secrets from JSON to OS keychain |
| Custom AI/local/shell commands | Implemented | `commands.rs` | Add import/export and stricter validation |
| Tray, pause, analytics, updates | Implemented on Windows | `tray.rs`, `history.rs` | Retain; add cross-platform adapters and UI parity |
| Fixed Slint surface system | In progress | Svelte companion surfaces | Implement the dimensions and interaction contract in `FLICK_UI_SPEC.md` |
| Reply composer | Not implemented | `composer.rs`, `ReplyComposer.svelte` | Port explicit selection capture, opt-in single-window context with preview/redaction, tone generation, edit/copy/verified insert, and shortcuts |
| Dictation | Not implemented | `dictation.rs`, `dictation_provider.rs` | Port microphone capture, local/cloud transcription, Granola-style opt-in Smart context hints, cleanup, corrections, and insertion |
| Speech model library | Not implemented | `model_catalog.rs`, `models.rs` | Port verified catalog, resumable downloads, hashes, install/remove, and capability filters |
| Global shortcut manager | Partial | `shortcuts.rs`, `key_hook.rs` | Pure Rust normalization, reserved-key checks, duplicate validation, and persisted defaults are implemented; recording UI and raw-input dispatch remain |
| Smart context | Partial | Granola-style active-app context pattern | Bounded text shaping and transient vocabulary extraction are implemented; native accessibility capture, exclusions, permission UI, and OCR fallback remain |
| Local history and saved items | Not implemented | `history.rs`, `History.svelte` | Add opt-in persistence, search, save, copy, clear, and limits |
| Privacy/safety controls | Partial | `diagnostics.rs`, settings | Add exclusions, history policy, recording retention, key removal, and redacted diagnostics |
| Internationalization | Not implemented | `i18n.js` | Add typed localization catalog after core surfaces stabilize |
| Release and platform coverage | Not implemented | workflows and release scripts | Rebuild signed Windows/macOS/Linux pipelines after feature parity |

## Delivery phases

1. **Fixed surface foundation** — Slint tokens; 560 x 440 settings shell;
   320 x 440/210 reply surface; 184 x 32 HUD; stable window/platform boundary.
2. **Target and shortcut foundation** — verified selection capture, platform-neutral
   active-target abstraction, shortcut recording, conflict validation, and injected-input suppression.
3. **Reply workflow** — selection to tone/custom intent to editable draft to copy
   or verified insert, including pinned mode and full keyboard behavior.
4. **Dictation and models** — microphone lifecycle, HUD levels, transcription
   worker isolation, local/cloud providers, model catalog, and download verification.
5. **History, privacy, and operations** — opt-in history, saved entries, copy-last,
   exclusions, diagnostics, command templates, keychain storage, and migration.
6. **Cross-platform and release** — Windows/macOS/Linux adapters, accessibility
   permissions, signed installers, notarization, CI, product site, and acceptance testing.

## Baseline verification

- `cargo test`: 11 passed on Windows on 2026-12-11.
- Current warnings are tracked technical debt; there are no baseline test failures.
- New phases must add unit coverage for service logic and interaction coverage for
  critical selection, shortcut, clipboard, and persistence paths.
