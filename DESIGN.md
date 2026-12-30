# Karakuri Design Reference

Follows the design shared by all Fuzen apps, whose parts come from [Fuzen-Kit](https://github.com/Fuzen777/Fuzen-Kit). Where this file differs, this file wins.

## App Declarations

| Declaration | Choice |
| --- | --- |
| Signature color | Violet (`#5b50d6` Fill, `#6a60e0` hovered, `#aaa3ff` Text) |
| List density | Comfortable |
| Icon set | Lucide |
| Touch support | No |
| Themes | Dark and light, following Windows by default |
| Deviations | See [Deviations](#deviations) |

## Library

- Three views, switched from the toolbar: List, **Cards** (default) and Tiles.
- **Pending** appears above Needs You in every view when there are clipboard suggestions, even with no tracked apps. The same compact list offers selection, setup and dismissal in each view.
- **Always grouped**: Needs You (ready to review, still open or failed), Updates Available, Up to Date. Empty groups are hidden, and apps are alphabetical inside each. While an update runs, its app stays in Updates Available.
- **Tiles are filled**: the program's icon at 48 px over a blurred copy of itself. The icon is the one chosen for the app. An app without any gets its first letter on a color drawn from its name.
- A row or a card's Update button is `secondary`; Update All is the view's `primary`. Review… is `primary`, because the update waits for it.
- **A double click launches an app** in every view, and so does Enter on a tile. A tile that needs you shows why as text (Ready to Review, Still Open, Update Failed) and opens on one click instead. Hover or focus any tile to show Release Notes at the top left, opposite Update.

- **Sorting happens inside each group**, so Needs You always comes first. Author names are small muted headings, only while sorting by author.

## Update History

- Command results expand below the updated version to show output and any warning.
- A view of its own, like Settings, opened from the toolbar for every app or from an app's menu for that app only. Lines are grouped by day, and only a failure says more than one line.
- Its icon is the clock with an arrow. The bell stays for notifications, which can be cleared.

## Adding and Reviewing

- **Post-Update Command** appears only in Edit App. Show its settings when enabled and ask for approval in a native Windows dialog before saving a new or changed command.
- **Three steps**: Which App?, Where Is It?, What Should Never Change? Editing shows them all at once. With Install It for Me, the second step is the last one, and Escape doesn't stop the install.
- **Wizard stepper motion**: Uses the shared neutral-active / Semantic Green multi-step wizard stepper (simultaneous stroke-drawn green checkmark and connector fill, crisp Text Primary neutral active step pop, directional `±18 px` step-body slide) at the **`260 ms` repeat pace**.
- **An app's first update stops at a review** once its download is unpacked, saying what is kept, replaced, removed and backed up. It opens by itself once.

## Deviations

- **What's New is kept with the library**: the version last seen, the update mode and the toggle are settings of the library rather than of the window, so they follow a portable copy.
- **Window transparency is kept with the window**, through Fuzen-Kit, so a portable copy opened on another PC starts with the choice its library had before each theme kept its own.

## App Icon

A small robot with a winding key on its head (Wind-Up App), on the shared tile. A karakuri is a Japanese clockwork automaton. The source is `karakuri/public/favicon.svg`; `npx tauri icon public/favicon.svg -o src-tauri/icons` regenerates the rest. Karakuri Dev's own icon is drawn from it.
