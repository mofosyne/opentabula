# Weather screen: firmware/scripts/weather.lua ported to Berry for the trial.
# Data: slot("weather"). Same calls as docs/api.md; options are maps.
# Icons and clothing advice adapted from mofosyne/crosspoint-reader (MIT).
import string
import math

# Lua's // rounds down; Berry's integer / rounds towards zero.
def fdiv(a, b)
  var q = a / b
  if q * b != a && (a < 0) != (b < 0) q -= 1 end
  return q
end

def get(m, k) return m == nil ? nil : m.find(k) end

def cloud(x, y, s, dy, grow, color)
  def disc(px, py, r)
    circle(x + s * px / 100, y + s * py / 100 + dy, s * r / 100 + grow, {'fill': true, 'color': color})
  end
  disc(30, 58, 20)
  disc(50, 44, 26)
  disc(74, 60, 18)
  rect(x + s * 30 / 100, y + s * 58 / 100 + dy - grow, s * 44 / 100, s * 22 / 100 + 2 * grow,
    {'fill': true, 'color': color})
end

def sun(cx, cy, r, rays, width)
  circle(cx, cy, r, {'fill': true})
  for i: 0 .. rays - 1
    var a = 2 * math.pi * i / rays
    var c = math.cos(a), s = math.sin(a)
    line(cx + c * r * 1.45, cy + s * r * 1.45, cx + c * r * 2, cy + s * r * 2, {'width': width})
  end
end

# Points are given in percent of an s x s square.
def shape(x, y, s, points, color)
  var p = []
  var i = 0
  while i < points.size()
    p.push(x + s * points[i] / 100)
    p.push(y + s * points[i + 1] / 100)
    i += 2
  end
  polygon(p, {'color': color})
end

def kind(code)
  if code == 0 || code == 1 return "sun" end
  if code == 2 return "partly" end
  if code == 45 || code == 48 return "fog" end
  if (code >= 71 && code <= 77) || code == 85 || code == 86 return "snow" end
  if code >= 95 return "storm" end
  if code >= 51 return "rain" end
  return "cloud"
end

DESCRIPTION = {
  0: "Clear", 1: "Mostly clear", 2: "Partly cloudy", 3: "Cloudy", 45: "Fog", 48: "Fog",
  51: "Drizzle", 53: "Drizzle", 55: "Drizzle", 56: "Freezing drizzle", 57: "Freezing drizzle",
  61: "Light rain", 63: "Rain", 65: "Heavy rain", 66: "Freezing rain", 67: "Freezing rain",
  71: "Snow", 73: "Snow", 75: "Snow", 77: "Snow", 80: "Showers", 81: "Showers",
  82: "Heavy showers", 85: "Snow showers", 86: "Snow showers", 95: "Thunderstorm",
  96: "Thunderstorm, hail", 99: "Thunderstorm, hail",
}

def weather_icon(code, x, y, s)
  var k = kind(code != nil ? code : 3), w = math.max(2, s / 24)
  def px(v) return x + s * v / 100 end
  def py(v) return y + s * v / 100 end
  def stroke(x1, y1, x2, y2) line(px(x1), py(y1), px(x2), py(y2), {'width': w}) end
  if k == "sun"
    sun(x + s / 2, y + s / 2, s * 22 / 100, 8, w)
  elif k == "partly"
    sun(x + s * 62 / 100, y + s * 36 / 100, s * 17 / 100, 8, w)
    cloud(x, y, s, s * 6 / 100, math.max(2, s / 18), WHITE) # a white margin round the cloud
    cloud(x, y, s, s * 6 / 100, 0, BLACK)
  elif k == "cloud"
    cloud(x, y, s, 0, 0, BLACK)
  elif k == "fog"
    cloud(x, y, s, fdiv(-s * 8, 100), 0, BLACK)
    stroke(18, 78, 80, 78)
    stroke(28, 90, 90, 90)
  elif k == "rain"
    cloud(x, y, s, fdiv(-s * 8, 100), 0, BLACK)
    for i: 0 .. 2 stroke(37 + 18 * i, 74, 29 + 18 * i, 94) end
  elif k == "snow"
    cloud(x, y, s, fdiv(-s * 8, 100), 0, BLACK)
    for i: 0 .. 2
      circle(px(34 + 17 * i), py(82 + (i % 2) * 8), math.max(2, s / 18), {'fill': true})
    end
  else
    cloud(x, y, s, fdiv(-s * 10, 100), 0, BLACK)
    shape(x, y, s, [54, 60, 38, 84, 50, 84, 44, 100, 66, 74, 54, 74, 62, 60])
  end
end

TEE = [30, 10, 42, 10, 50, 20, 58, 10, 70, 10, 95, 30, 82, 48, 72, 40, 72, 92, 28, 92, 28, 40, 18, 48, 5, 30]
SLEEVES = [30, 8, 42, 8, 50, 18, 58, 8, 70, 8, 90, 32, 95, 92, 82, 92, 74, 46, 72, 94, 28, 94, 26, 46,
  18, 92, 5, 92, 10, 32]
COAT = [30, 6, 42, 6, 50, 16, 58, 6, 70, 6, 90, 30, 95, 94, 82, 94, 74, 44, 74, 100, 26, 100, 26, 44,
  18, 94, 5, 94, 10, 30]

clothing = {}

def outer(points, seam_to)
  return def (x, y, s)
    shape(x, y, s, points)
    if seam_to != nil
      line(x + s / 2, y + s * 22 / 100, x + s / 2, y + s * seam_to / 100, {'width': 2, 'color': WHITE})
    end
  end
end

clothing["T-shirt"] = outer(TEE)
clothing["Cardigan"] = outer(SLEEVES, 90)
clothing["Jacket"] = outer(SLEEVES, 90)
clothing["Coat"] = outer(COAT, 96)
clothing["Warm coat"] = def (x, y, s)
  outer(COAT, 96)(x, y, s)
  for i: 0 .. 2
    circle(x + s * 58 / 100, y + s * (40 + 17 * i) / 100, math.max(1, s / 22), {'fill': true, 'color': WHITE})
  end
end

clothing["Umbrella"] = def (x, y, s)
  var cx = x + s / 2, r = s * 44 / 100
  var top = y + s * 8 / 100 + r
  circle(cx, top, r, {'fill': true})
  rect(x, top + 1, s, r + 1, {'fill': true, 'color': WHITE}) # keep the top half of the disc
  var w = 3, foot = y + s * 88 / 100
  line(cx, top, cx, foot, {'width': w})
  line(cx, foot, cx - s * 10 / 100, foot, {'width': w})
  line(cx - s * 10 / 100, foot, cx - s * 10 / 100, y + s * 80 / 100, {'width': w})
end

clothing["Sunscreen"] = def (x, y, s) sun(x + s / 2, y + s / 2, s * 20 / 100, 12, 2) end

clothing["Layers"] = def (x, y, s)
  for i: 0 .. 2
    var top = y + s * (22 + 22 * i) / 100
    line(x + s * 10 / 100, top + s * 12 / 100, x + s / 2, top - s * 6 / 100, {'width': 3})
    line(x + s / 2, top - s * 6 / 100, x + s * 90 / 100, top + s * 12 / 100, {'width': 3})
  end
end

# What to wear and bring for a day.
def advice(day)
  var list = []
  var hi = get(day, 'max'), lo = get(day, 'min')
  if hi != nil
    list.push(hi < 10 ? "Warm coat" : hi < 15 ? "Coat" : hi < 20 ? "Jacket" : hi < 25 ? "Cardigan" : "T-shirt")
    if lo != nil && lo < 15 && hi >= 18 && hi - lo >= 8 list.push("Layers") end
  end
  var rain = get(day, 'rain'), uv = get(day, 'uv')
  if rain != nil && rain >= 40 list.push("Umbrella") end
  if uv != nil && uv >= 6 list.push("Sunscreen") end
  return list
end

WEEKDAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]

def weekday(date) # "YYYY-MM-DD", Sakamoto's method
  var parts = string.split(date, "-")
  if parts.size() != 3 return "" end
  var y = int(parts[0]), m = int(parts[1]), d = int(parts[2])
  var offset = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4]
  if m < 3 y -= 1 end
  return WEEKDAYS[(y + y / 4 - y / 100 + y / 400 + offset[m - 1] + d) % 7]
end

def degrees(v) return v != nil ? str(v) + "°" : "-" end

def render(ctx)
  var w = slot("weather")

  if w != nil && get(w, 'stale') == true # a bar in place of the date, so old data is not read as today's
    rect(0, 0, WIDTH, 64, {'fill': true})
    var day = get(w, 'updated_day'), at = get(w, 'updated')
    text(400, 12, "Out of date: updated " + (day != nil ? day : "") + " " + (at != nil ? at : ""),
      {'font': "bold32", 'align': "center", 'color': WHITE, 'max_w': 760})
  else
    var now = ctx.time("%A %d %B")
    text(24, 12, now != nil ? now : "OpenTabula", {'font': "bold32", 'max_w': 520})
    if w != nil text(776, 18, get(w, 'place'), {'font': "sans24", 'align': "right", 'max_w': 220}) end
    line(24, 62, 776, 62, {'width': 2})
  end

  var days = get(w, 'days')
  if days == nil || days.size() == 0
    text(400, 180, "No forecast yet", {'font': "bold48", 'align': "center"})
    text(400, 260, "To set up Wi-Fi: press the middle button, then the top one", {'align': "center", 'max_w': 752})
    return
  end

  var today = days[0]
  var now = get(w, 'now')
  if now == nil now = {'temp': get(today, 'max'), 'code': get(today, 'code')} end
  var code = get(now, 'code')

  # now
  weather_icon(code, 24, 78, 170)
  var width = text(220, 82, degrees(get(now, 'temp')), {'font': "digits128"})
  text(220 + width / 2, 232, code != nil ? DESCRIPTION.find(code, "") : "",
    {'font': "bold24", 'align': "center", 'max_w': 280})

  # today
  line(500, 80, 500, 266)
  text(640, 76, degrees(get(today, 'min')) + " to " + degrees(get(today, 'max')), {'font': "bold48", 'align': "center"})
  var items = advice(today)
  for i: 0 .. items.size() - 1 # two per row
    var x = 506 + 140 * (i % 2)
    var y = 138 + 50 * (i / 2)
    clothing[items[i]](x, y + 2, 40)
    text(x + 44, y + 12, items[i], {'font': "sans18", 'max_w': 98})
  end
  var morning = get(today, 'morning'), midday = get(today, 'midday'), afternoon = get(today, 'afternoon')
  if morning != nil && midday != nil && afternoon != nil
    text(640, 242, "8h " + degrees(morning) + "   12h " + degrees(midday) + "   16h " + degrees(afternoon),
      {'font': "sans18", 'align': "center"})
  end

  # the days after today
  line(24, 276, 776, 276, {'width': 2})
  var shown = math.min(days.size() - 1, 4)
  if shown > 0
    var column = 752 / shown
    for i: 1 .. shown
      var day = days[i]
      var cx = 24 + column * (i - 1) + column / 2
      text(cx, 288, weekday(day['date']), {'font': "bold24", 'align': "center"})
      weather_icon(get(day, 'code'), cx - 36, 316, 72)
      text(cx, 392, degrees(get(day, 'min')) + " to " + degrees(get(day, 'max')), {'font': "sans24", 'align': "center"})
      var rain = get(day, 'rain')
      if rain != nil text(cx, 422, str(rain) + "% rain", {'font': "sans18", 'align': "center"}) end
      if i > 1 line(24 + column * (i - 1), 292, 24 + column * (i - 1), 440) end
    end
  end

  # footer
  var footer = []
  var updated = get(w, 'updated')
  if updated != nil footer.push("Updated " + updated) end
  var percent = ctx.battery()
  if percent != nil footer.push("Battery " + str(percent) + "%") end
  text(24, 452, footer.concat("   "), {'font': "sans18"})
  text(776, 452, "Weather: Open-Meteo.com", {'font': "sans18", 'align': "right"})
end
