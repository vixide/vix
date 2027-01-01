# Lessons from other projects

Studies of other projects, written to decide what Vix should adopt, what it
should not copy, and why. Each page cites its evidence, ranks its lessons by
value over effort, and names the tasks that adopt them. A lesson becomes a
requirement only through a task and the spec that task changes; these pages
are advice, not specs of Vix's behavior.

For feature-by-feature comparisons of one Vix area with one product, see
[`spec/comparisons`](../comparisons/index.md).

| Project | Studied | Page | Tasks |
| ------- | ------- | ---- | ----- |
| [VSRustium](https://github.com/rokartur/vsrustium) (VS Code rebuilt in Rust on GPUI, agent-written) | 2026-12-02 | [vsrustium](vsrustium/index.md) | Run AA, T886–T895 |
| [OpenIDEA](https://github.com/l0ng-ai/openidea) (IntelliJ-style IDE, Tauri over a Rust core) | 2026-12-02 | [openidea](openidea/index.md) | Run AB, T900–T907 |
| [IntelliJ Community](https://github.com/JetBrains/intellij-community) (the IntelliJ Platform; ideas only, no code) | 2026-12-02 | [intellij](intellij/index.md) | Run IJ, T920–T929 |
| [Romacs](https://github.com/romacs-org/romacs) (GNU Emacs rebuilt as a Lisp machine in Rust; ideas only, no code) | 2026-12-09 | [romacs](romacs/index.md) | Run RX, T994–T1001 |
| [Org Mode Zero](https://github.com/ezjones/org-mode-zero) (Org mode without Emacs, a GPUI desktop editor; ideas only, no code) | 2026-12-11 | [org-mode-zero](org-mode-zero/index.md) | Run OMZ, T1007–T1019 ([plan](org-mode-zero/plan.md), [tasks](org-mode-zero/tasks.md)) |
| [Texist](https://github.com/Umukka/Texist) (a Rust library of ropes, anchors and edit history for editors) | 2026-12-14 | [index/umukka/texist](index/umukka/texist/index.md) | Run TX, T1021–T1024 |
| [text-document](https://crates.io/crates/text-document) (a Qt-style rich-text document model crate) | 2026-12-14 | [index/text-document](index/text-document/index.md) | Run TD, T1025–T1027 |
| [Kuana](https://github.com/berkayakin/kuana-editor) (a GPUI IDE in Rust, JetBrains-style) | 2026-12-14 | [kuana-editor](kuana-editor/index.md) | Run KU, T1036–T1041 |
| [Lode](https://github.com/lode-notes/lode) (offline Markdown notes, Tauri and Svelte; ideas only, no code) | 2026-12-15 | [lode-notes](lode-notes/index.md) | Run LODE, T1042–T1047 |
| [TTT](https://github.com/eugenioenko/ttt) (a Go terminal IDE, Vix's closest peer) | 2026-12-15 | [ttt](ttt/index.md) | Run TTT, T1048–T1050 (and T1037) |
| [Osiris](https://github.com/tuancris/osiris) (a native AppKit and Win32 IDE derived from OpenIDEA; ideas only, no code) | 2026-12-20 | [tuancris/osiris](tuancris/osiris/index.md) | Run OSI, T1059–T1062 |
| [SozoIDE](https://github.com/vritik246800/SozoIDE) (a Rust terminal IDE with an MCP server, Vix's nearest peer after TTT; ideas only, no code) | 2026-12-20 | [vritik246800/SozoIDE](vritik246800/SozoIDE/index.md) | Run SZ, T1063–T1069 |
| [Qt](https://www.qt.io/development/qt-framework/qt-bridges) for Rust (Qt Bridge and CXX-Qt, assessed for a `vix-qt` front end) | 2026-12-20 | [qt](qt/index.md) | Run QT, T1070–T1073 |
| [OpenEMR Rust](https://github.com/openemr-rust/openemr-rust) (OpenEMR 8.6.0 rewritten in Rust on Axum, Axa, `sqlx`, PostgreSQL 19 and SvelteKit 3; ideas only, no code) | 2026-12-21 | [openemr-rust](openemr-rust/index.md) | Run OEMR, T1074–T1080 |
| [Winc](https://github.com/DEEIX-AI/Winc) (a small, fast desktop editor in Rust with its own toolkit; ideas only, no code) | 2026-12-23 | [deeix-ai/winc](deeix-ai/winc/index.md) | Run WINC, T1081 (and T996) |
| [Wu](https://github.com/dstrml/wu) (a Zed fork with a panel for coding agents; ideas only, no code) | 2026-12-23 | [dstrml/wu](dstrml/wu/index.md) | Run WU, T1082–T1084 |
| [RSCode](https://github.com/rokartur/rscode) (VSRustium renamed, a follow-up to the first study; ideas only, no code) | 2026-12-23 | [rokartur/rscode](rokartur/rscode/index.md) | Run RSC, T1085–T1086 |
| [c1ph3r-1337/rscode](https://github.com/c1ph3r-1337/rscode) (a small GPUI editor for Rust projects, unrelated to the RSCode above; ideas only, no code) | 2026-12-24 | [c1ph3r-1337/rscode](c1ph3r-1337/rscode/index.md) | Run CPH, T1100–T1102 |
| [Orgamnesia](https://github.com/thomas-louvigne/orgamnesia) (a personal wiki in Org and Markdown, "the essentials of Obsidian, lighter"; ideas only, no code) | 2026-12-27 | [thomas-louvigne/orgamnesia](thomas-louvigne/orgamnesia/index.md) | Run ORGA, T1105–T1116 |
| [Fulgur](https://github.com/fulgur-app/Fulgur) (a fast GPUI desktop editor with encrypted sync; ideas only, no code) | 2026-12-27 | [fulgur-app/fulgur](fulgur-app/fulgur/index.md) | Run FULG, T1118–T1136 |
| [Andesine](https://github.com/vriteio/andesine) (a web knowledge base, CMS and docs workspace; ideas only, no code) | 2026-12-16 | [andesine](andesine/index.md) | Run AND, T1053–T1055 |
| [datarig](https://github.com/DokaDev/datarig) (a terminal database client and SQL editor in Rust; ideas only, no code) | 2027-01-01 | [dokadev/datarig](dokadev/datarig/index.md) | Run RIG, T1160–T1184 |
