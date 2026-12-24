# Changelog

## miloExperience Philly Q4

The first version of the desktop, from December 2026. It belongs to miloOS 26.12 and needs unoKernel 1.5.0.

### Desktop

- A floating taskbar with Milo, pinned and open apps, and the time.
- A top bar with the time, notifications, small live widgets, battery, quick settings and info.
- A launcher that finds apps while you type.
- Panels of glass that bend what is behind them.
- Windows that snap to the edges, fill the screen, and move like they are on springs. Alt+Tab switches between them.
- Colors that come from the wallpaper or from one that you pick, in dark or light.
- Five photos as wallpapers, still shapes, and shapes that bounce around and can be thrown.

### Users

- A screen to sign in, and a lock screen.
- Everyone has their own wallpaper, colors and pinned apps.
- When a program wants root, the desktop asks first, and shows which program it really is.

### Apps

- **Web**, a small browser: text, links, forms, downloads, and pictures in JPEG, PNG and WebP, over secure connections with TLS 1.3.
- **Tasks** shows what uses the processor and the memory, and stops it.
- **Calculator** counts with 18 decimal digits.
- **Tailscale** connects to the devices in your own network. The quick settings have a switch for it.
- **Milo Run**, a small game.
- Python, the terminal, files, the editor and settings come with unoKernel, and the launcher shows them too.

### Known limits

- Tested only in a virtual machine, not on real hardware.
- Web shows pages in its own look. It has no page styles (CSS), no JavaScript and no logins yet.
- A window that fills the whole screen could imitate the desktop, so look twice before typing a password.
- There is no graphics acceleration, and no control over the brightness of the screen.
