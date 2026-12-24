# How miloExperienceDE looks

Calm on the outside, playful in the details. The layout is one that people know from
desktops: a taskbar along the bottom that starts at the left, a thin line with the status
at the top, and small floating panels. The surfaces are glass, the shapes are round or
scalloped, and things move like they are on springs.

## Rules

1. **One color makes all others.** It comes from the wallpaper, or someone picks it.
2. **Glass floats, windows are solid.** The taskbar, panels and menus are glass. Apps have
   tonal surfaces, so that text stays easy to read.
3. **No outlines and no gray.** Glass gets a thin light from the top left and the bottom
   right. Layers differ by tone. Only windows have a shadow, and it is soft.
4. **Round.** Controls are pills, panels have a radius of 24, windows 18, cards 28, the
   taskbar 14.
   Rows that belong together make one group: 24 outside, 6 inside, with a gap of 2.
5. **Shapes mean something.** What is on or chosen changes its shape: a circle becomes a
   rounded square, or a scalloped cookie.
6. **Everything answers.** Hovering is lighter, pressing squeezes, letting go bounces.
   Nothing that someone waits for takes longer than 350 ms.
7. **Big and heavy titles, small and quiet details.**
8. **Icons are rounded.** They are outlined at rest, and filled when they are on.
9. **Status icons are bold and solid**, like on a new Android phone. The battery is a lying
   pill, which fills from the left. The number is inside, or next to it if someone chooses that. It is green with a bolt while
   charging, and red at 20 percent or less. Wi-Fi is a dot with two thick arcs. What is
   missing from the signal stays visible at 30 percent.

## Colors

Tones of five palettes from one seed color. A tone is how light it is, from 0 to 100.

| Role | Palette | Dark | Light |
| --- | --- | --- | --- |
| primary / on_primary | primary | 80 / 20 | 40 / 100 |
| primary_container / on_primary_container | primary | 30 / 90 | 90 / 10 |
| secondary_container / on_secondary_container | secondary | 30 / 90 | 90 / 10 |
| tertiary / on_tertiary | tertiary | 80 / 20 | 40 / 100 |
| tertiary_container / on_tertiary_container | tertiary | 30 / 90 | 90 / 10 |
| error / on_error | red | 80 / 20 | 40 / 100 |
| surface | neutral | 7 | 98 |
| container_low, container, container_high, container_highest | neutral | 10, 13, 17, 22 | 96, 94, 92, 90 |
| on_surface / on_surface_quiet | neutral | 90 / 75 | 10 / 35 |
| outline | neutral | 40 | 75 |

The neutral palette keeps a hint of the seed, so that a blue wallpaper makes blue-black
windows and not gray ones. The tertiary palette is 60 degrees further around the wheel.

## Text

Google Sans Flex for everything, and JetBrains Mono for the terminal and for code.

| Style | Size | Weight |
| --- | --- | --- |
| Hero, for the clock | 64 | bold |
| Title large | 28 | bold |
| Title | 20 | bold |
| Heading | 16 | medium |
| Body | 14 | regular |
| Label | 13 | medium |
| Small | 12 | medium |

## Glass

The values are in one place, `GlassStyle::taskbar`, `panel` and `pill`, so that every pane
looks the same.

| Pane | Radius | Blur | Lens `h` | Tint with `surface` |
| --- | --- | --- | --- | --- |
| Taskbar | 14 | 6 | 16 | 0.48 |
| Panels | 24 | 6 | 28 | 0.58 |
| Small pills | half the height | 6 | 17 | 0.48 |

From the back to the front:

1. What is behind it, blurred by about 6 pixels.
2. Saturation 1.5.
3. A lens along the edge. At a depth of `t` from the edge, `x = 1 - t / h`, and the picture
   moves by `2h * (1 - sqrt(1 - x * x))` toward the middle.
4. The rim is clearer than the middle, so that one sees what bends there. Over the outer part
   of the lens the picture has almost no blur, and up to a quarter of the tint goes away.
5. The tint.
6. A line of light, 1.25 pixels wide, that gets added: `peak * |n . (0.707, 0.707)| * along`,
   where `n` points out of the pane and the peak is 0.45 on dark and 0.55 on light.
   `along = (1 - |u - v|)^2`, where `u` and `v` are the place in the pane from 0 to 1. So the
   light is strongest at the top left and bottom right corners, fades along the straight
   sides, and is almost gone at the other two corners. It never looks like an outline. A very
   faint glow lies inside of it.
7. On light panes, a soft dark edge a few pixels inside, strongest where there is no light.

A side of a pane that lies on the edge of the screen gets no lens, light or round corners.

## Movement

Springs with a mass of 1, as damping ratio / stiffness.

| What | Spring |
| --- | --- |
| Pressing | 0.45 / 600 |
| The pill behind the active app | 0.6 / 360, and it stretches with its speed |
| Panels, windows that open | 0.75 / 420 |
| Things that come back | 0.9 / 500 |
| Colors and fading | 1.0 / 1200 |

## Parts

**Taskbar.** One floating bar of glass, almost as wide as the screen: 52 high, with a gap of
8 to the left, right and bottom edges, so that the wallpaper shows all around it. Its corners
have a radius of 14, which is clearly round but far from a pill. What is on it starts at the
left:

- the scalloped milo button, which opens the launcher
- pinned apps
- a short line, then open apps that are not pinned

Icons are 36 wide in places of 48. An open app has a short line below it, and the active one
sits on a pill that slides to it. Icons grow a bit under the pointer, and a label appears
above. A click on the active app hides it.

At the right end:

- the tray, a small rounded dock with an icon of 24 for every app that runs, also hidden
  ones. The active one has a small pill, and a click brings an app to the front.
- the time above the date, which opens the calendar

If there is not enough room, open apps at the left get narrower first, and then the tray
shows how many more there are. The taskbar stays when a window is enlarged, and hides only
for a window that fills the whole screen.

**Top bar.** The same glass as the taskbar, 36 high, but attached: it goes from edge to edge
at the very top, without a gap and without round corners. Only its lower edge bends what is
behind it. It has three parts:

- **Left:** the time in bold and the date. They open the calendar right below.
- **Middle:** the island, with notifications and mini widgets. At rest it is a row of small
  pills: a bell with the number of new messages, and widgets such as the memory in use as a
  small ring, the name of the Wi-Fi network, and a sound that is off. A new message makes the island
  grow into one pill with the app's icon and the text, for 6 seconds. The same happens for
  short things like a changed volume or a charger. A click opens the notifications below.
- **Right:** the battery, then a pill with network and sound that opens quick settings, then
  a round info button.

**Launcher.** A glass panel above the milo button, 560 wide. Its left edge is in line with the
taskbar, and there is a gap of 8 between them. A
search pill at the top, apps in 5 columns, and power buttons at the bottom right. Typing
filters, and Enter opens the first.

**Quick settings.** A glass panel in the top right corner of the screen, right below the
status icons, 340 wide. It grows out of their pill. Power buttons, a thick
sound slider, and tiles: Wi-Fi, Ethernet, dark mode, and the wallpaper. The ones that are
on have the primary color and a rounder shape.

**Info.** A glass panel below the info button, 340 wide: a scalloped badge with the logo, the
names and versions of the system, and rows for the processor, memory, files, screen, address
and running time. A button opens the settings.

**Notifications.** A glass panel in the middle below the island, 380 wide. Messages are rows in one group,
the newest first, with the app's icon, the text and how long ago. "Clear all" is at the
bottom. Without any, a big scalloped shape says that all is quiet.

**Desktop widgets.** On the wallpaper, not above windows. A scalloped clock, a calendar for
the month, and a card for battery and memory.

**Windows.** A radius of 18 and a header of 42 in the color of the app's surface. At the left
the app's icon and name, at the right three thin signs: hide, enlarge, close. They get a
circle under the pointer, and the one for closing is red. Windows without focus have quieter
names and a smaller shadow. Dragging one to the left or right edge fills that half, and to
the top all of it, with a glass preview before letting go.

**Switching windows.** Alt and Tab shows a glass row of small pictures of the windows.

**New messages.** They show in the island in the middle of the top bar, and stay in the
notifications.

**Wallpapers.** Photos of nature, and two made of big scalloped shapes in the colors of the
scheme: "Shapes" stands still. In "Bouncing shapes" they drift around, bump into each other
and the edges, squish like jelly and start to spin. A click pushes them away, and one can be
grabbed and thrown. It stops while windows cover it, and when the battery is low.

## Limits

Everything is drawn by the processor, in whole numbers. So a frame only draws what changed,
blurring happens at a quarter of the size, and the lens is worked out once for each size.
