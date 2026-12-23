# Graphic charter — "Nocturne"

Sober, premium, night blue with a cyan accent. Readable from a couch. The charter defines **colors and shapes of elements**, not screen layout (layouts are designed per feature, with the user).

Implementation: a Slint `global Theme` in `ui-kit` holds every token below; components use only `Theme.*`. Fonts are embedded (OFL).

## Colors
| Token | Hex | Use |
|---|---|---|
| `bg` | `#0B1020` | Window background (gradient start) |
| `bg-2` | `#151C38` | Background gradient end (160°) |
| `surface` | `#1A2240` | Cards, panels, chips |
| `surface-2` | `#252F55` | Raised/selected surfaces, secondary buttons |
| `text` | `#EAF0FF` | Primary text |
| `text-muted` | `#8C97B8` | Secondary text, inactive items |
| `accent` | `#4CC9F0` | Focus, primary action, active state |
| `accent-2` | `#4361EE` | Gradient end of accent (135°) |
| `on-accent` | `#061019` | Text/icons on accent |
| `halo` | `#4CC9F0` @ 55 % | Focus glow (drop shadow) |
| `line` | `#FFFFFF` @ 7 % | Separators |
| `success` | `#4ADE80` | Synced, OK |
| `warning` | `#FBBF24` | Pending, attention |
| `danger` | `#F87171` | Errors, destructive actions |

Rules: accent is reserved for focus and the main action (never decoration). Destructive actions use `danger` and always ask for confirmation. Text contrast ≥ 4.5:1.

## Typography
- Titles: **Sora** (600/800). Body and UI: **Inter** (400/500/700).
- Console (1080p, viewed from ~3 m): body 24 px, secondary 20 px, card title 22 px, section title 32 px, hero title 56 px. Never below 18 px.
- Desktop UI: body 14 px, secondary 12 px, titles 18/24 px.
- Sizes scale with resolution (tokens relative to 1080p in console mode).

## Shapes
- Radii: cards 12, panels/large blocks 14, buttons 10, chips and tabs: pill (fully round), small badges: pill.
- Spacing scale: 4, 8, 12, 16, 24, 32, 48 px.
- Borders: none by default; 2 px `accent` outline (offset 3 px) only on focus. Active chip: 1 px `accent` border.
- Game cards: portrait 2:3; title on a bottom dark gradient (black 75 % → transparent); source badge top-left (pill, black 55 %).
- Primary button: gradient `accent` → `accent-2`, `on-accent` text, halo. Secondary button: `surface-2`, `text`.
- Gamepad hints: round glyph (surface-2) + label in `text-muted`.

## Focus and motion
- Focused element: scale 1.09, lift 4 px, `accent` outline, halo (blur 26 px, `halo` color) + dark drop shadow.
- Unfocused elements stay at full opacity (no dimming).
- Durations: 250 ms for focus/state, 350 ms for screen transitions, 150 ms for presses. Easing: ease-out with slight overshoot for focus (`cubic-bezier(.2,.8,.3,1.2)`), plain ease-out elsewhere.
- Artwork/background changes cross-fade (400 ms).
- Work in progress the user waits for (game starting): `SpinningDisc`, a CD printed with the game's cover, one turn in 2.4 s; removed as soon as the wait ends. The print turns, the light on it does not.
- Intro of console mode (5 s, any button skips it): the disc, then the name "lico", in step with the intro sound.
- No other decorative animation; nothing moves when idle (resource rule).

## Sounds (console mode only)
One short, quiet tic per focus move, one sound when a game is opened, a soundscape on the loading screen. Opening or closing a menu is silent. New sounds go through `scripts/import-sound.sh`, which sets their level: tic -30 LUFS, loading -22 (background) and -25 (random sounds), game opened -22, intro -16.

## Not allowed
Shaders, particles, background blur, literal colors in components, more than one accent hue.

Human preview: `docs/design/nocturne.html` (agents: don't read it).
