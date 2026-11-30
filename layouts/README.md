# Layouts and widgets

Lua that draws on the 800 × 480 black and white panel. Develop them with the
emulator (`rust/emulator`); see [../CLAUDE.md](../CLAUDE.md) for the commands.

## Widgets

A widget is a Lua file in `widgets/` defining `render(ctx)`. It draws into its
own box: `WIDTH` and `HEIGHT` are the box's size, `(0, 0)` is its top left
corner, and anything outside is cut off. Write it to fit any size it claims, from
one cell (200 × 120) up, and to say something useful when its data is missing.

| File | Shows | Sizes |
|---|---|---|
| [widgets/clock.lua](widgets/clock.lua) | Day and date | any |
| [widgets/days.lua](widgets/days.lua) | Coming days' forecast, as many as fit | 2 × 1 and up |

## Scenes

A scene places widgets on a 4 × 4 grid of 200 × 120 cells, without overlap:

```json
{ "widgets": [
  { "script": "../widgets/clock.lua", "at": [0, 0], "size": [4, 1] },
  { "script": "../widgets/days.lua",  "at": [0, 1], "size": [4, 2] }
] }
```

`at` is `[column, row]` and `size` is `[columns, rows]`, both counted in cells.
A widget that fails shows its error in its own box; the others still draw.

## Status

The emulator runs widgets and scenes now. The device runs only the full-screen
`firmware/scripts/weather.lua` until widgets land in the firmware (phase 5 of
[../docs/plan.md](../docs/plan.md)); the format above may still change then (see
[../docs/app-contract.md](../docs/app-contract.md)).
