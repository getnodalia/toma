# Toma app icon

**Figure:** Georges Méliès. A pioneer of film editing and special effects.

**Style:** the tile is the figure's face, in flat geometric shapes, and one feature is a piece of what
the app does: one eye is the play button. Pure vector: no raster, no gradients. Nodalia icon family: one historical
figure per app, one treatment per suite. This is the official icon; Preferences offers two more
drawings of the same idea, which come from the `nodalia-app-icon` crate.

**Tile:** 512 × 512 viewBox, rounded square `rx=112`, clipped; no border or roundel.

**Provenance:** an original drawing by Nodalia, written in code in
[nodalia-design](https://github.com/getnodalia/nodalia-design)'s `packages/app-icon`. No portrait or
other picture is traced or copied.

**Linux:** the hicolor icons (`hicolor/scalable` and every PNG size) put the tile on the Nodalix
app grid, like the Colloid icons around it: a 224 px tile inside a 256 px canvas (16 px margin),
a 51.5 px corner radius and a soft shadow. Every file is made by
`tools/app-icon` in [nodalia-design](https://github.com/getnodalia/nodalia-design). macOS icons use Apple's
own grid, with a transparent margin, and the Windows `.ico` and the 1024 px render keep the
full-bleed tile. The window and taskbar icon on Windows is the 256 px
hicolor PNG, so it has the Linux margin and shadow.

## Files

| File | What |
|---|---|
| `toma.svg` | master: the vector drawing on the full-bleed tile (canonical) |
| `toma-small.svg` | lighter 512 px version; also the web favicon where there is one |
| `toma-1024.png` | 1024 px render |
| `toma-macos-512.png` | runtime Dock icon on macOS (embedded by `apps/toma/src/main.rs`) |
| `toma.icns` | macOS bundle icon (`CFBundleIconFile`) |
| `toma.ico` | Windows icon, 16–256 px (embedded in `toma.exe` by `apps/toma/build.rs`) |
| `hicolor/<size>/apps/dev.danielmiguelt.Toma.png`, `hicolor/scalable/…svg` | Linux icon theme, used by `packaging/linux/dev.danielmiguelt.Toma.desktop` |

The web app's `apps/toma-web/web/favicon.png` (128 px) comes from the same artwork.

## How the icon reaches each OS

- **macOS:** the window icon set at startup (`ViewportBuilder::with_icon`) is the Dock and app-switcher
  icon when the app runs unbundled. A future `.app` bundle points `CFBundleIconFile` at `toma.icns`.
- **Windows:** `build.rs` embeds `toma.ico` as the exe's resource icon (Explorer, Start menu,
  pinned taskbar), and the runtime icon covers the window, taskbar and Alt-Tab.
- **Linux:** the runtime icon plus `with_app_id("dev.danielmiguelt.Toma")`, which Wayland matches to
  the `.desktop` file. Install the `hicolor/` tree under `/usr/share/icons/hicolor/`, with a copy of each
  `dev.danielmiguelt.Toma.*` icon named `dev.danielmiguelt.Toma.*` (the `.desktop` file's `Icon=`), and
  the desktop file under `/usr/share/applications/`.

## Regenerate

From a checkout of [nodalia-design](https://github.com/getnodalia/nodalia-design):

```bash
python3 tools/app-icon/apply.py toma PATH/TO/toma --old PATH/TO/toma/assets/app-icon/toma-1024.png
```

It writes every file here again, each in its own format, size and grid.
