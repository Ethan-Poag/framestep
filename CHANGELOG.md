# Changelog

## 0.3.1 - 2026-12-31

- New app icon: a line drawing of a pygmy killer whale.
- Save: an always-visible **Save** button (disk icon) at the right of the top bar and in the full-screen overlay, **File > Save**, and **Ctrl+S** (rebindable). It commits any text being typed and flushes `framestep.json`, video-frame annotations, `Screenshots/annotations.json` and the settings to disk (with fsync), then shows a green "Saved ✓ <time>" toast and a checkmark on the button. A failed write shows a red message naming each file and no confirmation. The layout never changes. Autosave writes are now fsynced too.
