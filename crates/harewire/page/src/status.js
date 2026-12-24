// The line under everything. It says in words what the picture shows, and only facts from the program.

const STATUS = (app) => {
  const busy = (session) => session?.head.state === "working" || session?.head.state === "waiting";
  const waiting = (session) => session?.head.state === "waiting" || !!session?.question;
  /** With no session open the line is about the one that needs somebody most. */
  const about = () => {
    if (app.open) return app.open;
    const all = [...app.sessions.values()];
    return all.find(waiting) ?? all.find(busy) ?? null;
  };

  // ---- the budget ----------------------------------------------------------------------------------------------------

  const LIMITS = [
    ["steps", "Steps", number],
    ["seconds", "Time", seconds],
    ["tokens", "Tokens", short],
    ["usd", "Money", money],
  ];

  /** What the last request has used. The program says it now and then, and the events and the clock know the rest. */
  function used(session) {
    if (!session) return { steps: 0, seconds: 0, tokens: 0, usd: 0 };
    const said = session.head.limits_used ?? {};
    const own = session.story?.spent;
    const most = (a, b) => (typeof a === "number" || typeof b === "number" ? Math.max(a ?? 0, b ?? 0) : null);
    const now = { ...said, seconds: said.seconds ?? 0 };
    if (own) {
      now.steps = most(said.steps, own.steps);
      now.tokens = most(said.tokens, own.tokens);
      now.usd = own.unpriced && typeof said.usd !== "number" ? null : most(said.usd, own.usd);
    }
    if (session.head.state === "working") now.seconds += (Date.now() - session.headAt) / 1000;
    return now;
  }

  /** The share of the tightest limit that is left, and which one that is. */
  function left(session) {
    const budget = app.state?.budget ?? {};
    const now = used(session);
    let [share, tight] = [1, null];
    for (const [name] of LIMITS) {
      if (typeof budget[name] !== "number" || typeof now[name] !== "number") continue;
      const rest = budget[name] > 0 ? Math.max(0, 1 - now[name] / budget[name]) : 0;
      if (rest < share) [share, tight] = [rest, name];
    }
    if (session?.head.state === "budget") share = 0;
    return { share, tight, now, budget };
  }

  /** What the picture gets. Tries side by side do not exist here, so there are none. */
  function facts(session = about()) {
    const state = session?.head.state;
    return {
      tries: [],
      budgetLeft: Math.round(left(session).share * 100) / 100,
      answering: state === "working" && !app.lost,
      waiting: waiting(session) && !app.lost,
      checks:
        session && !busy(session) && ["passed", "failed"].includes(session.head.checked)
          ? session.head.checked
          : "none",
    };
  }

  // ---- the line --------------------------------------------------------------------------------------------------------

  let pointed = null;
  function point(part) {
    if (part === pointed) return;
    pointed = part;
    app.scene.point(part);
  }

  const line = h("ul", {
    onmousemove: (e) => {
      const part = e.target.closest("[data-part]")?.dataset.part;
      point(SHOWN.has(part) ? part : null);
    },
    onmouseleave: () => point(null),
  });
  const SHOWN = new Set(["answering", "budget", "waiting", "checks"]);
  const el = h("footer", { class: "strip", "aria-label": "What is going on" }, line);

  function parts(session) {
    const f = facts(session);
    const state = session?.head.state;
    const percent = Math.floor(f.budgetLeft * 100 + 1e-6);
    const see = (then) => () => {
      if (!app.open && session) app.go(session);
      requestAnimationFrame(then);
    };
    const all = [];
    if (app.status !== "open") {
      const words = {
        again: "Connecting again",
        entering: "Connecting",
        ended: "Harewire has ended",
        refused: "Not let in",
      }[app.status];
      all.push({ part: "link", tone: "failed", words, act: app.box.focus });
    }
    if (app.lost) return all; // nobody is there who could say more
    const doing = f.answering
      ? "Working"
      : state === "waiting"
        ? "Paused"
        : state === "cutoff"
          ? "Cut off"
          : "Nothing is running";
    all.push({ part: "answering", tone: f.answering ? "on" : "off", words: doing, act: see(app.talk.toEnd) });
    const budget =
      f.budgetLeft <= 0
        ? "Budget used up"
        : percent >= 100
          ? "Budget full"
          : `Budget ${Math.max(1, percent)} % left`;
    all.push({ part: "budget", tone: "", words: budget, act: toggle, share: f.budgetLeft });
    all.push({
      part: "waiting",
      tone: f.waiting ? "on" : "off",
      words: f.waiting ? "A question waits for you" : "No question",
      act: see(toQuestion),
    });
    const checks = { none: "Not checked", passed: "Checks passed", failed: "Check failed" }[f.checks];
    all.push({
      part: "checks",
      tone: f.checks === "none" ? "" : f.checks,
      words: checks,
      act: see(() => app.talk.show(".checked")),
    });
    if (app.open) {
      const others = [...app.sessions.values()].filter((s) => s !== app.open && (busy(s) || waiting(s)));
      const asks = others.find(waiting);
      const words = asks
        ? "Another session waits for you"
        : others.length === 1
          ? "Another session is working"
          : `${others.length} other sessions are working`;
      const target = asks ?? others[0];
      if (target)
        all.push({ part: "other", tone: asks ? "on" : "", words, id: target.id, act: () => app.go(target) });
    }
    return all;
  }

  function toQuestion() {
    const card = app.talk.el.querySelector(".ask");
    if (!card) return;
    app.talk.whole(card);
    card.focus({ preventScroll: true });
  }

  let sign = "";
  function draw() {
    const session = about();
    const all = parts(session);
    const now = JSON.stringify([app.open?.id, session?.id, all]);
    if (!card.hidden) drawCard();
    if (now === sign) return;
    sign = now;
    const had = line.contains(document.activeElement) ? document.activeElement.dataset.part : null;
    fill(
      line,
      all.map(({ part, tone, words, act, share }) =>
        h(
          "li",
          { class: tone || null },
          h(
            "button",
            {
              type: "button",
              "data-part": part,
              onfocus: () => point(SHOWN.has(part) ? part : null),
              onblur: () => point(null),
              onclick: act,
            },
            part === "budget"
              ? h(
                  "span",
                  { class: "gauge", "aria-hidden": "true" },
                  h("i", { style: { width: `${share * 100}%` } }),
                )
              : h("span", { class: "lampling", "aria-hidden": "true" }),
            words,
          ),
        ),
      ),
    );
    if (had) line.querySelector(`[data-part="${had}"]`)?.focus({ preventScroll: true });
  }

  // ---- all four limits ---------------------------------------------------------------------------------------------------

  const card = h("div", { class: "budget-card", role: "status", hidden: true });

  function drawCard() {
    const { tight, now, budget } = left(about());
    const rows = LIMITS.map(([name, title, words]) => {
      const max = budget[name];
      const has = typeof max === "number";
      const is = typeof now[name] === "number" ? now[name] : null;
      const share = has && is !== null && max > 0 ? Math.min(100, (is / max) * 100) : 0;
      return [
        h("dt", null, title),
        h(
          "dd",
          { class: `meter${name === tight ? " tight" : ""}`, "aria-hidden": "true" },
          h("i", { style: { width: `${share}%` } }),
        ),
        h("dd", null, `${words(is)}${has ? ` of ${words(max)}` : ", no limit"}`),
      ];
    });
    fill(
      card,
      h("h2", null, "Budget for one request"),
      h("dl", null, rows),
      h("p", null, "Whichever is used up first stops the work. The next message starts with a new budget."),
    );
  }

  function toggle() {
    card.hidden = !card.hidden;
    if (!card.hidden) drawCard();
  }

  document.addEventListener("pointerdown", (e) => {
    if (!card.hidden && !card.contains(e.target) && !e.target.closest?.("[data-part=budget]"))
      card.hidden = true;
  });

  return {
    el,
    card,
    draw,
    facts,
    /** Closes the card. True if there was one. */
    close() {
      const was = !card.hidden;
      card.hidden = true;
      return was;
    },
  };
};
