# Bundled fonts

The two fonts in this directory are compiled into `tpms-app` with `include_bytes!`, so
there is nothing to install on the user's machine. Both are under the SIL Open Font
License 1.1 (`OFL-1.1`), which permits redistribution provided the copyright notice and
licence travel with the font. Their licence texts sit next to them and must be included
in `THIRD-PARTY-LICENSES.html` when P0-20 builds it.

| File | Family | Role | Bytes | SHA-256 |
| --- | --- | --- | ---: | --- |
| `InterVariable.ttf` | Inter (variable weight) | UI sans-serif (`FontFamily::Proportional`) | 879,708 | `4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf` |
| `Inter-LICENSE.txt` | — | Inter's OFL-1.1 text | 4,380 | `262481e844521b326f5ecd053e59b98c8b2da78c8ee1bdbb6e8174305e54935a` |
| `JetBrainsMono-Regular.ttf` | JetBrains Mono Regular | formulas and logs (`FontFamily::Monospace`) | 270,224 | `e6fd0d7e91550b3ed2b735d4312474362c4716edc4fc0577a0f61ed782d5aed1` |
| `JetBrainsMono-OFL.txt` | — | JetBrains Mono's OFL-1.1 text | 4,399 | `a76abf002c49097d146e86740a3105a5d00450b1592e820a1109a8c5680cd697` |

## Where they came from

Retrieved 2026-12-16 from the projects' own repositories:

- `https://raw.githubusercontent.com/rsms/inter/master/docs/font-files/InterVariable.ttf`
- `https://raw.githubusercontent.com/rsms/inter/master/LICENSE.txt`
- `https://raw.githubusercontent.com/JetBrains/JetBrainsMono/master/fonts/ttf/JetBrainsMono-Regular.ttf`
- `https://raw.githubusercontent.com/JetBrains/JetBrainsMono/master/OFL.txt`

Copyright notices, as they appear in the licence files:

- Inter: `Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)`
- JetBrains Mono: `Copyright 2020 The JetBrains Mono Project Authors (https://github.com/JetBrains/JetBrainsMono)`

`InterVariable.ttf` is a variable font; epaint uses its default instance (Regular).
Only the Regular weight of JetBrains Mono is bundled — bold is not needed for log lines.

## Upgrading

Replace the file and its licence text, recompute the SHA-256 above, and re-run
`cargo xtask check`. The `the_bundled_fonts_are_real_sfnt_files` test in
`crates/tpms-app/src/theme.rs` guards against a truncated or HTML-error-page download
(sfnt magic `00 01 00 00`).
