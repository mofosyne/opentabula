-- Date widget: the day and date, sized to its box. Draw API: docs/api.md
-- Works in any box from 1 x 1 cells (200 x 120) up.

function render(ctx)
  local day = ctx.time("%A")
  local date = ctx.time("%d %B")
  if not day then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No clock yet", { font = "sans24", align = "center" })
    return
  end
  local big = WIDTH >= 400 and "bold48" or "bold32"
  text(WIDTH // 2, HEIGHT // 2 - 52, day, { font = big, align = "center", max_w = WIDTH - 16 })
  text(WIDTH // 2, HEIGHT // 2 + 8, date, { font = "sans24", align = "center", max_w = WIDTH - 16 })
end
