# Changelog

## miloExperience Philly Q4

The first version of the desktop, from December 2026. It belongs to miloOS 26.12 and needs unoKernel 1.5.0.

### Desktop

- A floating taskbar with Milo, pinned and open apps, and the time.
- A top bar with the time, notifications, small live widgets, battery, quick settings and info.
- A launcher that finds apps while you type.
- Panels of glass that bend what is behind them.
- Windows that snap to the edges, fill the screen, and move like they are on springs. Alt+Tab switches between them.
- Two keyboard layouts, with a sign in the top bar and on the lock screen that shows which one counts.
- Colors that come from the wallpaper or from one that you pick, in dark or light.
- Five photos as wallpapers, still shapes, and shapes that bounce around and can be thrown.

### Users

- A screen to sign in, and a lock screen.
- Everyone has their own wallpaper, colors and pinned apps.
- When a program wants root, the desktop asks first, and shows which program it really is.

### Apps

- **Web**, a browser with an engine of its own:
  - Pages look the way they want to (HTML and CSS), and their scripts run (JavaScript).
  - Tabs, and groups of tabs with names and colors.
  - Signing in to sites, which stays when the browser closes. A click on the lock signs out again.
  - Marking and copying text on pages and in their fields.
  - Pages in many languages, also from right to left, as in Hebrew and Arabic.
  - No cookies for pictures and scripts from other sites.
  - Videos in MP4 (H.264), and sound in MP3, WAV and AAC, with controls or from scripts. Tabs that play something have a sign.
  - Videos that come in small parts, as from the players hls.js and dash.js. They can change how sharp they are while they play.
  - Forms, downloads, and pictures in JPEG, PNG, WebP and SVG.
  - Secure connections with TLS 1.3.
- **Tasks** shows what uses the processor and the memory, and stops it.
- **Calculator** counts with 18 decimal digits.
- **Tailscale** connects to the devices in your own network. The quick settings have a switch for it.
- **Milo Run**, a small game.
- Python, the terminal, files, the editor and settings come with unoKernel, and the launcher shows them too.

### Known limits

- Tested only in a virtual machine, not on real hardware.
- YouTube stops videos after half a minute to a minute, as it wants proof of a browser that it knows. There are no videos in WebM, no protected videos and no subtitles. 1080p videos can be too much for slower processors. There is no canvas or WebSocket. Sites that check for robots may not open.
- A window that fills the whole screen could imitate the desktop, so look twice before typing a password.
- Nothing to write Chinese, Japanese, Korean or Vietnamese with.
- No Indian scripts and no colored emoji.
- There is no graphics acceleration, and no control over the brightness of the screen.
