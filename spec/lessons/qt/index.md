# Qt front end (`vix-qt`): assessment

**Status:** assessed 2026-12-20, not started. Advice: run one bounded trial
(T1070); build the crate only after Qt Bridge for Rust has a stable release
and the maintainer says yes (T1071). Tasks T1070–T1073 in
[`tasks.md`](../../../tasks.md). The rules every front end follows are in
[`gui/spec`](../../../gui/spec/index.md).

## Advice

1. **Qt fits Vix, through Qt Bridge for Rust** (crate `qtbridge`). It builds
   under this repository's `unsafe_code = "forbid"` and drew a grid of text
   rows from a Rust model in a small probe.
2. **Not CXX-Qt directly.** Its macros put `unsafe` code in the crate that
   uses them, so the lint policy rejects it.
3. **Not yet.** The bridge is a Technology Preview whose API may still change,
   it needs a newer Qt than the Linux release runners have, and the program
   would have to ship the Qt runtime. Qt plans to leave the preview in the
   first quarter of 2027.
4. **It must earn an eighth place.** Vix has seven front ends, one of them
   qualified. Qt is worth adding only if the trial shows what no sibling has
   on Windows, macOS and Linux together: native menus, a system file dialog
   and an input method with inline preedit.

## The two bindings

| | Qt Bridge for Rust (`qtbridge`) | CXX-Qt (`cxx-qt`) |
| --- | --- | --- |
| Maker | Qt Group | KDAB |
| Version studied | 0.4.1, 2026-10-29 | 0.10.0, 2026-08-24 |
| Maturity | Technology Preview; every minor from 0.2 to 0.4 broke the API | 0.x; in production use for years, says Qt's comparison |
| License | LGPL-3.0-only or commercial | MIT or Apache-2.0 |
| Needs | Qt 6.10 or later (6.12 recommended), Rust 1.88, C++ toolchain, `qmake` on `PATH`, Qt's private headers | Qt 5.15 or Qt 6, Rust 1.85, C++ toolchain |
| Interface | QML only; Rust gives it objects, properties, signals, slots, list and table models | QML, Widgets and any C++ class you bind |
| Custom painting | none: the base types are list, table and item models and a parser-status hook | yes: subclass `QQuickPaintedItem`, with an `unsafe fn paint` |
| Under `forbid(unsafe_code)` | **builds** | **fails** |

The bridge uses CXX-Qt inside (from 0.3), so the two can share a program, but a
CXX-Qt part would bring back the `unsafe` problem. `qmetaobject`, the older
community binding, had its last release in 2023 and is not a candidate.

## What was tested

Two throwaway crates, outside the repository, on an Apple silicon Mac with
Rust 1.100 and Homebrew's Qt 6.12.1, both with `unsafe_code = "forbid"`:

- **`qtbridge` 0.4.1 built.** A 40-row `QListModel` in Rust, shown by a QML
  `Repeater`, drew monospace text with bold, box-drawing and Japanese
  characters. A slot changed a row and the window followed. `grabToImage`
  saved a PNG and the program exited cleanly.
- **`cxx-qt` 0.10.0 did not build.** A bridge with one property and one method
  gave five `unsafe_code` errors (blocks, a function, `export_name`).
- The bridge program links Qt dynamically. It also links QtTest and
  QtQuickTest, which an application does not need.

**Not tested:** a visible window (the probe ran offscreen, with Qt's software
renderer), the GPU renderer, real key presses (the slot was called from QML),
an input method, menus, dialogs, speed with a full Vix frame, Windows, Linux,
and packaging.

## How it would work

Like `vix-slint`: the unchanged `ui::draw` renders into a cell grid, the grid
becomes one model row per line, and only rows that changed are sent. Phase 1
of the [GUI plan](../../../gui/spec/index.md#phases); no editor logic in QML.

| Need | Qt piece | Open question for the trial |
| --- | --- | --- |
| Text | `Text` items placed at exact cell columns, one per style span, over rectangles for backgrounds | speed on a large window; one item per span is many items |
| Keys | `Keys.onPressed` into a slot | Option as Meta on macOS; Qt swaps Ctrl and Cmd there |
| Input method | a focused, invisible `TextInput` at the cursor, with its `preeditText` | the bridge cannot make a custom item accept an input method, so this workaround must hold |
| Menus | Qt Quick Controls `MenuBar`, built from the `vix-menu` model | native on which platforms |
| File dialog | `QtQuick.Dialogs` | none expected |
| Close box | `onClosing` runs `file.quit` | veto with unsaved changes |
| Background work | a QML `Timer` at `App::poll_interval` | none expected |

All text comes from Rust through `t!`; QML holds no user-facing words.

## Costs

- **License.** The bridge's Rust crates are linked into the program, and they
  are LGPL-3.0-only. `vix-qt` would be offered as `GPL-3.0-only`, like
  `vix-slint` and `vix-bui`: GPLv3 can take in LGPLv3 code, and it avoids
  having to offer object files for relinking. `scripts/check-binary-licenses`
  does not know `LGPL-3.0-only` yet and fails on it. This is the project's
  reading, not legal advice.
- **The Qt runtime.** Every other front end released today is one executable.
  This one needs the Qt libraries and QML modules beside it
  (`macdeployqt`, `windeployqt`, or distribution packages), with their
  license texts. Keep Qt dynamically linked.
- **Linux reach.** Ubuntu 26.04 has Qt 6.10.2 and Debian testing 6.11.2, but
  Debian 13 has 6.8.2, Ubuntu 24.04 has 6.4.2, and the release builds run on
  Ubuntu 22.04, which has 6.2.4. Packages for those would have to carry their
  own Qt.
- **Platforms.** The bridge's documentation lists Linux x86_64, Windows x64
  and macOS arm64 (experimental). Vix also releases for macOS on Intel and
  Linux on aarch64.
- **Builds.** A C++ toolchain and Qt for everyone who builds it. As a member
  of `gui/` it would break `--workspace` builds wherever Qt 6.10 is missing,
  so it starts as a workspace of its own.

## Hazards for the trial

- The bridge holds objects in `Rc<RefCell<_>>`. A `&mut self` slot that makes
  QML call back by an interrupted path can panic on a second borrow. Change
  the model, return, then notify.
- QML types take the Rust type's name, so `Grid` or `Text` would share a name
  with a Qt Quick type. Use a `Vix` prefix.
- `Text.StyledText` ignored `<span style>` colors in the probe. Use one item
  per span, which exact columns need anyway.

## When to build it

T1071 decides. Yes needs all of these; otherwise `vix-qt` stays an assessment
and this page says why:

1. `qtbridge` has a stable release (1.0, or whatever Qt calls stable).
2. The T1070 trial passed on macOS, Windows and Linux.
3. The trial showed native menus, a file dialog and an input method with
   preedit on all three.
4. The maintainer accepts a `GPL-3.0-only` program that ships Qt.

## Sources

Read 2026-12-20:

- [Technology Preview announcement](https://www.qt.io/blog/qt-bridges-technology-preview-rust-csharp) (2026-10-27)
- [Qt's comparison of the two bindings](https://www.qt.io/blog/rust-bindings-cxx-qt-vs-qt-bridge) (2026-11-24)
- [`qtbridge` documentation](https://doc.qt.io/qtbridge-rust/qtbridge/index.html)
  and [source](https://codeberg.org/qtproject/qtbridge-rust) at `ca72239`
- [CXX-Qt](https://github.com/KDAB/cxx-qt) at `9cfa8ab`
- [Qt's LGPL obligations](https://www.qt.io/development/open-source-lgpl-obligations)

A summary supplied with the request said Qt 6.1.0 or later and "x86 and ARM"
on all three systems. The documentation says 6.10 or later and the narrower
platform list above; this page follows the documentation.
