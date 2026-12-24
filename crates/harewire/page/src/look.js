// How the page looks: its colours, the picture behind it, and which place that shows. Kept in this browser.

const LOOK = (app) => {
  const KEPT = "harewire.look";
  const THEMES = [
    ["light", "Light"],
    ["dark", "Dark"],
    ["auto", "Automatic"],
  ];
  const PLACE_NAMES = [
    ["cove", "The cove"],
    ["light", "The old light"],
    ["mill", "The mill"],
  ];

  /** What the parts of each place stand for. The same things as in the line at the bottom. */
  const sameEverywhere = [
    ["answering", "Bright windows, smoke", "it is working"],
    ["waiting", "The lamp at the door", "a question waits for you, and the hare sits up"],
  ];
  const SHOWS = {
    cove: [
      ["budget", "The fire and ten logs", "what is left of the budget"],
      ["checks", "The sky", "clears when the checks pass, snows hard when they fail"],
    ],
    light: [
      ["budget", "The fire on the beam", "what is left of the budget"],
      ["checks", "The sky and the sea fog", "clear when the checks pass, it snows hard when they fail"],
    ],
    mill: [
      ["budget", "The fire and ten logs", "what is left of the budget"],
      ["checks", "The sky and the mist", "clear when the checks pass, it snows hard when they fail"],
    ],
  };

  const look = { theme: "auto", on: true, place: "cove" };
  try {
    const kept = JSON.parse(localStorage.getItem(KEPT)) ?? {};
    if (THEMES.some(([v]) => v === kept.theme)) look.theme = kept.theme;
    if (typeof kept.on === "boolean") look.on = kept.on;
    if (Object.hasOwn(SHOWS, kept.place)) look.place = kept.place;
  } catch {
    // Nothing kept, or something that nobody here wrote. Then it looks as it does at first.
  }

  const root = document.documentElement;
  const dark = matchMedia("(prefers-color-scheme: dark)");

  /** Colours for the page, and whether a bright picture lies behind a dark page, which then has to cover more of it. */
  function tone() {
    const isDark = look.theme === "dark" || (look.theme === "auto" && dark.matches);
    root.dataset.theme = isDark ? "dark" : "light";
    root.dataset.scene = !look.on ? "off" : app.scene.info.why ? "calm" : "on";
    app.scene.look({ on: look.on, place: look.place });
    root.toggleAttribute("data-glare", look.on && isDark && app.scene.day > 0.3);
  }

  function set(change) {
    Object.assign(look, change);
    try {
      localStorage.setItem(KEPT, JSON.stringify(look));
    } catch {
      // Then it lasts as long as the page.
    }
    tone();
    draw();
  }

  dark.addEventListener("change", tone);
  setInterval(tone, 60000);

  // ---- the panel -------------------------------------------------------------------------------------------------------

  const el = h("div");

  const radio = (name, value, now, change, ...kids) =>
    h(
      "label",
      null,
      h("input", { type: "radio", name, value, checked: value === now, onchange: () => set(change) }),
      kids,
    );

  function picture() {
    const { why, slow } = app.scene.info;
    if (why) return `This PC cannot draw it (${why}), so only the colours of the hour are left.`;
    if (!slow) return "Its light follows your clock, and it rests when nothing goes on.";
    const reason =
      slow === "none" ? "Without a graphics card" : "The graphics card is slow or busy right now, so";
    return `Its light follows your clock. ${reason} the picture stands still and changes when something happens.`;
  }

  const KEYS = [
    ["Enter", "sends, Shift Enter makes a new line"],
    ["/", "to the message box"],
    ["Ctrl K", "find a session"],
    ["Alt Y S P N", "answer a question"],
    ["Esc", "closes what is open, or stops the work"],
  ];

  function draw() {
    const active = el.contains(document.activeElement) ? document.activeElement : null;
    const back = active && `input[name="${active.name}"][value="${active.value}"]`;
    const shows = !app.scene.info.why && look.on;
    const point = (part) => () => app.scene.point(part);
    fill(
      el,
      h(
        "section",
        { class: "line" },
        h("h3", null, "Colours"),
        h(
          "div",
          { class: "seg", role: "radiogroup", "aria-label": "Colours" },
          THEMES.map(([v, words]) => radio("theme", v, look.theme, { theme: v }, words)),
        ),
      ),
      h(
        "section",
        null,
        h(
          "label",
          { class: "switch" },
          h("h3", null, "Scene"),
          h("input", {
            type: "checkbox",
            role: "switch",
            name: "scene",
            value: "on",
            checked: look.on,
            onchange: (e) => set({ on: e.target.checked }),
          }),
        ),
        h(
          "div",
          { class: "places", role: "radiogroup", "aria-label": "Which place" },
          PLACE_NAMES.map(([v, name]) =>
            radio(
              "place",
              v,
              look.on && look.place,
              { on: true, place: v },
              h("img", { src: THUMBS[v], alt: "", width: 136, height: 85 }),
              h("span", null, name),
            ),
          ),
        ),
        look.on && h("p", { class: "fine" }, picture()),
        shows &&
          h(
            "dl",
            { class: "shows" },
            [...sameEverywhere, ...SHOWS[look.place]].map(([part, what, means]) =>
              h(
                "div",
                { onmouseenter: point(part), onmouseleave: point(null) },
                h("dt", null, what),
                h("dd", null, means),
              ),
            ),
          ),
        shows &&
          h(
            "p",
            { class: "fine" },
            "You never have to read it from the picture. The line at the bottom always says it in words.",
          ),
      ),
      h(
        "section",
        null,
        h("h3", null, "Keys"),
        h(
          "dl",
          { class: "hints" },
          KEYS.map(([keys, words]) => [
            h(
              "dt",
              null,
              keys.split(" ").flatMap((k) => [h("kbd", null, k), " "]),
            ),
            h("dd", null, words),
          ]),
        ),
      ),
    );
    if (back) el.querySelector(back)?.focus({ preventScroll: true });
  }

  return { el, tone, draw, load: draw, title: "Look" };
};
