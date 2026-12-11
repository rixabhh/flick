# Flick UI and Window Specification

This document is the implementation contract for the native Rust + Slint rewrite.
The legacy Tauri/Svelte project in `D:\PROJECTS\flick` is a behavioral reference,
not the active implementation.

## Product direction

Flick is a compact, keyboard-first desktop utility. Its visual language is a
refined macOS floating panel: dark translucent glass, recessed wells, specular
hairlines, restrained motion, and dense calculator-like action grids. Surfaces
must feel native and intentional rather than like web pages placed in windows.

Slint is the only UI runtime. Flick does not embed a webview and does not use
Tauri, Svelte, GPUI, Electron, or a second presentation layer. Platform-native
behavior lives in focused Rust adapters underneath the Slint product surfaces.

## Product engineering principles

- **Fast:** no network or model work on the Slint event loop; windows appear
  immediately and long work reports through compact state surfaces.
- **Efficient:** one shared Rust service layer, bounded queues, lazy loading for
  speech/model subsystems, and no duplicate UI/runtime stack.
- **Minimal:** reveal advanced controls only when relevant and keep every surface
  within its fixed spatial budget.
- **Premium:** precise typography, hairlines, focus states, and motion; no generic
  dashboard styling, oversized cards, or ornamental animation.
- **Lightweight:** dependencies must earn their cost. Prefer focused Rust crates
  and OS APIs over framework-scale abstractions.

## Fixed surfaces

| Surface | Size | Radius | Behavior |
| --- | --- | --- | --- |
| Reply composer | 320 x 440 px | 14 px | Frameless, topmost, cursor-anchored or centered |
| Reply composer, pinned | 320 x 210 px | 14 px | Topmost compact readout with tone grid collapsed |
| Status/dictation HUD | 184 x 32 px | 16 px | Non-focus-stealing overlay near cursor or screen edge |
| Settings/commands | 560 x 440 px | 14 px | Frameless fixed utility window, centered |

Every surface is non-resizable. Streaming content scrolls inside fixed bounds;
it never changes the outer footprint.

## Design tokens

| Token | Dark value | Role |
| --- | --- | --- |
| `window` | `#1c1c1ed1` | Glass canvas |
| `rim` | `#ffffff24` | One-pixel outer specular edge |
| `well` | `#0000004d` | Recessed editor/context surface |
| `well-rim` | `#ffffff14` | Recessed one-pixel stroke |
| `tile` | `#ffffff12` | Secondary actions and tone tiles |
| `tile-hover` | `#ffffff21` | Hovered action |
| `tile-active` | `#ffffff2e` | Selected action |
| `accent` | `#0a84ff` | Primary action and recording activity |
| `text` | `#f5f5f7` | Primary copy |
| `secondary` | `#ebebf58c` | Hints, shortcuts, and supporting copy |

## Reply composer

The full composer has 10 px inner padding and these fixed regions: a 24 px
drag/title row, a 28 px context disclosure, a 194 px draft well, a 22 px refine
toolbar, a 3 x 2 tone grid, and a Copy/Insert execution row. Expanding context
overlays the draft area rather than resizing the window.

Tone shortcuts are Ctrl/Cmd+1 through Ctrl/Cmd+6. Ctrl/Cmd+Enter inserts into
the verified original target. Ctrl/Cmd+C copies the draft when no draft range is
selected. Escape dismisses. Custom tone replaces the refine toolbar with a
single-line prompt and Enter regenerates.

Reply context has explicit modes:

1. **Selection** (default) captures only text the user selected before invoking
   Reply.
2. **Smart context** (opt-in) reads a bounded, one-time snapshot of nearby text
   from the active app through native accessibility APIs. It shows the source
   app and a context preview, extracts useful vocabulary locally, and never runs
   inside excluded, protected, private/incognito, or Flick windows.
3. **Visible window capture** (explicit fallback) captures one active-window
   frame only when accessibility text is unavailable, shows a preview/crop,
   performs local OCR/redaction first, and sends only approved context.

Screen frames are not persisted by default. The UI must show capture state and
the operating system permission must be granted explicitly. Image-aware model
submission is a separate, explicit choice from text-only local OCR.

## Status and dictation HUD

The 184 x 32 px capsule never changes width. Transforming and transcribing use a
compact progress spinner. Listening uses four blue RMS bars. Showing the HUD
must not steal focus from the target editor.

Dictation offers a Granola-style **Smart context** toggle. When enabled, Flick
uses the same bounded native-accessibility snapshot to derive transient names,
acronyms, product terms, and nearby vocabulary as transcription hints. Raw app
text and derived hints are not persisted; the source app remains visible in the
settings/status UI and can be excluded immediately.

## Settings and command manager

The settings shell uses a 148 px sidebar and a 392 px content pane. The minimum
navigation set is Commands, Reply, Dictate, Models, and Shortcuts. Additional
parity areas such as Overview, History, Privacy, and Advanced may be grouped or
made scrollable without changing the window size.

## Interaction and accessibility rules

- All primary workflows are fully keyboard reachable.
- Focus is visible without relying only on color.
- Motion is short and state-driven; no springy or decorative layout animation.
- Destructive actions require an explicit user gesture.
- Protected fields and changed target windows are never pasted into.
- Context, drafts, recordings, and history follow the user's persistence choices.
- Windows, macOS, and Linux behavior is implemented behind platform adapters;
  platform-specific input code must not leak into product services.
