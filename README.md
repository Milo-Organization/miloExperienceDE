# miloExperienceDE

**miloExperience Philly Q4**, the desktop of miloOS 26.12. The [changelog](CHANGELOG.md) says what is in it.

The desktop environment for miloOS, an operating system built for
[unoKernel](https://github.com/Milo-Organization/unoKernel). The desktop is one program, which draws everything on the screen: the windows of
all others, a floating taskbar, a top bar, and panels of glass that bend what is behind them.

- **Taskbar:** Milo opens the launcher. Next to him are the pinned and the open apps, and at the
  right end the active ones and the time.
- **Top bar:** the time, notifications and small live widgets, then battery, quick settings and info.
- **Colors:** all of them come from one color, taken from the wallpaper or picked by hand, in dark
  or light. The apps of unoKernel follow it.
- **Wallpapers:** photos, still shapes, and shapes that bounce around. Those can be poked and thrown.

- **Users:** a screen to sign in, a lock, and the question if a program may have root (`sudo`). It
  shows which program really asks. Everyone has their own wallpaper, colors and pinned apps.

A [web browser](#web) comes with it, and [a few apps](#apps).

[DESIGN.md](DESIGN.md) says how everything should look and feel.

## Use

| Do this | To |
| --- | --- |
| Windows key, or click Milo | open the launcher, then type to search |
| Drag a window to an edge, or Windows+Left, Right or Up | let it fill half of the screen, or all of it |
| Windows+Down | go back to the size before, or hide the window |
| Windows+1 to 9 | open or show an app of the taskbar |
| Double-click the title | make a window large, or go back |
| F11 | give a window the whole screen, or go back |
| Alt+Tab | go to another window |
| Alt+F4 | close a window |
| Ctrl+Alt+T | open a terminal |
| Ctrl+Shift+Escape | see what is running, and stop it |
| Windows+Space, or click the two letters in the top bar | go to the other keyboard layout, if you have chosen two in the settings |
| Windows+L | lock the screen. If you have a password, sleep does that too, and so does leaving it alone for 15 minutes. The power menu changes that time |
| Power button | choose what to turn off, twice to turn off right away |

Programs get windows with `uno::windows`. One that crashes only loses its own window.
The launcher starts `web`, `monitor`, `calculator`, `game` and `tailnet` from here, and `terminal`, `files`, `edit`, `settings` and `setup`, which come
with unoKernel.

## Apps

- **Tasks** (`monitor`) shows how much of the processor and the memory each program uses, and who it
  works for. Its Stop button asks for root if a program belongs to someone else.
- **Calculator** shows the result while you type, and counts with 18 decimal digits, so 0.1 + 0.2 is
  0.3. It knows brackets, powers, roots and percent. `calculator 2+3*4` prints the result in a terminal.
- **Python** opens a terminal with the prompt of `python`, a program that comes with unoKernel.
- **Tailscale** (`tailnet`) connects to your devices in a Tailscale network, with the program `tailscale` of
  unoKernel. The first time, it shows a code to sign in with your phone. A click on a device copies its
  address. The quick settings can turn it on and off as well.
- **Milo Run** (`game`) is a game. Space or a click makes Milo jump, and holding it longer makes him
  jump higher. P is for a pause, and M turns the sounds off.

## Web

`web` shows pages the way they want to look (HTML and CSS), and runs their scripts (JavaScript). All of
it is written from scratch, in `src/web`. Sites like Wikipedia, GitHub, Reddit and YouTube open in it.
Videos work as MP4 files with H.264 pictures, also when a site sends them in small parts (`MediaSource`),
as the players hls.js and dash.js do. YouTube plays only the first half minute or so of a video, as it wants
proof of a browser that it knows. WebM, protected videos and subtitles are missing. Sound works as MP3, WAV and AAC.
Space and the arrow keys are for the player that you clicked last, and pages cannot make noise before you
click or type something on them.
Pages can be in most languages, also from right to left. Indian scripts and colored emoji are missing.
Scripts of a page run a bit at a time, so one that never ends does not stop the other tabs.

| Do this | To |
| --- | --- |
| Ctrl+L | type an address, or words to search for with DuckDuckGo |
| Alt+Left, Alt+Right | go back or forward |
| F5 or Ctrl+R | load the page again |
| Ctrl+T, Ctrl+W | open a tab, or close it. Ctrl+Shift+T brings the last one back |
| Ctrl+Tab, Ctrl+1 to 9 | go to another tab |
| Drag a tab | move it, also into a group or out of it |
| Right-click a tab | put it into a group. A group has a name and a color, and a click on it hides its tabs |
| Tab | go to the next field of a form, which Enter sends |
| Escape | stop loading |
| Click the lock, or "Not secure" | sign out of a site and forget what it keeps, or forget all sites |
| Middle-click a link | open it in a tab of its own |
| Right-click a link, a picture or the page | copy its address, or save it |
| Drag over text | mark it. Two clicks mark a word, and three mark all text around it. Shift+click goes on from there |
| Ctrl+C, Ctrl+X, Ctrl+V | copy, cut or paste. In fields, Ctrl+Left and Ctrl+Right go over whole words |
| Ctrl+A | mark everything on the page or in the field |
| Right-click marked text | copy it, or search for it |

Addresses without `http://` use a secure connection (TLS 1.3), and there is no way around a wrong
certificate. Forms on secure pages cannot send anything over an open connection. No history is on the
disk. Pictures can be JPEG, PNG, WebP or SVG.

Sites can keep you signed in. Their cookies, and what else they store, are in `settings/web` in the folder
of the user. Other users cannot read them there, but they are not encrypted. Pictures and scripts from
other sites never get or set cookies, so these cannot follow you from site to site. Which servers belong
to the same site is a guess from their names, as there is no complete list in here.

Files that cannot be shown get saved in the folder `Downloads` of the user. The strip at the bottom shows how far they are, and
stops them. A file only gets its name when all of it is there, until then it ends with `.part`. Nothing
gets replaced, and a bit of the disk always stays free.

## Build

```
rustup target add x86_64-unknown-none
cargo build --release --target x86_64-unknown-none
```

Copy `desktop`, `web`, `monitor`, `calculator`, `game` and `tailnet` from `target/x86_64-unknown-none/release` into the `programs` folder on the
boot drive, next to unoKernel. To start it by itself, put `run desktop` into
`autostart.txt`. Only a desktop that the kernel's prompt has started can let people sign in, lock the
screen and answer sudo.

## License

miloExperienceDE is licensed under the [Apache License 2.0](LICENSE). You can use, change and share it, including commercially. If you distribute it or something based on it, include the license, keep the existing copyright notices, state which files you changed, and carry over the credit in [NOTICE](NOTICE).

The wallpaper photos are in the public domain, see [their credits](wallpapers/CREDITS.md). [Another note](pictures/README.md) is about the other pictures.

## Contributors
rigatoni534 - Main developer

