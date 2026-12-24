// The app: what the program said, which session is open, and who draws what. The program knows everything, and the page
// can be loaded anew at any time: it then gets it all again.

const APP = (() => {
  const app = {
    state: null, // State, from the first line of the news
    sessions: new Map(), // id → session, see below
    open: null,
    status: "entering", // of the line to the program, see link.js
    /** The program is not there any more, so what it said about work that goes on is worth nothing. */
    get lost() {
      return app.status === "ended" || app.status === "refused";
    },
    /** How a session goes, as one of STATES. */
    stateOf({ head }) {
      const goesOn = head.state === "working" || head.state === "waiting";
      return app.lost && goesOn ? "unknown" : stateOf(head);
    },
  };

  /**
   * One session as the page knows it.
   *   head       from the program, headAt: when it came
   *   story      its events as items, null until somebody opens it
   *   live, thinking   text that is still coming
   *   question   the whole Question, once it is known
   *   troubles   what went wrong and is in no log
   *   draft, picks, later   words and choices that were not sent yet
   */
  function sessionOf(id) {
    let session = app.sessions.get(id);
    if (!session) {
      const head = {
        id,
        number: null,
        title: "",
        state: "working",
        checked: "no",
        ts: Date.now(),
        usd: null,
        requests: 1,
        model: null,
        effort: null,
        here: true,
        question: null,
        limits_used: {},
      };
      session = {
        id,
        head,
        headAt: Date.now(),
        story: null,
        live: LIVE.create(),
        thinking: LIVE.create(),
        question: null,
        troubles: [],
        draft: "",
        picks: null,
        later: null,
      };
      app.sessions.set(id, session);
    }
    return session;
  }

  // ---- what the program says --------------------------------------------------------------------------------------------

  const answered = new Set(); // questions that are over, in case the session itself is older than the news

  function takeHead(head, greeting = false) {
    const known = app.sessions.get(head.id);
    if (!greeting && head.question && answered.has(head.question)) return;
    const was = known?.head.state;
    const session = sessionOf(head.id);
    Object.assign(session, { head, headAt: Date.now() });
    if (head.state !== "waiting" || head.question !== session.question?.id)
      session.question = null;
    const busy = (state) => state === "working" || state === "waiting";
    if (!busy(head.state)) session.stopping = false;
    if (known && busy(was) && !busy(head.state)) over(session);
    // A question may have come before this page did.
    const unknown = head.question && !session.question && !answered.has(head.question);
    if (!greeting && session === app.open && session.story && unknown) load(session);
  }

  function over(session) {
    const words = STATES[stateOf(session.head)].words;
    app.announce(session === app.open ? `${words}.` : `${oneLine(session.head.title)}: ${words}.`);
    LIVE.clear(session.live);
    LIVE.clear(session.thinking);
    app.box.ended(session);
    if (session === app.open && side === "files") changes.load();
  }

  const ENDS_WORDS = new Set(["said", "step", "run.started", "run.finished", "message"]);

  const NEWS = {
    hello({ state }) {
      app.state = state;
      const now = new Set(state.sessions.map((s) => s.id));
      for (const [id, session] of app.sessions) {
        // Only the numbers of the events make sure that nothing is missed, so everything but the open session is read anew.
        // A matching waiting head confirms the card already on screen, even before the new GET finishes.
        Object.assign(session, { live: LIVE.create(), thinking: LIVE.create(), loading: null });
        if (session !== app.open || !now.has(id)) session.question = null;
        if (session !== app.open) session.story = null;
        if (!now.has(id) && session !== app.open) app.sessions.delete(id);
      }
      for (const head of state.sessions) takeHead(head, true);
      if (app.open) load(app.open);
      if (side === "files") changes.load();
      app.models.refresh();
    },
    event({ session: id, event }) {
      const session = sessionOf(id);
      if (session === app.open && side === "files" && ["files.changed", "undo.finished"].includes(event.kind))
        changes.load();
      const fresh = session.story ? TELL.add(session.story, [event]) : true;
      if (!ENDS_WORDS.has(event.kind)) return;
      for (const live of [session.live, session.thinking]) {
        if (event.seq > live.after) (fresh ? LIVE.clear : LIVE.catchUp)(live, event.seq);
      }
    },
    live(news) {
      const session = sessionOf(news.session);
      if (typeof news.text === "string") LIVE.hear(session.live, news.text, news.at, news.after);
      if (typeof news.thinking === "string") LIVE.hear(session.thinking, news.thinking, news.at, news.after);
      if (news.retry !== undefined) {
        for (const live of [session.live, session.thinking])
          if (!(news.after < live.after)) LIVE.clear(live, news.after);
      }
    },
    question({ question }) {
      if (answered.has(question.id)) return;
      const session = sessionOf(question.session);
      session.question = question;
      session.head = { ...session.head, state: "waiting", question: question.id };
      if (session !== app.open)
        app.announce(`Another session asks: ${oneLine(session.head.title)}. ${app.question.title(question)}`);
    },
    answered({ session: id, question }) {
      app.answered(sessionOf(id), question);
    },
    head: ({ head }) => takeHead(head),
    models({ models, models_note }) {
      Object.assign(app.state, { models, models_note });
      app.models.refresh();
    },
    trouble({ session: id, text }) {
      const session = id && app.sessions.get(id);
      if (session) session.troubles.push(text);
      if (!session || session !== app.open) app.box.note(text, { bad: true });
      app.announce(oneLine(text));
    },
  };

  function news(message) {
    if (!Object.hasOwn(NEWS, message.type)) return;
    if (message.type !== "hello" && !app.state) return;
    NEWS[message.type](message);
    if (message.type === "live") live();
    else refresh();
  }

  app.answered = (session, question) => {
    answered.add(question);
    if (answered.size > 512) answered.delete(answered.values().next().value);
    // Also retire a waiting head whose question is still in flight, even after its id ages out.
    if (session.question?.id !== question && session.head.question !== question) return;
    session.question = null;
    session.head = {
      ...session.head,
      question: null,
      state: session.head.state === "waiting" ? "working" : session.head.state,
    };
    session.headAt = Date.now();
    refresh();
  };

  // ---- opening a session --------------------------------------------------------------------------------------------------

  /** Gets a session from the program. Events that arrive in the meantime find a story to go to. */
  async function load(session) {
    session.story ??= TELL.create();
    const mine = (session.loading = Symbol("load"));
    try {
      const answer = await app.link.get(`/api/session?id=${encodeURIComponent(session.id)}`);
      if (session.loading !== mine) return;
      TELL.add(session.story, answer.events);
      LIVE.join(session.live, answer.live?.text ?? "", answer.live?.after);
      LIVE.join(session.thinking, answer.live?.thinking ?? "", answer.live?.after);
      // News can move on while the snapshot is travelling.
      const q = answer.question;
      if (q && session.head.question === q.id && !answered.has(q.id)) session.question = q;
      session.broken = "";
    } catch (trouble) {
      if (session.loading !== mine) return;
      session.broken = trouble.message;
      if (trouble.status === 404) app.sessions.delete(session.id);
    }
    session.loading = null;
    session.ready = true;
    refresh();
  }

  app.go = (session) => {
    if (session === app.open) return drawer(false);
    app.open = session;
    document.documentElement.dataset.view = session ? "talk" : "home";
    if (session && !session.story) {
      session.ready = false;
      load(session);
    }
    forget();
    app.box.turn();
    drawer(false);
    if (side === "files") {
      if (session) changes.load();
      else panel(null);
    }
    refresh();
    app.box.focus();
  };

  /** Long talks are large. The last few stay in memory, all others are asked for again when somebody opens them. */
  const recent = [];
  function forget() {
    const MANY = 5;
    if (!app.open) return;
    if (recent.includes(app.open)) recent.splice(recent.indexOf(app.open), 1);
    recent.push(app.open);
    while (recent.length > MANY) recent.shift().story = null;
  }

  /** The program has taken a message. */
  app.sent = (id, words) => {
    const session = sessionOf(id);
    session.troubles = [];
    session.head.title ||= clip(words, 200);
    app.list.draw();
    if (app.open === session) app.talk.toEnd();
    return session;
  };

  app.resume = async (session) => {
    const { model, effort } = session.picks ?? {};
    try {
      await app.link.post("/api/resume", {
        session: session.id,
        model: model ?? null,
        effort: effort ?? null,
      });
      session.troubles = [];
      if (app.open !== session) return;
      app.box.note("");
      app.talk.toEnd();
    } catch (trouble) {
      app.box.note(trouble.message, { bad: true });
    }
  };

  app.stop = async (session) => {
    if (session.stopping) return;
    session.stopping = true;
    app.box.draw();
    try {
      await app.link.post("/api/stop", { session: session.id });
    } catch (trouble) {
      session.stopping = false;
      app.box.note(trouble.message, { bad: true });
    }
    app.box.draw();
  };

  // ---- drawing ----------------------------------------------------------------------------------------------------------------

  const el = {};
  const keep = (name, node) => (el[name] = node);

  /** Says something to those who listen instead of looking. */
  app.announce = (text) => {
    el.heard.textContent = "";
    setTimeout(() => (el.heard.textContent = text), 40);
  };

  const refresh = once(function all() {
    if (HOLD.wait("all", all)) return;
    if (!app.state) return;
    app.list.draw();
    app.talk.draw();
    app.box.draw();
    app.strip.draw();
    app.scene.set(app.strip.facts());
    drawTop();
    drawHello();
    if (side === "files") changes.draw();
  });
  app.refresh = refresh;

  /** A word more. Nothing but the end of the talk changes by that. */
  const live = once(function words() {
    if (!HOLD.wait("live", words)) app.talk.draw();
  });

  function drawTop() {
    const session = app.open;
    const state = session && app.stateOf(session);
    fill(el.how, session && [mark(state), h("span", null, STATES[state].words)]);
    const n = session?.story ? TELL.changed(session.story) : 0;
    el.files.hidden = !session || (!n && side !== "files");
    fill(el.files, icon("files"), h("span", null, "Changed files"), h("span", { class: "n" }, n || ""));
    el.files.setAttribute("aria-label", `Changed files, ${n}`);
    el.wait.hidden = !session || !!session.ready;
    el.broken.hidden = !session?.broken;
    if (session?.broken)
      fill(
        el.broken,
        h("p", null, session.broken),
        h("button", { class: "push", type: "button", onclick: () => load(session) }, "Try again"),
      );
    const asks =
      !app.lost && [...app.sessions.values()].some((s) => s.head.state === "waiting" || s.question);
    const title = session ? clip(oneLine(session.head.title), 80) : "";
    document.title = [asks && "A question waits.", title && `${title} ·`, "Harewire"]
      .filter(Boolean)
      .join(" ");
  }

  const IDEAS = [
    "What is in this folder? Tell me in a few sentences.",
    "Look for mistakes in the texts here and list them. Change nothing.",
    "Which files here have not been touched for a year? Only tell me.",
  ];

  function promises() {
    const { steps, seconds: time, tokens, usd } = app.state.budget;
    const limits = [
      steps && many(steps, "step"),
      time && seconds(time).replace(/ min$/, time === 60 ? " minute" : " minutes"),
      tokens && `${short(tokens)} tokens`,
      usd && money(usd),
    ].filter(Boolean);
    const list = limits.length > 1 ? `${limits.slice(0, -1).join(", ")} or ${limits.at(-1)}` : limits[0];
    return [
      "It asks before it changes a file or runs a command, unless you allowed that before.",
      list
        ? `It stops by itself: after ${list}.`
        : "It has no budget, so it stops only when it is done or when you stop it.",
      "It can take back what it changed in this folder.",
    ];
  }

  let greeted = "";
  function drawHello() {
    el.hello.hidden = el.ideas.hidden = !!app.open;
    const first = app.sessions.size === 0;
    const sign = JSON.stringify([app.state.folder, app.state.budget, first]);
    if (sign === greeted) return;
    greeted = sign;
    fill(
      el.hello,
      h("h2", null, "What should get done?"),
      h(
        "p",
        null,
        "In the folder ",
        h("code", null, oneLine(app.state.folder)),
        ". Say it in your own words.",
      ),
      first &&
        h(
          "ul",
          { class: "promise" },
          promises().map((t) => h("li", null, mark("passed"), h("span", null, t))),
        ),
    );
    fill(
      el.ideas,
      h("p", null, "For example"),
      h(
        "ul",
        null,
        IDEAS.map((text) =>
          h("li", null, h("button", { type: "button", onclick: () => app.box.put(text) }, text)),
        ),
      ),
    );
  }

  // ---- what opens beside the talk -----------------------------------------------------------------------------------------------

  let side = null; // "files", "look" or null

  function panel(name, stay = false) {
    const from = side;
    const next = name === side && !stay ? null : name;
    app.talk.reflow(() => {
      side = next;
      el.panel.hidden = !side;
      el.files.setAttribute("aria-expanded", String(side === "files"));
      el.look.setAttribute("aria-expanded", String(side === "look"));
      if (!side) return;
      const part = side === "files" ? changes : look;
      el.panel.className = `panel ${side}`;
      el.panel.setAttribute("aria-label", part.title);
      fill(
        el.panel,
        h(
          "header",
          null,
          h("h2", null, part.title),
          h(
            "button",
            { class: "x", type: "button", "aria-label": "Close", onclick: () => panel(null) },
            icon("close"),
          ),
        ),
        part.el,
      );
      part.load();
    });
    if (side) el.panel.querySelector("button").focus();
    else if (from) (from === "files" && !el.files.hidden ? el.files : el.look).focus();
  }
  app.panel = panel;

  function drawer(on) {
    app.list.el.classList.toggle("open", on);
    el.menu.setAttribute("aria-expanded", String(on));
    if (on) app.list.find.focus();
  }

  // ---- the frame -------------------------------------------------------------------------------------------------------------------

  app.link = LINK({
    news,
    change(status, why) {
      app.status = status;
      app.box.linked(status, why);
      refresh();
    },
  });
  app.models = MODELS(app);
  app.question = QUESTION(app);
  app.talk = TALK(app);
  app.box = BOX(app);
  app.list = SESSIONS(app);
  app.strip = STATUS(app);
  const changes = CHANGES(app);

  const tool = (name, props, ...kids) =>
    keep(name, h("button", { type: "button", "aria-expanded": "false", ...props }, ...kids));
  document.getElementById("app").append(
    app.list.el,
    h(
      "main",
      { class: "main" },
      h(
        "div",
        { class: "sheet" },
        h("header", { class: "top" }, keep("how", h("span", { class: "how" }))),
        app.talk.el,
        keep("wait", h("p", { class: "fine loading", hidden: true }, "One moment …")),
        keep("broken", h("div", { class: "broken", role: "alert", hidden: true })),
        keep("hello", h("div", { class: "hello" })),
        app.box.el,
        keep("ideas", h("div", { class: "ideas" })),
      ),
      h(
        "div",
        { class: "tools" },
        tool(
          "menu",
          {
            class: "tool only-small",
            "aria-controls": "sessions",
            onclick: () => drawer(!app.list.el.classList.contains("open")),
          },
          icon("menu"),
          "Sessions",
        ),
        tool("files", { class: "tool words", hidden: true, onclick: () => panel("files") }),
        tool(
          "look",
          { class: "tool words", "aria-label": "Look", onclick: () => panel("look") },
          icon("look"),
          h("span", null, "Look"),
        ),
      ),
      keep("panel", h("aside", { class: "panel", hidden: true })),
      app.strip.card,
    ),
    app.strip.el,
    keep("heard", h("div", { class: "heard", role: "status", "aria-live": "polite" })),
  );

  app.scene = STAGE(document.getElementById("scene"), {
    onchange(info) {
      if (!!info.why !== (document.documentElement.dataset.scene === "calm")) look.tone();
      if (side === "look" && !el.panel.contains(document.activeElement) && !HOLD.wait("look", look.draw))
        look.draw();
    },
  });
  const look = LOOK(app);

  // ---- keys ---------------------------------------------------------------------------------------------------------------------------

  document.addEventListener("keydown", (e) => {
    const typing = e.target.matches?.("input, textarea, select");
    const handled = () => e.preventDefault();
    if (app.question.key(e) || app.list.key(e)) return handled();
    if (e.ctrlKey && !e.altKey && e.key.toLowerCase() === "k") {
      if (matchMedia("(max-width: 859px)").matches) drawer(true);
      app.list.find.focus();
      app.list.find.select();
      return handled();
    }
    if (e.key === "/" && !typing && !e.ctrlKey && !e.altKey && !e.metaKey) {
      app.box.focus();
      return handled();
    }
    if (e.key === "Escape" && !e.defaultPrevented && !e.isComposing) escape(e);
  });

  /** Closes what is open, the topmost first. With nothing open it stops the work. */
  function escape(e) {
    const { find } = app.list;
    if (app.models.isOpen) return app.models.close(true);
    if (app.strip.close()) return;
    if (side) return panel(null);
    if (app.list.el.classList.contains("open")) {
      drawer(false);
      el.menu.focus();
    } else if (e.target === find) {
      if (find.value) {
        find.value = "";
        app.list.draw();
      } else {
        app.box.focus();
      }
    } else if (
      app.open?.head.here &&
      (app.open.head.state === "working" || app.open.head.state === "waiting")
    ) {
      app.stop(app.open);
    }
  }

  document.addEventListener("pointerdown", (e) => {
    const list = app.list.el;
    if (list.classList.contains("open") && !list.contains(e.target) && !el.menu.contains(e.target))
      drawer(false);
  });

  // Clocks: how long it thinks, how long a question waits, what is left of the time.
  setInterval(() => {
    if (document.hidden || !app.state) return;
    app.talk.tick();
    if ([...app.sessions.values()].some((s) => s.head.state === "working")) {
      app.strip.draw();
      app.scene.set(app.strip.facts());
    }
  }, 1000);
  document.addEventListener("visibilitychange", () => !document.hidden && refresh());

  look.tone();
  app.link.start();
  app.box.draw();
  app.box.focus();
  return app;
})();
