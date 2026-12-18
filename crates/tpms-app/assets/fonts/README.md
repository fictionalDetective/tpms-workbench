# Bundled fonts

The two fonts in this directory are compiled into `tpms-app` with `include_bytes!`, so
there is nothing to install on the user's machine. Both are under the SIL Open Font
License 1.1 (`OFL-1.1`), which permits redistribution provided the copyright notice and
licence travel with the font. Their licence texts sit next to them and are embedded in
`THIRD-PARTY-LICENSES.html` by `cargo xtask dist` (P0-20).

Two more font licences are vendored here only so `cargo xtask dist` can reproduce them
in `THIRD-PARTY-LICENSES.html` (D-002 Amendment 1): egui's default fonts come from the
`epaint_default_fonts 0.38.1` crate and are compiled into `tpms-app` too, so their
licence texts must ship with the binary. `Ubuntu-Light-UFL.txt` and `NotoEmoji-OFL.txt`
are verbatim copies of `fonts/UFL.txt` and `fonts/OFL.txt` from that crate.

| File | Family | Role | Bytes | SHA-256 |
| --- | --- | --- | ---: | --- |
| `InterVariable.ttf` | Inter (variable weight) | UI sans-serif (`FontFamily::Proportional`) | 879,708 | `4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf` |
| `Inter-LICENSE.txt` | — | Inter's OFL-1.1 text | 4,380 | `262481e844521b326f5ecd053e59b98c8b2da78c8ee1bdbb6e8174305e54935a` |
| `JetBrainsMono-Regular.ttf` | JetBrains Mono Regular | formulas and logs (`FontFamily::Monospace`) | 270,224 | `e6fd0d7e91550b3ed2b735d4312474362c4716edc4fc0577a0f61ed782d5aed1` |
| `JetBrainsMono-OFL.txt` | — | JetBrains Mono's OFL-1.1 text | 4,399 | `a76abf002c49097d146e86740a3105a5d00450b1592e820a1109a8c5680cd697` |
| `Ubuntu-Light-UFL.txt` | Ubuntu Light (egui default) | Ubuntu Font Licence 1.0 text, vendored from `epaint_default_fonts` | 4,673 | `2f0015108d68627bd788d313f529c21ff4da2c2c42a5e1f3883acc83480f9002` |
| `NotoEmoji-OFL.txt` | Noto Emoji (egui default) | OFL-1.1 text, vendored from `epaint_default_fonts` | 4,301 | `6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2` |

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
