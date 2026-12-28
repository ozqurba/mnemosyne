# Mnemosyne

> "...a block of wax... the gift of Memory, the mother of the Muses." (Plato, *Theaetetus*)

A detective board for investigations: link graph in the middle, case info on the left,
screenshots and notes on the right. Plan and roadmap: [PLAN.md](PLAN.md).

## Install

```bash
./install.sh
```

Builds a release binary and installs it for your user (`~/.local/bin`, app menu, icon).
Needs Rust (`rustup`), Node 20+ and the WebKitGTK dev packages:

```bash
sudo dnf install webkit2gtk4.1-devel gtk3-devel librsvg2-devel libappindicator-gtk3-devel libsoup3-devel
```

## Run while developing

```bash
npm install
npm run tauri dev
```

| Variable / flag | What it does |
|---|---|
| `MNEMOSYNE_ROOT` | Folder for cases. Default: `~/panopticon/evidence` (git-ignored), else `~/mnemosyne-cases` |
| `--case <slug>` or `MNEMOSYNE_CASE` | Open this case at start |

## Desktops

Runs on Wayland (Hyprland, Sway, GNOME, KDE) and X11. At start it sets safe WebKitGTK
defaults (`WEBKIT_DISABLE_DMABUF_RENDERER=1`, `GDK_BACKEND=wayland,x11`, and NVIDIA fixes);
anything you set yourself wins. The window has no minimum size, so tiling layouts work.

Hyprland draws every window a little see-through if `active_opacity` is below 1.
To keep the board solid:

```lua
hl.window_rule({ match = { class = "mnemosyne" }, opacity = "1 override" })
```

## Use

| Key | Action |
|---|---|
| Double-click graph, `A` | Add node |
| `L` | Link two selected nodes (first → second) |
| `Del` | Delete selected |
| `F` | Fit graph |
| `N` | New note |
| `Ctrl+V` | Paste a screenshot (photo) or text (note) |
| Shift+click, Shift+drag | Select many; the left panel offers Merge |

Drag a photo or note from the right panel onto a node to link it; it then appears next to that
node on the graph. Hover a node to see all its fields, notes and evidence.

Every photo is hashed (SHA-256), saved once as `shots/<sha256>.<ext>`, and written to the case's
`MANIFEST.csv` with its UTC time. Removing a photo from the board never deletes the file.

## Case folder

```
<root>/<slug>/mnemosyne.db   SQLite: nodes, links, sources, photos, notes
<root>/<slug>/shots/         original screenshots
<root>/<slug>/imports/       raw tool output (coming with the tool adapters)
<root>/<slug>/MANIFEST.csv   file,sha256,source_url,archive_url,captured_at_utc,captured_by,note
```

---

## Türkçe özet
Mnemosyne bir dedektif masası: ortada grafik, solda vaka bilgisi, sağda ekran görüntüleri ve notlar. `./install.sh` derleyip kullanıcıya kurar (sudo gerekmez, menüde görünür). Hyprland dahil her Wayland ve X11 masaüstünde çalışır. Hyprland'de saydamlık istemiyorsan yukarıdaki pencere kuralını ekle. Fotoğraflar SHA-256 ile saklanır ve `MANIFEST.csv`'ye yazılır; panodan kaldırmak dosyayı silmez.
