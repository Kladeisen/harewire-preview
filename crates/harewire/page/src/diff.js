// What changed in a file, line by line. Each line is an element of its own with its sign in a column of its own, so no
// line can look like another one.

const DIFF = (() => {
  const HOW = { new: "new", changed: "", deleted: "deleted" };

  const sizes = (file) => [
    h(
      "span",
      { class: "plus", "aria-label": `${many(file.plus ?? 0, "line")} added` },
      `+${number(file.plus ?? 0)}`,
    ),
    " ",
    h(
      "span",
      { class: "minus", "aria-label": `${many(file.minus ?? 0, "line")} removed` },
      `−${number(file.minus ?? 0)}`,
    ),
  ];

  function row([kind, old, now, text]) {
    if (kind === "@")
      return h("p", { class: "gap" }, h("span"), h("b"), h("span", null, text ? shown(text) : "…"));
    const cls = kind === "+" ? "in" : kind === "-" ? "out" : null;
    const sign = kind === "+" ? "+" : kind === "-" ? "−" : " ";
    return h(
      "p",
      { class: cls },
      h("span", null, (kind === "-" ? old : now) ?? ""),
      h("b", null, sign),
      h("span", null, shown(text ?? "")),
    );
  }

  /** The lines in a box. `whole`: long lines are broken, so that none of them goes on where nobody sees it. */
  function lines(all, { whole = false, label = "The change, line by line" } = {}) {
    const box = h("div", {
      class: `lines${whole ? " whole" : ""}`,
      tabindex: 0,
      role: "region",
      "aria-label": label,
    });
    box.append(h("div", null, all.map(row)));
    return box;
  }

  /** What cannot be shown is said. */
  function body(file, options) {
    if (!file.lines) return h("p", { class: "fine" }, "This is not text, so its lines cannot be shown.");
    if (!file.lines.length)
      return h("p", { class: "fine" }, "No line is different. Only the line ends are, or nothing.");
    return [
      lines(file.lines, options),
      file.more > 0 &&
        h(
          "p",
          { class: "missing" },
          `${many(file.more, "more line")} of this change ${file.more === 1 ? "is" : "are"} not shown here.`,
        ),
    ];
  }

  /** A file with its name and its lines. */
  const draw = (file, options) =>
    h(
      "div",
      { class: "file" },
      h(
        "div",
        { class: "path" },
        h("code", null, shown(file.path)),
        HOW[file.how] && h("em", null, HOW[file.how]),
        h("span", null, sizes(file)),
      ),
      body(file, options),
    );

  return { draw, body, lines, sizes };
})();
