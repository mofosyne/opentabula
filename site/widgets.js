// The widget gallery: the list and the pictures come from widgets/index.json, which the site
// build draws with the emulator from the firmware's own widgets, with made-up data.
(async () => {
  const list = document.getElementById("widgets");
  const make = (tag, text, className) => {
    const element = document.createElement(tag);
    if (text !== undefined) element.textContent = text;
    if (className) element.className = className;
    return element;
  };
  try {
    const reply = await fetch("widgets/index.json");
    if (!reply.ok) throw new Error(reply.status);
    const widgets = await reply.json();
    const jump = document.getElementById("jump");
    for (const widget of widgets) {
      const name = widget.id[0].toUpperCase() + widget.id.slice(1);
      const link = make("a", name);
      link.href = "#" + widget.id;
      jump.append(link, " ");
      const section = make("section", undefined, "widget");
      section.id = widget.id;
      section.append(make("h2", name), make("p", widget.about));
      const needs = widget.needs.length ? "Needs " + widget.needs.join(" and ") + "." : "Needs nothing but the device.";
      section.append(make("p", needs, "muted"));
      if (widget.settings.length) {
        const shown = widget.settings.map(s => s.default === undefined ? s.label : `${s.label} (${s.default})`);
        section.append(make("p", "Settings: " + shown.join(", ") + ".", "muted"));
      }
      const source = make("a", `layouts/widgets/${widget.id}.lua`);
      source.href = `https://github.com/mofosyne/opentabula/blob/main/layouts/widgets/${widget.id}.lua`;
      const sourceLine = make("p", "Source: ", "muted");
      sourceLine.append(source);
      section.append(sourceLine);
      const row = make("div", undefined, "pictures");
      for (const picture of widget.pictures) {
        const figure = make("figure");
        const image = make("img", undefined, "screen");
        image.src = "widgets/" + picture.file;
        image.alt = `${name} in a box of ${picture.columns} × ${picture.rows} cells, with made-up data.`;
        image.width = picture.columns * 200;
        image.height = picture.rows * 120;
        figure.append(image, make("figcaption", `${picture.columns} × ${picture.rows} cells`));
        row.append(figure);
      }
      section.append(row);
      list.append(section);
    }
    document.getElementById("loading").remove();
  } catch (error) {
    document.getElementById("loading").textContent = "The gallery could not be loaded. Reload the page to try again.";
  }
})();
