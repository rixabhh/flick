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
| Typed `!command` detection | Implemented on Windows; portable adapter in verification | `trigger.rs`, `key_hook.rs` | Windows uses raw input; macOS/Linux use the isolated layout-aware listener and must pass native CI/runtime acceptance |
| Safe capture/replace/undo | Partial | `active_target.rs`, `replacer.rs` | Content-free active-window identity and strict matching are implemented; protected-field handling and transaction wiring remain |
| AI providers and key rotation | Implemented | `ai_client.rs` | Provider coverage, rotation, native OS credential storage, and one-time plaintext migration are implemented |
| Custom AI/local/shell commands | Implemented | `commands.rs` | Add import/export and stricter validation |
| Tray, pause, analytics, updates | Implemented on Windows; partial elsewhere | `tray.rs`, `history.rs` | Analytics/config are portable; attach native tray and installer-aware update handling on macOS/Linux |
| Fixed Slint surface system | In progress | Svelte companion surfaces | Implement the dimensions and interaction contract in `FLICK_UI_SPEC.md` |
| Reply composer | Implemented; native runtime verification in progress | `composer.rs`, `ReplyComposer.svelte` | Explicit selection capture, in-memory context, prompt isolation, tone/refinement generation, editable copy, strict target-verified insert, preview mode, pinned geometry, and native shortcuts are wired; complete macOS/Linux runtime acceptance before release |
| Dictation | Not implemented | `dictation.rs`, `dictation_provider.rs` | Port microphone capture, local/cloud transcription, Granola-style opt-in Smart context hints, cleanup, corrections, and insertion |
| Speech model library | Not implemented | `model_catalog.rs`, `models.rs` | Port verified catalog, resumable downloads, hashes, install/remove, and capability filters |
| Global shortcut manager | Partial | `shortcuts.rs`, `key_hook.rs` | Pure Rust normalization, reserved-key checks, duplicate validation, and persisted defaults are implemented; recording UI and raw-input dispatch remain |
| Smart context | Partial | Granola-style active-app context pattern | Bounded text shaping and transient vocabulary extraction are implemented; native accessibility capture, exclusions, permission UI, and OCR fallback remain |
| Local history and saved items | Not implemented | `history.rs`, `History.svelte` | Add opt-in persistence, search, save, copy, clear, and limits |
| Privacy/safety controls | Partial | `diagnostics.rs`, settings | Provider credentials are in the OS store and Reply exclusions fail closed; add history policy, recording retention, credential removal, and redacted diagnostics |
| Internationalization | Not implemented | `i18n.js` | Add typed localization catalog after core surfaces stabilize |
| Release and platform coverage | In progress | workflows and release scripts | Native verify matrix and gated packaging exist for Windows x64, macOS ARM64/x64, and Linux x64; native CI, signing credentials, and runtime acceptance remain required before publishing |

## Delivery phases

1. **Fixed surface foundation** — Slint tokens; 560 x 440 settings shell;
   320 x 440/210 reply surface; 184 x 32 HUD; stable window/platform boundary.
2. **Target and shortcut foundation** — verified selection capture, platform-neutral
   active-target abstraction, shortcut recording, conflict validation, and injected-input suppression.
3. **Reply workflow** — implemented from selection to tone/custom intent to editable
   draft to copy or verified insert, including pinned mode. Remaining acceptance:
   native macOS/Linux permission behavior and composer-local keyboard accelerators.
4. **Dictation and models** — microphone lifecycle, HUD levels, transcription
   worker isolation, local/cloud providers, model catalog, and download verification.
5. **History, privacy, and operations** — opt-in history, saved entries, copy-last,
   exclusions, diagnostics, command templates, keychain storage, and migration.
6. **Cross-platform and release** — Windows/macOS/Linux adapters, accessibility
   permissions, signed installers, notarization, CI, product site, and acceptance testing.

## Baseline verification

- `cargo test`: 14 passed on Windows on 2026-12-12.
- `cargo fmt --all --check`, workflow `actionlint`, and correctness/suspicious
  Clippy gates passed locally on Windows on 2026-12-11.
- Local unsigned package smoke build produced an 8.5 MB NSIS installer and a
  9.8 MB MSI. Public tags remain gated on Authenticode, Developer ID signing,
  Apple notarization, and successful native builds for all release targets.
- A Windows-hosted Linux cross-check reached the expected native `fontconfig`
  sysroot boundary; authoritative Linux/macOS compilation runs on native CI.
- Current warnings are tracked technical debt; there are no baseline test failures.
- Windows rendered smoke testing verified the Settings surface at 560 x 440,
  Reply at 320 x 440, pinned Reply at 320 x 210, draft editing, copy feedback,
  and fail-closed insertion when the source target is unavailable.
- A live migration moved legacy plaintext provider keys into Windows Credential
  Manager, removed every key from serialized JSON, and reloaded the same key
  count into the running Services UI without exposing credential contents.
- New phases must add unit coverage for service logic and interaction coverage for
  critical selection, shortcut, clipboard, and persistence paths.
