-- A package as small as it gets: a widget that draws a greeting. Build it with
--   opentabula-emu package build layouts/packages/hello -o /tmp/hello.zip
-- and look at what approving it would show with: opentabula-emu package check /tmp/hello.zip
function render(ctx)
  text(WIDTH // 2, HEIGHT // 2 - 12, ctx.settings.greeting, { align = "center", font = "bold24", max_w = WIDTH - 16 })
end
