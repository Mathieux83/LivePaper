# LocalWallpaper

Fond d'ecran video/image local pour Windows, base sur mpv et native-windows-gui.

## Prerequis

- Rust 1.85 ou plus recent
- `mpv.exe` place a cote du binaire final, ou chemin absolu dans `config.json`

## Compilation

```bash
cargo build --release
```

Le binaire est dans `target/release/livepaper.exe`.

## CLI

```bash
livepaper.exe --add "C:\Wallpapers"
livepaper.exe --list
livepaper.exe --set 1
livepaper.exe --random
livepaper.exe --apply-last
livepaper.exe --stop
```

Sans argument, l'interface graphique se lance.

## Configuration

`%APPDATA%\LocalWallpaper\config.json`

```json
{
  "library": ["C:\\Wallpapers\\fond.mp4"],
  "selected": "C:\\Wallpapers\\fond.mp4",
  "mpv": "C:\\Tools\\mpv\\mpv.exe"
}
```
