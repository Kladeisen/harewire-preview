// A question from the program. This is the moment that decides whether people can trust it, so everything it knows is
// on the card, nothing on it can pass for something else, and no key answers it that was meant for the message box:
//
//   - only Alt with a letter answers, never a letter alone, and no key that is held down
//   - nothing answers in the first moment after the card has appeared, because then nobody can have read it
//   - what leaves the fence has a key of its own. Who has said Alt Y twenty times today does not open it in passing

const QUESTION = (app) => {
  const TOO_SOON = 400; // ms
  let seen = { id: null, at: 0 };

  const upper = (text) => text.charAt(0).toUpperCase() + text.slice(1);
  const mine = (q) => q.kind !== "tools";

  // ---- the answers that are possible ---------------------------------------------------------------------------------

  /** [answer, key, words, what it means]. The first one is never the one that opens the fence. */
  function answers(q) {
    if (!mine(q)) {
      return [
        ["yes", "Y", "Use them", "As they are now, from here on."],
        ["no", "N", "Leave them out", "The model does not get to see them."],
      ];
    }
    const opens = !!q.needs;
    const covers = q.covers ? upper(oneLine(q.covers)) : "";
    const no = ["no", "N", "No", "It does not happen. You can say what to do instead."];
    const yes = [
      [
        "once",
        opens ? "O" : "Y",
        opens ? "Open it, once" : "Yes, once",
        q.file ? "Only this change." : "Only this one time.",
      ],
      covers && [
        "session",
        "S",
        opens ? "Open it, for this session" : "Yes, for this session",
        `${covers}, until this session ends.`,
      ],
      covers && [
        "project",
        "P",
        opens ? "Open it, for this project" : "Yes, for this project",
        `${covers}, from now on.`,
      ],
      q.wider && [
        "wider",
        "A",
        "Yes, to all like it",
        `${upper(oneLine(q.wider))}, from now on in this project.`,
      ],
    ].filter(Boolean);
    return opens ? [no, ...yes] : [...yes, no];
  }

  // ---- what it is about ------------------------------------------------------------------------------------------------

  const headingPath = (q) => q.file?.path ?? (q.tool.startsWith("file.") ? q.path : null);

  function heading(q) {
    if (!mine(q)) return [h("code", null, oneLine(q.plugin)), " is not what it was when you last used it"];
    const path = headingPath(q);
    if (path) {
      const verb = { new: "Make", deleted: "Delete" }[q.file?.how] ?? "Change";
      return [`${verb} `, h("code", null, shown(path)), "?"];
    }
    if (q.command != null) return "Run this command?";
    return ["Use ", h("code", null, oneLine(q.tool)), "?"];
  }

  /** Letters that have to be read, whole and with every line marked. */
  function words(text, label) {
    const n = linesOf(text).length;
    return [
      n > 1 && h("p", { class: "fine" }, `${number(n)} lines. Each begins with a bar.`),
      h("pre", { tabindex: 0, "aria-label": label }, barred(text)),
    ];
  }

  function about(q) {
    if (!mine(q)) return toolNews(q);
    const parts = [];
    if (q.path != null && (!q.path || q.path !== headingPath(q))) parts.push(marked("path", q.path));
    if (q.command != null) {
      if (headingPath(q)) parts.push(h("h4", null, "Command"));
      parts.push(words(q.command, "The command"));
    }
    if (q.file) parts.push(DIFF.body(q.file, { whole: true }));
    const args = (q.args ?? []).map(([name, text]) => marked(name, textOf(text)));
    if (q.file && args.length) {
      parts.push(
        h(
          "details",
          { class: "sent", open: true },
          h("summary", null, "The call, letter by letter"),
          h("div", null, args),
        ),
      );
    } else parts.push(...args);
    return parts.length ? parts : h("p", null, "It says nothing else.");
  }

  function toolNews(q) {
    return [
      (q.new ?? []).map(([tool, text]) => [
        h("h4", null, "New: ", h("code", null, oneLine(tool))),
        words(textOf(text), "What it says"),
      ]),
      (q.changed ?? []).map(([tool, field, lines]) => [
        h("h4", null, "Changed: ", h("code", null, oneLine(tool)), `, its ${oneLine(field)}`),
        Array.isArray(lines)
          ? DIFF.lines(
              lines.map((l) => (l.length === 2 ? [l[0], null, null, l[1]] : l)),
              { whole: true },
            )
          : marked("now", textOf(lines)),
      ]),
    ];
  }

  /**
   * The program's title and reason can add details even when they repeat the heading. Only one thing is left out: a title that is
   * letter by letter the tool and the path, which the heading and the first line have just said.
   */
  function facts(q) {
    if (!mine(q))
      return [
        h("p", null, "Its tools say something else now. Until you agree the model does not get to see it."),
      ];
    return [
      h("p", null, "Asked for by the tool ", h("code", null, oneLine(q.tool)), ". Nothing has happened yet."),
      q.title && q.title !== [q.tool, headingPath(q)].filter(Boolean).join(" ") && h("p", null, shown(q.title)),
      q.why && h("p", { class: "why" }, h("strong", null, "Why: "), shown(q.why)),
    ];
  }

  function reach(q) {
    if (!mine(q)) return null;
    if (q.needs || q.opens?.length) {
      return h(
        "div",
        { class: "opens", role: "note" },
        [q.needs && `Needs: ${q.needs}`, ...(q.opens ?? [])]
          .filter(Boolean)
          .map((line) => h("p", null, h("b", { "aria-hidden": "true" }, "!"), h("span", null, shown(line)))),
      );
    }
    if (q.file)
      return h(
        "p",
        null,
        q.file.more || !q.file.lines ? "" : "This is the whole change, nothing is left out. ",
        "You can take it back later.",
      );
    if (q.needs === "") return h("p", null, "It runs in the fence: this folder, and no network.");
    return h(
      "p",
      null,
      "It can do whatever you can do on this PC. Changed files in this folder can be taken back, nothing else can.",
    );
  }

  // ---- the card ----------------------------------------------------------------------------------------------------------

  function draw(session) {
    const q = session.question;
    const id = `question-${String(q.id).replace(/[^\w-]/g, "")}`;
    const since = h("span", { class: "since" });
    const exact = h("div", { class: "exact" }, about(q));
    const more = h("p", { class: "missing", hidden: true });
    const below = h("div", { class: "answers", role: "group", "aria-label": "Your answer" });
    const card = h(
      "section",
      { class: `ask${q.needs ? " opening" : ""}`, "aria-labelledby": id, tabindex: -1 },
      h("header", null, h("h3", { id }, heading(q)), since),
      facts(q),
      q.needs ? reach(q) : null,
      exact,
      more,
      q.needs ? null : reach(q),
      below,
    );
    card.question = q;
    card.session = session;
    card.tick = () => {
      const waited = Math.max(1, Math.round((Date.now() - q.since) / 1000));
      since.textContent = app.lost ? "" : `waits ${seconds(waited)}`;
      // Whatever does not fit in its box is said, not only cut.
      const long = [...exact.querySelectorAll("pre, .lines")].some(
        (b) => b.scrollHeight > b.clientHeight + 4,
      );
      const closed = more.firstChild === null;
      if (long && closed) {
        const open = h(
          "button",
          {
            class: "quiet",
            type: "button",
            onclick: () => (exact.classList.add("all"), (more.hidden = true)),
          },
          "Show all of it",
        );
        fill(more, "There is more than fits in here. Scroll in it, or ", open);
        more.hidden = false;
      }
    };
    if (session.head.here && !app.lost) {
      choices(below, session, q);
    } else {
      const why = {
        ended: "Harewire has ended, so this cannot be answered any more.",
        refused: "This window is not let in any more, so this cannot be answered here.",
      }[app.status];
      const elsewhere = "Another program works on this session. The question can only be answered there.";
      fill(below, h("p", { class: "fine" }, why ?? elsewhere));
    }
    return card;
  }

  function choices(below, session, q) {
    const buttons = answers(q).map(([answer, key, title, means]) =>
      h(
        "button",
        {
          type: "button",
          "data-answer": answer,
          "aria-keyshortcuts": `Alt+${key}`,
          onpointerdown: (e) => (e.currentTarget.pressed = e.timeStamp),
          onkeydown: (e) => {
            if (e.key !== " " && e.key !== "Enter") return;
            if (e.repeat) held(e, q, answer);
            else e.currentTarget.pressed = e.timeStamp;
          },
          onclick: (e) => {
            const at = e.currentTarget.pressed;
            delete e.currentTarget.pressed;
            choose(session, q, answer, at);
          },
        },
        h("b", null, title),
        h("span", null, means),
        h("kbd", null, `Alt ${key}`),
      ),
    );
    fill(below, buttons);
  }

  /** After No there is a line for what to do instead. Nothing is sent before Enter, with or without words. */
  function instead(session, q, below) {
    const input = h("input", {
      type: "text",
      id: "instead",
      maxlength: 4000,
      autocomplete: "off",
      spellcheck: "false",
      writingsuggestions: "false",
      placeholder: "Nothing, just no",
    });
    const form = h(
      "form",
      {
        class: "instead",
        onsubmit: (e) => {
          e.preventDefault();
          send(session, q, "no", input.value.trim(), form.pressed);
          delete form.pressed;
        },
        onpointerdown: (e) => {
          if (e.target.closest("button")) form.pressed = e.timeStamp;
        },
        onkeydown: (e) => {
          if (e.key === "Enter" || (e.key === " " && e.target !== input)) {
            if (e.repeat) held(e, q, "no");
            else form.pressed = e.timeStamp;
          }
          if (e.key !== "Escape") return;
          e.preventDefault();
          e.stopPropagation();
          choices(below, session, q);
          below.querySelector("[data-answer=no]")?.focus();
        },
      },
      h("label", { for: "instead" }, "No. What should it do instead?"),
      h("div", null, input, h("button", { class: "push main", type: "submit" }, "Say no")),
      h("p", { class: "fine" }, "Enter says no, with these words or without any. Esc goes back."),
    );
    fill(below, form);
    input.focus();
  }

  // ---- answering ---------------------------------------------------------------------------------------------------------

  const cardOf = () => app.talk.el.querySelector(".ask");
  // For diagnosis in the console. Keep neither the cards nor what somebody typed.
  const refusals = [];
  function refuse(q, answer, reason, words, bad = false) {
    refusals.push({ at: performance.now(), question: q.id, current: app.open?.question?.id ?? null, answer, reason });
    if (refusals.length > 32) refusals.shift();
    app.box.note(words, { bad });
    if (reason === "stale") app.refresh();
    return false;
  }

  function held(e, q, answer) {
    e.preventDefault();
    refuse(q, answer, "repeat", "Release the key and press it again to answer.");
  }

  function ready(session, q, answer, at = performance.now()) {
    if (session !== app.open || session.question?.id !== q.id || cardOf()?.question !== q ||
        seen.id !== q.id || !session.head.here || app.lost)
      return refuse(q, answer, "stale", "This question is out of date. Check what is open now.");
    if (session.answering === q.id)
      return refuse(q, answer, "sending", "An answer to this question is already being sent.");
    if (document.hidden || at - seen.at < TOO_SOON)
      return refuse(q, answer, "early", "The question had only just appeared, so that did not count. Answer once more.");
    return true;
  }

  function choose(session, q, answer, at) {
    if (answer === "no" && mine(q)) {
      if (ready(session, q, answer, at)) instead(session, q, cardOf().querySelector(".answers"));
    } else send(session, q, answer, "", at);
  }

  async function send(session, q, answer, instead_, at) {
    if (!ready(session, q, answer, at)) return;
    session.answering = q.id;
    // Native disabled buttons swallow clicks before we can explain them.
    const card = cardOf();
    const controls = card.querySelectorAll(".answers button");
    const input = card.querySelector(".instead input");
    if (input) input.readOnly = true;
    for (const c of controls) c.setAttribute("aria-disabled", "true");
    app.box.focus();
    try {
      await app.link.post("/api/answer", { question: q.id, answer, instead: instead_ });
      app.answered(session, q.id);
    } catch (trouble) {
      const gone = trouble.status === 409;
      if (gone) app.answered(session, q.id);
      refuse(q, answer, gone ? "stale" : "failed", trouble.message, !gone);
    } finally {
      if (input) input.readOnly = false;
      for (const c of controls) c.removeAttribute("aria-disabled");
      if (session.answering === q.id) session.answering = null;
    }
  }

  /** Alt with a letter. True if it was a key of the question that is open. */
  function key(e) {
    if (!e.altKey || e.ctrlKey || e.metaKey) return false;
    const card = cardOf();
    const session = card?.session ?? app.open;
    const q = card?.question ?? session?.question;
    if (!q) return false;
    const letter = e.key.toUpperCase();
    const found = answers(q).find(([, k]) => k === letter);
    if (!found) {
      if (letter !== "Y" || !q.needs) return false;
      refuse(q, "once", "fence", "This one wants out of the fence, so it has a key of its own: Alt O.");
      return true;
    }
    if (e.repeat) held(e, q, found[0]);
    else if (card?.querySelector(".instead")) {
      if (ready(session, q, found[0], e.timeStamp))
        refuse(q, found[0], "instead", "Press Enter to say no, or Esc to return to the other answers.");
    } else choose(session, q, found[0], e.timeStamp);
    return true;
  }

  // A background draw is not a chance to read the question. Restart the guard on return,
  // using the id of the card on screen even if the news has already moved on.
  function guard() {
    const below = cardOf()?.querySelector(".answers");
    if (!below) return;
    clearTimeout(seen.timer);
    seen.at = performance.now();
    below.classList.add("early");
    seen.timer = setTimeout(() => below.classList.remove("early"), TOO_SOON);
  }
  document.addEventListener("visibilitychange", guard);

  function appeared(session) {
    const q = session.question;
    if (!q) return;
    seen.id = q.id;
    guard();
    const keys = answers(q).map(([, k, title]) => `Alt ${k}: ${title}`);
    app.announce(`Harewire asks: ${title(q)} ${session.head.here ? keys.join(", ") : ""}`);
  }

  /** The question in one line, for the ear and for the name of the window. */
  function title(q) {
    if (!mine(q)) return `use the changed tools of ${oneLine(q.plugin)}?`;
    const text = h("p", null, heading(q)).textContent;
    return q.command ? `Run the command ${clip(oneLine(q.command), 200)}?` : text;
  }

  return { draw, key, appeared, title, refusals };
};
