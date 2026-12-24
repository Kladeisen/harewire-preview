// The list of models. There can be a hundred, so it has a field to search in. First come those of this project's
// harewire.toml, then all others, both by the place where they run. A model without a key can be seen but not used.

const MODELS = (app) => {
  /** Names from the config have no slash in them: `go`. All others say where they are: `go/glm-5.4`. */
  const isOwn = (offer) => !offer.name.includes("/");
  const find = (name) => app.state?.models.find((m) => m.name === name) ?? null;
  const titleOf = (offer) => oneLine(offer.title || offer.model || offer.name);

  const price = (offer) => {
    if (offer.local) return "free";
    if (!offer.price) return "price unknown";
    const { input, output } = offer.price;
    return input === 0 && output === 0 ? "free" : `$${input} / $${output}`;
  };

  /** One line about a model that was just chosen. */
  function describe(offer) {
    const room = offer.room ? ` Room for ${short(offer.room)} tokens.` : "";
    if (offer.local)
      return `${titleOf(offer)} runs on this PC. Nothing leaves it, and it costs nothing.${room}`;
    if (!offer.price)
      return `${titleOf(offer)}: its price is not known, so a budget in money stops it.${room}`;
    const { input, output } = offer.price;
    return `${titleOf(offer)}: $${input} in and $${output} out per million tokens.${room}`;
  }

  // ---- the list that opens -------------------------------------------------------------------------------------------

  let options = []; // what can be reached with the arrow keys: { offer, node }
  let at = -1;
  let chosen = () => {};
  let opener = null;

  const search = h("input", {
    type: "text",
    role: "combobox",
    class: "search",
    placeholder: "Find a model",
    autocomplete: "off",
    spellcheck: "false",
    "aria-label": "Find a model",
    "aria-expanded": "true",
    "aria-controls": "models",
    "aria-autocomplete": "list",
    oninput: () => paint(),
    onkeydown: keys,
  });
  const list = h("div", {
    id: "models",
    class: "options",
    role: "listbox",
    "aria-label": "Models",
    // A click on a model leaves the focus in the field, so that the keys go on working.
    onmousedown: (e) => !e.target.closest("button, code") && e.preventDefault(),
  });
  const line = h("p", { class: "fine", "aria-live": "polite" });
  const el = h(
    "div",
    { class: "chooser", role: "dialog", "aria-label": "Choose a model", hidden: true, onfocusout: left },
    h("div", { class: "find" }, icon("search", 17), search),
    list,
    line,
  );

  function option(offer, now) {
    const node = h(
      "div",
      {
        role: "option",
        id: `model-${options.length}`,
        class: "option",
        "aria-selected": String(offer.name === now),
        "aria-disabled": offer.ready ? null : "true",
        onclick: () => pick(offer),
        onmousemove: () =>
          point(
            options.findIndex((o) => o.offer === offer),
            false,
          ),
      },
      h("b", null, titleOf(offer)),
      h("span", null, offer.ready ? price(offer) : "no key yet", offer.room ? ` · ${short(offer.room)}` : ""),
    );
    options.push({ offer, node });
    return node;
  }

  /** Those of one place. If their key is not on this PC, the command that stores it stands above them. */
  function group(place, offers, now) {
    const missing = [...new Set(offers.filter((o) => !o.ready && o.key).map((o) => o.key))];
    return h(
      "div",
      { role: "group", "aria-label": place },
      h("h3", { role: "presentation" }, place),
      missing.map((name) =>
        h("p", { class: "key" }, "Needs a key. In a terminal: ", command(`harewire key ${oneLine(name)}`)),
      ),
      offers.map((o) => option(o, now)),
    );
  }

  function groups(offers, now) {
    const places = [...new Set(offers.map((o) => o.at))];
    return places.map((place) =>
      group(
        oneLine(place || "Other"),
        offers.filter((o) => o.at === place),
        now,
      ),
    );
  }

  function paint() {
    const words = search.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const fits = (o) =>
      words.every((w) => `${o.title} ${o.model} ${o.name} ${o.at}`.toLowerCase().includes(w));
    const hits = app.state.models.filter(fits);
    const own = hits.filter(isOwn);
    const others = hits.filter((o) => !isOwn(o));
    const now = opener?.dataset.model;
    options = [];
    fill(
      list,
      own.length > 0 && [h("h2", { role: "presentation" }, "In this project"), groups(own, now)],
      others.length > 0 && [
        own.length > 0 && h("h2", { role: "presentation" }, "All others"),
        groups(others, now),
      ],
      !hits.length &&
        h(
          "p",
          { class: "none" },
          words.length
            ? `No model with “${calm(search.value.trim())}”.`
            : "No models. Put one into harewire.toml.",
        ),
    );
    fill(line, app.state.models_note && shown(app.state.models_note));
    const current = options.findIndex((o) => o.offer.name === now);
    point(words.length ? options.findIndex((o) => o.offer.ready) : current);
  }

  function point(i, scroll = true) {
    options[at]?.node.classList.remove("at");
    at = i;
    const node = options[at]?.node;
    node?.classList.add("at");
    if (node) search.setAttribute("aria-activedescendant", node.id);
    else search.removeAttribute("aria-activedescendant");
    if (scroll) node?.scrollIntoView({ block: "nearest" });
  }

  function keys(e) {
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 8, PageUp: -8 }[e.key];
    if (step && options.length) {
      e.preventDefault();
      point(Math.max(0, Math.min(options.length - 1, at + step)));
    } else if (e.key === "Enter" && !e.isComposing) {
      e.preventDefault();
      if (options[at]) pick(options[at].offer);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close(true);
    }
  }

  function pick(offer) {
    if (!offer.ready) {
      const words = offer.key
        ? ["No key for it on this PC. In a terminal: ", command(`harewire key ${oneLine(offer.key)}`)]
        : "It cannot be used right now.";
      return void fill(line, `${titleOf(offer)}: `, words);
    }
    close(true);
    chosen(offer);
  }

  function open(button, then) {
    opener = button;
    chosen = then;
    search.value = "";
    el.hidden = false;
    button.setAttribute("aria-expanded", "true");
    paint();
    search.focus();
  }

  function close(back) {
    if (el.hidden) return;
    el.hidden = true;
    const button = document.querySelector("[data-pick=model]");
    button?.setAttribute("aria-expanded", "false");
    if (back) button?.focus();
  }

  function left(e) {
    if (e.relatedTarget && !el.contains(e.relatedTarget) && e.relatedTarget !== opener) close(false);
  }

  return {
    el,
    find,
    titleOf,
    describe,
    open,
    close,
    get isOpen() {
      return !el.hidden;
    },
    refresh: () => !el.hidden && paint(),
  };
};
