# Front-end plan

**Status:** we work by this plan, and most of it is built. Steps 1 to 4 and 6 of the
[order of work](#order-of-work) are done: the style file, the settings window with the quality choices,
**My clips...** and Trim. Our own icons are in `src/icons.rs`.

Not built yet:

- **Popups** (step 5): they have their new look and icons. The top left corner, the setting for another
  corner and "Ready to clip" are missing.
- **Settings:** the **?** hints, and hold to confirm for the storage limit.
- Everything for after version 1 (steps 7 and 8).

This plan says how Hermium's windows should look, feel and fit together, so every window we
build from now on looks like the same app. It is based on what Medal's app does well, on
well-known UX rules (the [Laws of UX](https://lawsofux.com/)), and on small animations that make an
app feel finished.

## What we want

- **Calm and dark,** made for gamers who open it between games.
- **One look everywhere:** the settings, **My clips...**, the trim window and the popups use the
  same spacing, corners, text sizes and buttons.
- **Quick:** nothing waits for an animation. Every motion is short and can be turned off.
- **Light:** our windows stay small programs that give their memory back when they close.
- **Our own identity.** We borrow how Medal *organizes* things, not its colors or its look.

## Rules from Hermium itself

These come first, before anything that looks nice:

- **Memory.** While Hermium records, it and everything it starts stay under 150 MB together. A
  window that is open for a short time (like the library later) may use more while it is open,
  as the roadmap says. Today the settings window adds about 35 MB. Run `.\scripts\check-ram.ps1`
  for every window change.
- **Every window is its own program** (`hermium.exe --settings`, `--clips`, `--trim`), so its
  memory is freed when it closes. We keep that, also if we later join them into one window.
- **No animation while nothing happens.** egui only draws a window again when something
  changes. An animation draws again only while it runs, and an endless effect (like a shimmer)
  runs only while something is actually loading. So an open window costs no processor time while
  you play.
- **Every effect is measured.** The pull request that adds one says what `check-ram.ps1` gave before
  and after, and that the window stops drawing when the effect is over (Task Manager shows 0%
  processor use again). An effect that costs RAM or keeps redrawing is dropped, however nice it looks.
- **Respect "Animation effects" in Windows** (Settings, Accessibility, Visual effects). When it is
  off, every change shows at once, without motion.
- **No game overlay and nothing injected into games.** The popups stay small windows in the corner.
- **Screen readers can read every window** (egui's accesskit is already on), and everything can be
  used with the keyboard.

## What we learned from Medal

What works well in Medal's app, and how we use it:

| Medal | Hermium |
| --- | --- |
| A dark page, slightly lighter cards, one accent color used only for what matters | The same idea with our own colors |
| Settings in groups with small gray headers (Recording, Storage, App), and a search box | Our sections (Clips, Hotkeys, Video, Sound, Games, App) as a list on the left |
| Every settings page starts with an icon, a title and one line saying what it is for | The same |
| Every setting is a row: a bold name, a gray line explaining it, the control on the right | The same, for every setting |
| Quality choices show what you get: resolution, fps, the size of a 30-second clip, hours that fit | The same for our Low, Standard, High and Custom |
| The chosen choice has a border and a checkmark | The same |
| The top bar always shows the state ("Waiting for game") and the hotkey ("F8 Clip 30s") | A status line at the top of our main window |
| Clips as a grid of cards: picture, length, game, size, time, grouped by day | **My clips...** becomes this grid |
| A storage bar ("1 GB of 190 GB used") | The same, with our storage limit |
| Trash in red on the far left, the main button on the right | Delete always apart from Play, Trim and Shrink |

What we don't copy: ads, accounts, promotions, a busy top bar, and its colors (black with lime
green). Medal used about 960 MB in our test ([docs/ram.md](ram.md)). Most of that was its encoder
(594 MB). Its window, a web page inside an app, and its helpers were the smaller part (363 MB). We
draw our windows with egui instead, so that part stays small too.

## The windows

**Now (version 1):** the tray menu, the popups, Settings, **My clips...** and Trim. The plan
improves them one by one, in small pull requests (see [Order of work](#order-of-work)).

**Later (after version 1):** one main window with a list on the left: **Clips** and **Settings**
(and the full library from phase 10). Clicking the tray icon opens it. It stays its own program,
so closing it gives back all its memory, and recording never stops. This is an open decision,
see [Open decisions](#open-decisions).

### Settings

- A header on every section: icon, title, one line about what it is for.
- Settings in cards, one card per group. Every row: the name in bold, one gray line under it, the
  control on the right. Text boxes have their label above them.
- **Quality** as a list of choices that each show resolution and fps, and the size of a 30-second clip
  and of an hour. Custom shows its own fields only when it is chosen.
- A small **?** next to settings that need more words (like H.265 vs H.264). Hovering shows the
  explanation.
- **Reset settings** apart from the rest, at the bottom. It only fills in the defaults until you Save.

#### The settings that were only in `settings.json`

Eight settings had no place in the window before. This is where they went. Four of them are hotkeys.
Together with the clip hotkey, the extra clip hotkeys and the screenshot hotkey, that is enough for a
section of its own, between Clips and Video: **Hotkeys**.

| Setting | Section | Name | Control | The gray line under the name |
| --- | --- | --- | --- | --- |
| `clip_name` | Clips, under the clips folder | Clip names | A text box, with an example of a finished name under it | Write what you like around the game, the date and the time. |
| `switch_hotkey` | Hotkeys, "While you play" | Record the game in front | A hotkey | For when two games are open. Without it, Hermium waits until a game is in front for 20 seconds. |
| `pause_hotkey` | Hotkeys, "While you play" | Pause Hermium | A hotkey | Press it again to go on. A long recording ends when you pause. |
| `record_hotkey` | Hotkeys, "Long recordings" | Start or stop a long recording | A hotkey | For a whole match. You can still save clips in between. |
| `bookmark_hotkey` | Hotkeys, "Long recordings" | Set a bookmark | A hotkey | Marks a moment in a long recording, so you can jump to it later. |
| `desktop_mode` | Games, "When to record" | Record your screen when no game is open | A switch | It switches to the game when one starts. That begins a new recording, so save your clip first. |
| `record_session` | Games, "When to record" | Record every game from start to end | A switch | A long recording each time you play. About 5.5 GB an hour, and nothing deletes it for you. |
| `ask_about_games` | Games, "Your own games" | Ask about other games | A switch | Once for a program that filled your screen for 3 minutes, and never while you play. |
| `per_game` | Games, in a card of its own | Games with their own length or quality | A row for each game, with a list for the length, a list for the quality and a button to remove it. Under them, a list to add a game | With a length or quality of its own. |

- The four hotkeys are off until you choose one. An empty one says so, and a filled one has a button
  to turn it off again.
- Two hotkeys can't be the same. The window says which other one has it, and Save waits until it is fixed.
- The example under `clip_name` changes while you type. If a name can't work, for example without
  `{date}`, the reason is there instead of the example.
- The size of an hour in the `record_session` line follows the chosen quality.
- "Normal length" and "Normal quality" are the first choices in a `per_game` row. They mean that the
  game uses the same as all the others. The list to add a game also has your own games, and leaves out
  the ones that already have a row.
- `desktop_mode`, `record_session`, `switch_hotkey` and `per_game` do nothing when **Record only while
  a game is open** is off. Then they are grayed out, and hovering says why. What you chose stays saved.

### My clips

- A grid of cards: the picture, the length in a corner, the name, the game, the size and when it
  was saved. Grouped by day: Today, Yesterday, then dates.
- The search box and the list of games at the top stay. **Favorites** next to them shows only your favorites,
  and **Screenshots** your screenshots. In a narrow window, these two are under the search box.
- A star in the top right corner of the picture. A favorite always has a full, green one. An empty star and the play
  button are only there when the mouse or the keyboard is on the card. The card is a bit lighter then, too.
- A storage bar at the bottom: how much the clips take, and the limit if there is one.
- Each card: clicking the picture plays the clip. Under it are Trim and Shrink for Discord. A clip
  that is small enough has **Copy for Discord** in place of Shrink: it copies the file, so you can
  paste it in a chat. These buttons have an icon and a text, and no box until the mouse or the keyboard is on them.
- Behind the three dots: Rename, Show in folder, and **Delete**, red and apart from the others.
- After Delete, the line at the bottom has **Undo**. It takes the clip out of the Recycle Bin again,
  and stays until there is something else to tell.
- The list keeps its scroll position after renaming, shrinking or deleting a clip.

### Trim

- A big player, a timeline with the clip's sound wave, and handles for the start and the end.
- **Save as a new clip** as the main button. The original always stays.
- **Start here** and **End here** cut at the picture you see now. You can also type the times.

The tools are in one row between the player and the timeline:

| Tool | What it does |
| --- | --- |
| Undo and redo | Take back a change to the cut or the sounds, or make it again. Also Ctrl+Z and Ctrl+Y |
| Zoom in, zoom out, whole clip | Stretch the timeline, so a short moment is easy to hit. Also **+**, **-** and **0** |
| Save picture | Saves the picture you see now next to the clip, as big as the video |
| Split | Cuts the clip in two at the white line. Also the **S** key |
| Remove part | Takes out the part with the white line in it, for example a boring middle. It can be put back until you save. Also the Delete key |

Bookmarks of a long recording are small flags at the top of the timeline. A click on one goes there, and the **B** key
goes to the next one.

- A tool that can't be used right now is grayed out, and hovering says why.
- Trimming copies the video, so it is quick and loses no quality. After a removed part, a copied
  video can only go on at a full picture, and we record one every 2 seconds. So the end of the part
  moves to the nearest one, and Trim says so.
- Text, music and effects stay out, as the [roadmap](../ROADMAP.md) says.

### Popups

- The popups are the moments people remember most ("Clip saved", "Ready to share"), so they get
  the most polish: clear text, an icon and the same look as the windows. Sliding in and
  fading out are [maybe later](#maybe-later).
- They show in the top left corner. A new setting moves them to another corner, for example when
  they cover a minimap.
- Every kind has its own icon: a clip, a screenshot, a bookmark, a long recording, a pause, shrinking,
  ready to share, and a warning when something went wrong. We draw the icons ourselves.
- When a game starts, the popup says "Ready to clip", with your hotkeys and the name of the game. A
  hotkey that is off isn't shown.
- They stay small: about 270 pixels wide on a screen at 100% scaling.
- They have continuous corners, which bend more gently than a part of a circle. Hermium draws those itself. It can't
  use a layered window for that, because Windows doesn't leave those out of recordings.
- They aren't drawn with egui: `popup_window.rs` draws them with plain Windows calls. So they need the
  style's colors and sizes there too, and any motion needs its own short timer.
- In exclusive fullscreen there is no popup, only the ding.

## The look

Everything goes into one small style file in the code (for example `src/style.rs`) that every
window uses, so a change there changes every window. The parts that windows are made of, like cards, rows
and switches, are in `src/parts.rs`. Tell the others before you change one of these two files.

### Colors

There are four looks. **Space gray and wing green** is the default, and the others are a choice in the
settings (issue #151). Space gray took the place of deep black. A `settings.json` with `black` in it
still works and gets space gray. Beta 5 wrote its default, ink blue, into `settings.json`, so people who
come from there keep ink blue until they choose another look.

Every look has a color for each role:

| Role | Used for |
| --- | --- |
| Background | The page behind everything |
| Card | Cards and panels, a little lighter than the background |
| Raised | Hover and the chosen item, a little lighter again |
| Line | Borders and dividers |
| Text | Names and main text |
| Quiet text | Descriptions and hints |
| Accent | **One** color for the main button, links, checkmarks and the chosen item. Used sparingly, so it stands out (the Von Restorff effect) |
| Text on accent | The words on the main button |
| Danger | Delete and other things you can't undo |
| Success | "Clip saved", "Ready to share" |

| Role | Space gray and wing green | Ink blue and wing green | Deep pine and white wing | Plum and honey |
| --- | --- | --- | --- | --- |
| Background | `#18181A` | `#16203A` | `#0E3029` | `#231B2C` |
| Card | `#232325` | `#202C4B` | `#164037` | `#2F2539` |
| Raised | `#303033` | `#2D3B61` | `#205247` | `#3E324B` |
| Line | `#47474A` | `#40507A` | `#347060` | `#544663` |
| Text | `#F5F5F7` | `#F1F4FA` | `#F2F8F5` | `#F8F3FA` |
| Quiet text | `#B5B5BA` | `#B0BCD6` | `#ACCCC1` | `#C1B4CD` |
| Accent | `#1FC28E` | `#1FC28E` | `#FFFFFF` | `#F5B94F` |
| Text on accent | `#04211A` | `#06231A` | `#0E3029` | `#2A1C05` |
| Danger | `#FF9489` | `#FF9086` | `#FFA195` | `#FF9595` |
| Success | `#1FC28E` | `#1FC28E` | `#5BE0B1` | `#52D3A2` |

Four is the maximum, because every window has to be checked in every look. Choosing your own colors
and a light look are not planned.

Text must be easy to read on its background: a contrast of at least 4.5 to 1 for normal text
(the WCAG AA level). All four looks reach that.

### Text

- Segoe UI, the font of Windows, and Segoe UI Semibold for names and titles. Every Windows PC has them, so
  Hermium doesn't ship them, and the popups use Segoe UI too. If the files are missing, egui's built-in
  font stays. Another font only if we agree it is worth its size and its licence
  allows shipping it.
- Four sizes: page title, card title, normal text, small text (hints, badges).
- Descriptions are at most about 70 characters per line, so they are easy to read.

### Spacing and shapes

- Spacing in steps of 4 pixels: 4, 8, 12, 16, 24, 32. Things that belong together are close; groups
  have more space between them (the law of proximity).
- The same rounded corners on every card, button and field.
- No lines around cards or between their rows, and no borders on buttons in a card: the colors and the
  space show what belongs together. Text boxes have a border, and so does the chosen choice.
- Buttons and click areas at least 32 pixels high, the main button bigger (Fitts's law).

### Buttons

- **Main:** filled with the accent color. At most one per screen.
- **Normal:** a card-colored button.
- **Danger:** red text or a red fill, always apart from the other buttons.
- **Turned off:** grayed out, and hovering says why ("Wait until shrinking is done").

## Motion

Every motion starts fast and ends slow (ease out), and takes 120 to 300 milliseconds:

| Speed | Time | For |
| --- | --- | --- |
| Fast | 120 ms | Hover, pressing a button, switches |
| Normal | 200 ms | Choosing an option, icons changing, opening a menu |
| Slow | 300 ms | Changing pages, cards appearing, popups |

We start with only these three, because they tell people something they need to know:

| Effect | Where |
| --- | --- |
| Show progress | Everything that takes longer than about a second: shrinking, trimming, loading pictures. **Shrink for Discord** shows a progress bar in place of its button (the missing progress bar from #11) |
| Selected states | The chosen choice gets the accent border and a checkmark |
| Hold to confirm | Things that delete for good, like turning on the storage limit. Not **Reset settings**: it only fills in the defaults, and nothing changes until you press Save. It must also work with the keyboard and a screen reader, like holding Enter or pressing a second time |

### Maybe later

Nice to have, not promised. Each one is added on its own, after the window works without it, and
only stays if it passes the measuring rule in [Rules from Hermium itself](#rules-from-hermium-itself).

| Effect | Where |
| --- | --- |
| Toggle squash | On/off switches squish a little when pressed |
| Tap pill glide | Clip length (15 s, 30 s, 1 min, 2 min) and other short choices: a pill slides to the new choice |
| Skeleton handoff | In My clips, gray cards stand in for the pictures while they load, then fade into them |
| Shimmer text | Only while something works ("Shrinking..."). Stops when it is done |
| Icon swap | Play turns into Pause, Copy into a checkmark |
| Number counter | "75 MB → 18 MB" after shrinking, the storage bar's number |
| Popup motion | "Clip saved" slides in, its icon pops a moment later (a secondary action), and it fades out |
| Smooth tab transition | Between Clips and Settings, if they become tabs in one main window |
| Origin-aware menu | Menus grow out of the button that opened them |
| Liquid heart / star | For Favorites in the phase 10 library |

Not planned: the gooey plus reveal (egui can't draw it, and we have no "+" menu), the dropdown
menu morph (a lot of work for little gain) and rubber banding (Windows apps scrolled with a mouse
don't bounce, and egui doesn't support it).

## Writing

- Plain words, short sentences, the same words as in the README.
- Labels above text boxes. Every setting says in one line what it does.
- **Errors say how to fix it:** "No microphone found. Plug one in, or choose another one in Settings."
- A turned-off button says why when you hover over it.
- "Learn more" only where a line isn't enough, and it opens the README section, not a website we
  don't control.

## The UX rules we check every window against

- **Aesthetic-usability effect:** a polished window is trusted more, so the details matter.
- **Proximity, common region, similarity, uniform connectedness, Prägnanz:** related settings
  sit together in a card and look alike, so the groups are clear at a glance.
- **Von Restorff effect:** one accent color, on the one thing that matters most.
- **Serial position effect:** the most used things first and last. In the tray menu, **Save clip**
  is first and **Quit Hermium** last.
- **Progressive disclosure:** advanced settings show only when needed (Custom quality).
- **Recognition over recall:** show the hotkey, the clip pictures and the screen names, so people
  don't have to remember them.
- **Tesler's law:** Hermium carries the hard parts (choosing the encoder, finding the game), not
  the person.
- **Default effect** and the **paradox of the active user:** most people never change a setting
  or read the docs, so the defaults must be good and the hints must be on the page.
- **Cognitive load** and **Occam's razor:** few choices per screen, the simplest design that
  works.
- **Pareto principle:** most of the polish goes to what people do most: save a clip, find it,
  share it.
- **Goal-gradient effect:** progress bars move steadily, so the end feels close.
- **Parkinson's law:** short flows. Sharing a clip is one click.
- **Peak-end rule:** "Clip saved" and "Ready to share" are the moments people remember, so they
  should feel great.
- **Zeigarnik effect:** used carefully or not at all. Reminding people of unfinished setup can
  feel like nagging.

## Order of work

Small pull requests, one at a time, each checked with `check-ram.ps1`:

1. **The style file:** the colors of all four looks by role, spacing, corners, text sizes, motion times,
   and reading Windows' "Animation effects" setting. Used by every window, in the default look, without
   changing the layouts yet.
2. **Settings:** section headers, cards and rows, switches, one row of buttons for clip length, the
   **?** hints, hold to confirm for the storage limit, and choosing a look (issue #151). After that, in
   pull requests of their own, the Hotkeys section and the
   [settings that were only in `settings.json`](#the-settings-that-were-only-in-settingsjson).
3. **Quality choices** that show the size of a 30-second clip and of an hour.
4. **My clips:** the card grid grouped by day, the progress bar for shrinking, the storage bar,
   and keeping the scroll position.
5. **Popups:** the new look, the icons, "Ready to clip" and the setting for the corner, without motion.
6. **Trim:** the player, the sound wave on the timeline, **Start here** and **End here**. The other
   tools come in pull requests of their own: undo, redo and zoom, then **Save picture**, then
   **Split** and **Remove part**.
7. After version 1: the main window with Clips and Settings, then the phase 10 library.
8. Any time after that, one by one: effects from [Maybe later](#maybe-later), each measured.

## Open decisions

- **One main window or separate windows:** keep Settings, My clips and Trim as separate windows,
  or join them into one main window after version 1.
- **Icons:** drawn by us in code, or an icon set whose licence allows it. Either way they must stay
  clear at small sizes.
