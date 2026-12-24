// The words of a model as elements. markdown.js has read them, here they get their look. While an answer arrives, only
// the blocks at its end are made anew.

const ANSWER = (() => {
  // ---- a line --------------------------------------------------------------------------------------------------------

  function link({ url, kids }) {
    const label = kids
      .map((k) => (typeof k === "string" ? k : (k.text ?? "")))
      .join("")
      .trim();
    const where = MARKDOWN.address(url);
    const bare =
      label === url ||
      label.replace(/^https:\/\//, "").replace(/\/$/, "") === where ||
      /^https?:/i.test(label);
    // The words of a link can say anything. Where it leads is always beside them.
    return h(
      "a",
      { href: url, target: "_blank", rel: "noopener noreferrer", title: url },
      bare ? where : [h("span", { class: "label" }, nodes(kids)), " ", h("span", { class: "to" }, where)],
    );
  }

  const nodes = (all) =>
    all.map((node) => {
      if (typeof node === "string") return calm(node);
      if (node.kind === "code") return h("code", null, shown(node.text));
      if (node.kind === "break") return h("br");
      if (node.kind === "link") return link(node);
      return h(node.kind, null, nodes(node.kids));
    });

  const line = (text, half) => nodes(MARKDOWN.inline(text, half));

  // ---- a block -------------------------------------------------------------------------------------------------------

  function code(block) {
    const text = h("code", null, shown(block.text));
    const box = h(
      "pre",
      { tabindex: 0, "aria-label": block.lang ? `Code, ${oneLine(block.lang)}` : "Code" },
      text,
    );
    // What is copied is what was seen: a letter that nobody can see is a code in both.
    const copy = copyButton(() => text.textContent, { from: () => text });
    return h(
      "div",
      { class: "code" },
      h("div", null, h("span", null, clip(oneLine(block.lang), 40)), copy),
      box,
    );
  }

  function table({ head, sides, rows }) {
    const cell = (tag) => (text, i) =>
      h(tag, { scope: tag === "th" ? "col" : null, "data-side": sides[i] || null }, line(text));
    return h(
      "div",
      { class: "scroll", tabindex: 0, role: "region", "aria-label": "Table" },
      h(
        "table",
        null,
        h("thead", null, h("tr", null, head.map(cell("th")))),
        h(
          "tbody",
          null,
          rows.map((r) => h("tr", null, r.map(cell("td")))),
        ),
      ),
    );
  }

  function list({ ordered, start, wide, items }, half) {
    const point = (blocks, last) =>
      h(
        "li",
        null,
        blocks.map((b, i) => {
          const open = half && last && i === blocks.length - 1;
          return b.kind === "p" && !wide ? line(b.text, open) : draw(b, open);
        }),
      );
    const kids = items.map((blocks, i) => point(blocks, i === items.length - 1));
    return h(
      ordered ? "ol" : "ul",
      { start: ordered && start !== 1 ? start : null, class: wide ? "wide" : null },
      kids,
    );
  }

  function draw(block, half = false) {
    const last = (all) => all.map((b, i) => draw(b, half && i === all.length - 1));
    if (block.kind === "p") return h("p", null, line(block.text, half));
    // The page has its own headings above these, so the largest of an answer is one of the third kind.
    if (block.kind === "h") return h(`h${Math.min(6, block.level + 2)}`, null, line(block.text, half));
    if (block.kind === "code") return code(block);
    if (block.kind === "list") return list(block, half);
    if (block.kind === "table") return table(block);
    if (block.kind === "quote") return h("blockquote", null, last(block.blocks));
    return h("hr");
  }

  /** A whole text at once. */
  const all = (text) => MARKDOWN.parse(text).map((block) => draw(block));

  /** A text that grows: flow(el).set("so far", true) */
  function flow(el) {
    let had = [];
    function set(text, half) {
      const blocks = MARKDOWN.parse(text, half);
      const now = blocks.map((block, i) => {
        const open = half && i === blocks.length - 1;
        return { block, open, key: `${open}${JSON.stringify(block)}` };
      });
      let same = 0;
      while (same < now.length && same < had.length && now[same].key === had[same].key) same++;
      // Code that only got longer keeps its element, and with it the place somebody scrolled to.
      const [next, was] = [now[same], had[same]];
      if (
        next?.block.kind === "code" &&
        was?.block.kind === "code" &&
        next.block.lang === was.block.lang &&
        same === had.length - 1
      ) {
        fill(was.node.querySelector("code"), shown(next.block.text));
        next.node = was.node;
        same++;
      }
      for (const old of had.slice(same)) old.node.remove();
      for (const [i, one] of now.entries()) {
        if (i < same) one.node = had[i].node;
        else el.append((one.node = draw(one.block, one.open)));
      }
      had = now;
    }
    return { set };
  }

  return { all, flow };
})();
