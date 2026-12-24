// The message box: the words, which model gets them, how hard it thinks, and whether the checks run. What is written
// while a session is at work waits until it is done. Every session keeps its own words and choices while the page is
// open.

const BOX = (app) => {
  /** The model, effort and check for the next message. null: nobody chose, so it stays as it was. */
  const fresh = () => ({ model: null, effort: null, check: false });
  const home = { draft: "", picks: fresh() }; // for a session that is not there yet
  const owner = () => app.open ?? home;

  const picksOf = (who) => (who.picks ??= fresh());
  const modelOf = (who) => picksOf(who).model ?? who.head?.model ?? app.state?.model ?? null;
  const effortOf = (who) => picksOf(who).effort ?? who.head?.effort ?? app.state?.effort ?? "";
  const busy = (who) => who.head?.state === "working" || who.head?.state === "waiting";

  const sending = new WeakMap(); // owner → whether the words came from the box

  // ---- elements ------------------------------------------------------------------------------------------------------

  const text = h("textarea", {
    id: "box",
    rows: 1,
    "aria-label": "Message",
    // Edge can send what is typed to Microsoft to check it or to go on with it. This page keeps it on this PC.
    spellcheck: "false",
    writingsuggestions: "false",
    oninput: () => {
      owner().draft = text.value;
      grow();
      draw();
    },
    onkeydown: (e) => {
      if (e.key !== "Enter" || e.shiftKey || e.isComposing || e.keyCode === 229) return;
      e.preventDefault();
      submit();
    },
  });
  const picks = h("div", { class: "picks" });
  const go = h("div", { class: "go" });
  const waits = h("div");
  const hint = h("p", { class: "fine", role: "status" });
  const lost = h("div", { class: "lost", role: "alert", hidden: true });
  const form = h(
    "form",
    {
      class: "box",
      onsubmit: (e) => {
        e.preventDefault();
        submit();
      },
    },
    text,
    h("div", { class: "under" }, picks, go),
  );
  const el = h("div", { class: "foot" }, app.talk.newest, lost, waits, app.models.el, form, hint);

  function grow() {
    if (CSS.supports("field-sizing", "content")) return;
    text.style.height = "auto";
    text.style.height = `${text.scrollHeight}px`;
  }

  /** A line under the box. */
  function note(words, { bad = false } = {}) {
    hint.classList.toggle("bad", bad);
    fill(hint, typeof words === "string" ? ticked(words) : words);
  }

  /** Words in the box, for a person to change and send. */
  function put(words) {
    text.value = words;
    owner().draft = words;
    grow();
    draw();
    text.focus();
    text.setSelectionRange(words.length, words.length);
  }

  // ---- what goes with a message ----------------------------------------------------------------------------------------

  /** Draws a part only when something in it has changed. So an open menu stays open while work goes on. */
  const drawn = new WeakMap();
  function keyed(node, key, make) {
    const sign = JSON.stringify(key);
    if (drawn.get(node) === sign) return;
    const had = document.activeElement?.closest("[data-pick], [data-go]");
    const name = node.contains(had) ? had.dataset : null;
    drawn.set(node, sign);
    fill(node, make());
    if (name?.pick) node.querySelector(`[data-pick="${name.pick}"]`)?.focus({ preventScroll: true });
    if (name?.go) (node.querySelector("[data-go]") ?? text).focus({ preventScroll: true });
  }

  function select(name, label, options, now, set) {
    const choices = options.map(([value, words]) => {
      const option = h("option", { value }, words);
      option.selected = value === now;
      return option;
    });
    const menu = h(
      "select",
      { "aria-label": label, "data-pick": name, onchange: () => (set(menu.value), draw()) },
      choices,
    );
    return h("span", { class: "pick" }, menu, icon("more", 16));
  }

  function choose(offer) {
    const who = owner();
    const was = effortOf(who);
    const had = app.models.find(modelOf(who));
    const effort = was ? EFFORT.nearest(was, offer.levels) : offer.effort || "";
    Object.assign(picksOf(who), { model: offer.name, effort });
    let words = app.models.describe(offer);
    if (was && effort !== was && had?.name !== offer.name) {
      const instead = effort
        ? EFFORT.words(effort).toLowerCase()
        : offer.levels.length
          ? "its default effort"
          : "what the model decides";
      words += ` ${EFFORT.words(was)} is not there, so it uses ${instead}.`;
    }
    note(words);
    draw();
  }

  function drawPicks() {
    const who = owner();
    const name = modelOf(who);
    const offer = app.models.find(name);
    const levels = offer?.levels ?? [];
    const effort = effortOf(who);
    const checks = app.state?.checks ?? [];
    const title = offer ? app.models.titleOf(offer) : name ? oneLine(name) : "Choose a model";
    keyed(picks, [!!app.state, name, title, offer?.ready, levels, effort, checks, picksOf(who).check], () => [
      h(
        "button",
        {
          class: `pick${name && offer?.ready !== false ? "" : " missing"}`,
          type: "button",
          "data-pick": "model",
          disabled: !app.state,
          "data-model": name ?? "",
          "aria-haspopup": "dialog",
          "aria-expanded": String(app.models.isOpen),
          "aria-label": `Model: ${title}`,
          onclick: (e) =>
            app.models.isOpen ? app.models.close(true) : app.models.open(e.currentTarget, choose),
        },
        h("span", null, title),
        icon("more", 16),
      ),
      levels.length > 0 &&
        select(
          "effort",
          "How hard it thinks",
          ["", ...levels].map((l) => [l, EFFORT.words(l)]),
          levels.includes(effort) ? effort : "",
          (v) => (picksOf(who).effort = v),
        ),
      checks.length > 0 &&
        select(
          "check",
          "Check when it is done",
          [
            ["", "No check"],
            [
              "yes",
              `Check: ${clip(oneLine(checks[0]), 60)}${checks.length > 1 ? ` and ${checks.length - 1} more` : ""}`,
            ],
          ],
          picksOf(who).check ? "yes" : "",
          (v) => (picksOf(who).check = v === "yes"),
        ),
    ]);
  }

  // ---- the button that fits what is going on ---------------------------------------------------------------------------

  function placeholder(who, on) {
    if (app.lost) return "Harewire is not there. What you write stays here";
    if (who.head && !who.head.here) return "Another program works on this session. Here you can watch it";
    if (who.question) return "Answer above. What you write here waits until this is done";
    if (on) return "Write the next thing. It waits until this is done";
    return who.head ? "What next?" : "Say what should get done";
  }

  function drawGo() {
    const who = owner();
    const on = busy(who);
    const here = who.head?.here !== false;
    const words = text.value.trim();
    const off = !words || !here || app.status !== "open" || sending.has(who);
    text.placeholder = placeholder(who, on);
    keyed(go, [on && here, off, !!who.stopping, app.status === "open"], () => [
      on &&
        here &&
        app.status === "open" &&
        h(
          "button",
          {
            class: "push",
            type: "button",
            "data-go": "stop",
            title: "Esc",
            disabled: !!who.stopping,
            onclick: () => app.stop(who),
          },
          who.stopping ? "Stopping …" : "Stop",
        ),
      (!on || (words && here)) &&
        h(
          "button",
          {
            class: `push${off ? "" : " main"}`,
            type: "submit",
            "data-go": "send",
            "data-only": !on,
            "aria-label": on ? null : "Send",
            title: on ? null : "Send",
            disabled: off,
          },
          icon("send", 16),
          on && "Send when done",
        ),
    ]);
  }

  function drawWaits() {
    const { later } = owner();
    keyed(
      waits,
      [app.open?.id, later?.text],
      () =>
        later &&
        h(
          "div",
          { class: "later" },
          h("p", null, h("small", null, "Waits until this is done. Keep this window open"), calm(later.text)),
          h("button", { class: "quiet", type: "button", onclick: takeBack }, "Take it back"),
        ),
    );
  }

  function draw() {
    drawPicks();
    drawGo();
    drawWaits();
  }

  // ---- sending ---------------------------------------------------------------------------------------------------------

  function takeBack() {
    const who = owner();
    const { later } = who;
    who.later = null;
    if (later) put([later.text, text.value.trim()].filter(Boolean).join("\n"));
  }

  function submit() {
    const words = text.value.trim();
    const who = owner();
    if (!words || sending.has(who)) return;
    if (app.status !== "open")
      return note("Harewire is not there, so nothing was sent. Your words stay here.", { bad: true });
    if (who.head?.here === false)
      return note("Another program works on this session. Here you can only watch it.");
    const offer = app.models.find(modelOf(who));
    if (!modelOf(who)) {
      note("Choose a model first.");
      picks.querySelector("button")?.focus();
      return;
    }
    if (offer && !offer.ready) {
      return note([
        "No key for this model on this PC. In a terminal: ",
        command(`harewire key ${oneLine(offer.key ?? "NAME")}`),
      ]);
    }
    if (busy(who)) {
      who.later = { text: who.later ? `${who.later.text}\n${words}` : words, picks: { ...picksOf(who) } };
      text.value = "";
      who.draft = "";
      note("");
      grow();
      draw();
      return;
    }
    send(who, words, picksOf(who));
  }

  /** The words leave the box when they are in the log, and not before. */
  async function send(who, words, chosen, { fromBox = true } = {}) {
    sending.set(who, fromBox);
    if (owner() === who) text.readOnly = fromBox;
    draw();
    const slow = setTimeout(() => owner() === who && note("Sending …"), 500);
    try {
      const { session } = await app.link.post("/api/say", {
        session: who.id ?? null,
        text: words,
        model: chosen.model,
        effort: chosen.effort,
        check: chosen.check,
      });
      clearTimeout(slow);
      if (fromBox) who.draft = "";
      if (fromBox && owner() === who) {
        text.value = "";
        note("");
        grow();
      }
      const there = app.sent(session, words);
      if (who === home) {
        there.picks = { ...home.picks };
        home.picks = fresh();
        if (!app.open) app.go(there);
      }
    } catch (trouble) {
      clearTimeout(slow);
      // The program already waits for its worker to finish. A 409 can mean somebody else got there first.
      if (!fromBox) giveBack(who, words);
      if (owner() === who) note(trouble.message, { bad: true });
      else app.announce(trouble.message);
    } finally {
      sending.delete(who);
      if (owner() === who) text.readOnly = false;
      draw();
    }
  }

  function giveBack(who, words) {
    who.draft = [words, who.draft].filter(Boolean).join("\n");
    if (owner() === who) {
      text.value = who.draft;
      grow();
    }
  }

  /** A session came to its end. Words that waited go out if it is done, else they come back to the box. */
  function ended(session) {
    const { later } = session;
    if (!later) return;
    session.later = null;
    if (session.head.state === "done") return void send(session, later.text, later.picks, { fromBox: false });
    giveBack(session, later.text);
    if (app.open === session) note("The work stopped before it was done, so your words were not sent.");
    draw();
  }

  // ---- when something else changes ---------------------------------------------------------------------------------------

  /** Another session is open now, or none. */
  function turn() {
    app.models.close(false);
    // The controls close over their owner, even when two sessions look alike.
    drawn.delete(picks);
    drawn.delete(go);
    text.value = owner().draft ?? "";
    text.readOnly = !!sending.get(owner());
    note("");
    grow();
    draw();
  }

  /** The program is there, or it is not. */
  function linked(status, why) {
    const words = {
      ended: ["Harewire has ended. Start it again with: ", command("harewire app")],
      refused: [
        why === "old"
          ? "This window is not let in any more, because Harewire was started again. "
          : why === "used"
            ? "This address was used before, and it works only once. "
            : "This window has no ticket. ",
        "Press Enter in the terminal where Harewire runs: it opens a new window.",
      ],
    }[status];
    lost.hidden = !words;
    if (words) fill(lost, h("p", null, words));
    draw();
  }

  return { el, draw, turn, put, note, ended, linked, focus: () => text.focus({ preventScroll: true }), text };
};
