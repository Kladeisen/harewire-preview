// The list of sessions on the left: one line for each, the newest first, by day.

const SESSIONS = (app) => {
  const AT_ONCE = 150;
  let most = AT_ONCE;
  const rows = new WeakMap(); // session → { sign, node }

  const find = h("input", {
    type: "search",
    placeholder: "Find a session",
    "aria-label": "Find a session",
    oninput: () => {
      most = AT_ONCE;
      draw();
    },
  });
  const list = h("div", { class: "runs" });
  const where = h("div", { class: "where" });

  /** Only these say in words what they are, because something goes on or somebody has to do something. */
  const LOUD = new Set(["working", "waiting", "cut"]);

  function row(session) {
    const { head } = session;
    const state = app.stateOf(session);
    const title = oneLine(head.title || "Without words");
    const time = whenOf(head.ts);
    const sign = JSON.stringify([state, title, time, head.number, head.here, session === app.open]);
    const had = rows.get(session);
    if (had?.sign === sign) return had.node;
    const about = [
      `Session ${head.number ?? ""}`,
      STATES[state].words,
      time,
      money(head.usd),
      many(head.requests ?? 1, "request"),
    ];
    const node = h(
      "button",
      {
        class: "row",
        type: "button",
        "data-id": session.id,
        "data-state": state,
        "aria-current": session === app.open ? "true" : null,
        title: `${title}\n${about.join(" · ")}${head.here ? "" : "\nAnother program works on it"}`,
        onclick: () => app.go(session),
      },
      h("small", { "aria-hidden": "true" }, head.number ?? ""),
      h("b", null, title),
      h(
        "span",
        null,
        mark(state),
        h(
          "i",
          { class: LOUD.has(state) ? null : "heard" },
          LOUD.has(state) ? STATES[state].words : ` ${STATES[state].words}`,
        ),
        !LOUD.has(state) && h("em", null, time),
      ),
    );
    rows.set(session, { sign, node });
    return node;
  }

  function fits(session, words) {
    const { head } = session;
    const state = app.stateOf(session);
    const text = `${head.title ?? ""} #${head.number} ${STATES[state].words}`.toLowerCase();
    return words.every((w) => text.includes(w) || String(head.number) === w);
  }

  function draw() {
    const words = find.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const all = [...app.sessions.values()]
      .filter((s) => fits(s, words))
      .sort((a, b) => b.head.ts - a.head.ts);
    const active = document.activeElement?.closest?.(".row")?.dataset.id;
    const parts = [];
    for (const session of all.slice(0, most)) {
      const day = dayOf(session.head.ts);
      if (parts.at(-1)?.day !== day) parts.push({ day, nodes: [] });
      parts.at(-1).nodes.push(h("li", null, row(session)));
    }
    const nothing = find.value.trim()
      ? `No session with “${find.value.trim()}”.`
      : "No sessions yet. What you start is kept here.";
    fill(
      list,
      parts.map(({ day, nodes }) => [h("h2", null, day), h("ul", null, nodes)]),
      !all.length && h("p", { class: "none" }, nothing),
      all.length > most &&
        h(
          "button",
          { class: "quiet more", type: "button", onclick: () => ((most += 500), draw()) },
          `Show ${many(all.length - most, "older one")}`,
        ),
    );
    if (active) list.querySelector(`[data-id="${CSS.escape(active)}"]`)?.focus({ preventScroll: true });
    fill(where, "Works in", h("code", { title: app.state?.folder }, oneLine(app.state?.folder ?? "")));
  }

  /** Up and down through the list, from the search field on. */
  function key(e) {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return false;
    if (e.target !== find && !e.target.matches?.(".row")) return false;
    const all = [...list.querySelectorAll(".row")];
    const next = all.indexOf(e.target) + (e.key === "ArrowDown" ? 1 : -1);
    (all[next] ?? (next < 0 ? find : null))?.focus();
    return true;
  }

  const el = h(
    "nav",
    { class: "side", id: "sessions", "aria-label": "Sessions" },
    h(
      "div",
      { class: "brand" },
      h("h1", null, "Harewire"),
      h(
        "button",
        { class: "new", type: "button", onclick: () => (app.go(null), app.box.focus()) },
        icon("plus"),
        "New session",
      ),
    ),
    h("div", { class: "find" }, icon("search", 17), find),
    where,
    list,
  );

  return { el, draw, key, find };
};
