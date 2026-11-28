# App icon

`lighthouse.py` draws Dossier's icon: a pixel-art lighthouse at night on a 32×32 grid, Bayer 8×8 ordered dither (the same dither as the Home hero), scaled into the macOS icon shape. It needs only numpy.

    python3 scripts/icon/lighthouse.py /tmp/icon      # writes icon-1024.png and size previews
    pnpm tauri icon /tmp/icon/icon-1024.png -o src-tauri/icons

`src-tauri/icons/icon-source.png` is the current 1024 px master.
