# Assets

Compile-time resources of `tpms-app`. `fonts/` has its own [README](fonts/README.md).

## Icon (P0-14)

| File | Purpose | Bytes | SHA-256 |
| --- | --- | ---: | --- |
| `icon.ico` | Windows icon resource: PNG frames at 16, 24, 32, 48, 64, 256 px | 6,858 | `74358cc79b88f07636ffa0c64c48e58b7800a41835d668944825d12341d8d710` |
| `icon-64.rgba` | 64x64 RGBA pixels embedded in the binary for the window icon (`ViewportBuilder::with_icon`) | 16,384 | `7e86b4ed94b1b828025a6c9f80d8f26c98324ac86c8015ed4f8bd2595c6fe670` |
| `make_icon.py` | The generator for both files (standard library only, deterministic) | 4,407 | `f2b6c379450803866fa5b76db0b04f57162e0958ec8209f40875c6ae16ea0e6d` |

Design: a rounded square with a vertical blue gradient (`#4C8DFF` to `#1B4FD8`) and a
bold white "T", drawn supersampled so the edges are antialiased. Regenerate with:

```powershell
python crates\tpms-app\assets\make_icon.py
```

The `.ico` holds PNG-compressed frames (supported since Windows Vista); `rc.exe` embeds
them as six `RT_ICON` images behind one `RT_GROUP_ICON`. `build.rs` also adds the
manifest and version resource; see `app.manifest` and `build.rs`.
