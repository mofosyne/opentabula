-- Small helpers for page apps (a source's handle(req, ctx) that answers with html).
-- Load with: local html = require("html")
-- The host wraps what you return in a page and sends it with a policy that blocks
-- scripts, so write plain HTML and forms; escape everything a person typed.

local html = {}

local ESCAPES = { ["&"] = "&amp;", ["<"] = "&lt;", [">"] = "&gt;", ['"'] = "&quot;", ["'"] = "&#39;" }

-- Text made safe to put in a page or in a quoted attribute. Numbers and nil work too.
function html.esc(value)
  return (tostring(value == nil and "" or value):gsub("[&<>\"']", ESCAPES))
end

-- <form method="post" action="BASE/PATH"> with the body (HTML) inside. `fields` is an
-- optional list of {name, value} sent as hidden inputs.
function html.post(req, path, body, fields)
  local out = { '<form method="post" action="', html.esc(req.base .. path), '">' }
  for _, field in ipairs(fields or {}) do
    out[#out + 1] = '<input type="hidden" name="' .. html.esc(field[1]) .. '" value="' .. html.esc(field[2]) .. '">'
  end
  out[#out + 1] = body
  out[#out + 1] = "</form>"
  return table.concat(out)
end

-- A labelled input: html.field("title", "Title", { value = "x", maxlength = 40, type = "text" }).
function html.field(name, label, opts)
  opts = opts or {}
  return '<label for="' .. html.esc(name) .. '">' .. html.esc(label) .. '</label><input id="' .. html.esc(name)
    .. '" name="' .. html.esc(name) .. '" type="' .. html.esc(opts.type or "text") .. '" value="'
    .. html.esc(opts.value) .. '"' .. (opts.maxlength and (' maxlength="' .. opts.maxlength .. '"') or "")
    .. (opts.required and " required" or "") .. ">"
end

return html
