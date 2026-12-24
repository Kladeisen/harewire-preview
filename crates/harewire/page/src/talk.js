// The talk: the items of a story as elements, and at its end what is going on right now. Only what changed is drawn
// anew, and of a very long session only the end is there until somebody asks for more.

/** Arguments of a call with their names. Lines after the first are marked, so none can pass for another argument. */
function marked(name, text) {
  const n = linesOf(text).length;
  return h(
    "div",
    { class: "arg" },
    h("b", null, `${oneLine(name)}:`),
    n > 1 && h("span", { class: "fine" }, ` ${many(n, "line")}`),
    " ",
    h("pre", { tabindex: n > 1 ? 0 : null, "aria-label": `The text of ${oneLine(name)}` }, barred(text)),
  );
}

const textOf = (value) => (typeof value === "string" ? value : (JSON.stringify(value) ?? ""));

/** What a call that is not in the plain fence was allowed besides the folder. */
const FENCE_WORDS = {
  internet: "in the fence, with the internet",
  "this-pc": "in the fence, with this PC's servers",
  everything: "OUTSIDE the fence",
};

const TALK = (app) => {
  const AT_ONCE = 300; // items that are there from the start, and how many more come with each click
  const MOST = 900; // while somebody follows the end, older ones are let go

  // ---- a call in words ---------------------------------------------------------------------------------------------

  // While it runs, when it is done, and when it was not allowed.
  const VERBS = {
    "file.read": ["Reads", "Read", "Wanted to read"],
    "file.list": ["Looks into", "Looked into", "Wanted to look into"],
    "file.search": ["Looks for", "Looked for", "Wanted to look for"],
    "file.edit": ["Changes", "Changed", "Wanted to change"],
    "file.write": ["Writes", "Wrote", "Wanted to write"],
    shell: ["Runs", "Ran", "Wanted to run"],
  };
  const ABOUT = ["command", "path", "pattern", "query", "url", "name", "script"];

  function about({ tool, args }) {
    if (tool === "file.search" && args.path) return `${textOf(args.pattern)} in ${textOf(args.path)}`;
    const key = ABOUT.find((k) => typeof args[k] === "string" && args[k]);
    if (key) return args[key];
    if (tool === "file.list") return "the folder";
    return Object.keys(args).length ? JSON.stringify(args) : "";
  }

  const lastLine = (text) => linesOf(text).findLast((l) => l.trim()) ?? "";

  /** How much of a file was read. Only the tool knows, because its answer has notes of its own under the lines. */
  function readOf({ from, to, of }) {
    if (from === 1 && to === of) return many(of, "line");
    if (from === to) return `line ${to} of ${number(of)}`;
    if (from < to) return `lines ${from} to ${to} of ${number(of)}`;
    return `${many(of, "line")}, read only in part`;
  }

  function gist(text) {
    const all = linesOf(text).filter((l) => l.trim());
    if (!all.length) return "";
    return all.length === 1 ? clip(oneLine(all[0].trim()), 90) : many(all.length, "line");
  }

  const ANSWERS = {
    once: "you said yes, once",
    run: "you said yes, for this session",
    project: "you said yes, for this project",
  };
  const REFUSED = { person: "you said no", nobody: "not allowed, and nobody was there to ask" };

  function outcome(item) {
    if (item.state === "running") return [];
    if (item.state === "unknown") return [h("span", { class: "warm" }, "nobody knows whether it happened")];
    if (item.state === "denied") {
      const why =
        REFUSED[item.by] ?? `refused: ${clip(oneLine(item.output.replace(/^(denied|refused): /, "")), 110)}`;
      return [h("span", { class: "warm" }, ticked(why))];
    }
    if (item.state === "error")
      return [h("span", { class: "bad" }, `it failed: ${clip(oneLine(lastLine(item.output)), 110)}`)];
    if (item.files.length)
      return item.files.length === 1 ? DIFF.sizes(item.files[0]) : [many(item.files.length, "changed file")];
    return [item.tool === "file.read" && item.saw ? readOf(item.saw) : gist(item.output)];
  }

  // ---- what is behind a click --------------------------------------------------------------------------------------

  const cutNote = (item) =>
    item.cut &&
    h("p", { class: "missing" }, "This is very long, so its middle is left out here. The log has all of it.");

  function output(text, label) {
    if (!text.trim()) return h("p", null, "It said nothing.");
    return h("pre", { tabindex: 0, "aria-label": label }, shown(text));
  }

  function insideTool(item) {
    const what = about(item);
    const files = item.files.length > 0;
    // A change that is shown line by line says all that its arguments say.
    const rest = files && item.tool.startsWith("file.") ? [] : Object.entries(item.args);
    const plain = rest.length < 2 && !textOf(rest[0]?.[1]).includes("\n") && what.length <= 140;
    return [
      item.needs &&
        h(
          "p",
          { class: "warm" },
          `It ran ${FENCE_WORDS[item.needs] ?? "in the fence, with something unknown"}.`,
        ),
      item.instead && h("p", null, "You wrote: ", h("q", null, calm(item.instead))),
      !plain && rest.map(([name, value]) => marked(name, textOf(value))),
      item.files.map((f) => DIFF.draw(f)),
      item.state === "running"
        ? h("p", null, "Not there yet.")
        : !(files && item.state === "done" && item.tool.startsWith("file.")) &&
          output(item.output, "What it said"),
      cutNote(item),
    ];
  }

  /** One quiet line that opens. What is inside is made when somebody looks. */
  function act(cls, summary, inside) {
    const box = h("div", { class: "inside" });
    const details = h(
      "details",
      { ontoggle: () => details.open && !box.firstChild && fill(box, inside()) },
      h("summary", null, summary),
      box,
    );
    return h("div", { class: `act${cls}` }, details);
  }

  // ---- every kind of item ------------------------------------------------------------------------------------------

  const DRAW = {
    you: (i) =>
      h(
        "div",
        { class: "you" },
        h("small", null, h("span", { class: "who" }, `You, ${whenOf(i.ts)}`)),
        h("p", null, calm(i.text)),
      ),

    say(i) {
      const why =
        { length: "its output limit was reached", empty: "it was empty" }[i.broke] ?? "it was interrupted";
      return h(
        "div",
        { class: "say" },
        ANSWER.all(i.text),
        i.broke && h("p", { class: "missing" }, `This answer broke off: ${why}.`),
        cutNote(i),
      );
    },

    tool(i) {
      const now = i.state === "running";
      const verbs = VERBS[i.tool] ?? ["Uses", "Used", "Wanted to use"];
      const verb = verbs[now ? 0 : i.state === "denied" ? 2 : 1];
      const made = i.files.length === 1 && i.files[0].how === "new" && i.state === "done";
      const own = !VERBS[i.tool] && [h("b", null, h("code", null, oneLine(i.tool))), " "];
      const info = [...outcome(i)];
      if (ANSWERS[i.answer]) info.push(" · ", ANSWERS[i.answer]);
      const summary = [
        h("span", null, made ? "Made" : verb),
        own,
        h("b", null, h("code", null, clip(oneLine(about(i)), 140))),
        i.needs && h("em", { class: "warm" }, FENCE_WORDS[i.needs] ?? "with something unknown"),
        h("i", null, info),
      ];
      return act(now ? " runs-now" : "", summary, () => insideTool(i));
    },

    files: (i) =>
      act("", [h("span", null, "Changed"), h("b", null, many(i.files.length, "file"))], () =>
        i.files.map((f) => DIFF.draw(f)),
      ),

    check(i) {
      const words = {
        running: "Runs the check",
        passed: [mark("passed"), "Check passed"],
        failed: [mark("failed"), "Check failed"],
        unavailable: [mark("failed"), "The check could not run"],
        unknown: "Check without a known result",
      }[i.state];
      const said =
        i.state === "failed" || i.state === "unavailable" ? clip(oneLine(lastLine(i.output)), 110) : "";
      const inside = () => [
        i.state === "running" ? h("p", null, "Not there yet.") : output(i.output, "What the check said"),
        cutNote(i),
        i.files.map((f) => DIFF.draw(f)),
      ];
      return act(
        i.state === "running" ? " runs-now" : "",
        [
          h("span", { class: "checked" }, words),
          h("b", null, h("code", null, oneLine(i.name))),
          h("i", null, said),
        ],
        inside,
      );
    },

    back(i) {
      const words =
        i.from === "checks"
          ? "The check failed, so it goes back to work"
          : "Harewire told the model to go on";
      return act("", [h("span", null, words)], () => output(i.text, "What the model was told"));
    },

    note: (i) => h("div", { class: "note" }, h("p", null, ticked(clip(i.text, 2000)))),

    tools(i) {
      const plugin = h("code", null, oneLine(i.plugin));
      if (i.why)
        return h(
          "div",
          { class: "note warm-side" },
          h("p", null, "The tools of ", plugin, " cannot be used: ", ticked(clip(i.why, 2000))),
        );
      return h(
        "div",
        { class: "note" },
        h(
          "p",
          null,
          i.ok
            ? ["The changed tools of ", plugin, " are in use, as you agreed."]
            : ["The changed tools of ", plugin, " are left out."],
        ),
      );
    },

    "went-on": () => h("p", { class: "fine went-on" }, "It went on from here."),

    undone(i) {
      const names =
        i.files.length === 1
          ? h("code", null, oneLine(i.files[0]))
          : i.files.length
            ? many(i.files.length, "file")
            : "Everything";
      return h(
        "div",
        { class: "note" },
        h(
          "div",
          null,
          h(
            "p",
            null,
            "You took the changes back. ",
            names,
            i.files.length > 1 ? " are" : " is",
            " as before “",
            calm(clip(i.asked, 80)),
            "”.",
          ),
          h("p", null, "So it is not checked any more either."),
        ),
      );
    },

    end(i, { last, session }) {
      const usd = i.usd === undefined ? "" : money(i.usd);
      const sum = [many(i.steps, "step"), i.seconds !== null && seconds(i.seconds), usd]
        .filter(Boolean)
        .join(" · ");
      const reason = i.how === "stopped" ? "" : i.text;
      return h(
        "div",
        { class: "end-item" },
        h(
          "div",
          { class: "end" },
          mark(i.how),
          h("b", null, STATES[i.how].words),
          h("span", { class: "sum" }, `· ${sum}`),
          last &&
            i.files > 0 &&
            h(
              "button",
              { class: "quiet", type: "button", onclick: () => app.panel("files", true) },
              `See ${many(i.files, "changed file")}`,
            ),
        ),
        reason &&
          h(
            "div",
            { class: `note ${i.how === "budget" ? "" : "bad-side"}` },
            h("p", null, ticked(clip(reason, 3000))),
          ),
        i.overrun && h("p", { class: "fine" }, `Over budget: ${calm(i.overrun)}`),
        last && next(i, session),
      );
    },
  };

  /** What can be done after an end that was none. */
  function next(item, session) {
    if (!session.head.here || app.status !== "open") return null;
    if (item.how === "budget") {
      return h(
        "div",
        { class: "next" },
        h(
          "button",
          { class: "push", type: "button", onclick: () => app.box.put("Go on where you stopped.") },
          "Go on with a new budget",
        ),
      );
    }
    if (item.how === "stopped" || item.how === "broken" || item.how === "failed") return goOn(session);
    return null;
  }

  const goOn = (session) =>
    h(
      "div",
      { class: "next" },
      h(
        "button",
        { class: "push", type: "button", "data-keep": "go-on", onclick: () => app.resume(session) },
        "Go on",
      ),
    );

  // ---- the end of the talk, while something is going on --------------------------------------------------------------

  function tail(session) {
    const all = [];
    const { head } = session;
    const at = head.state === "working";
    const words = at ? LIVE.text(session.live) : "";
    if (at && !app.lost && !words && !session.story.items.some(running))
      all.push(["thinks", "", () => thinks(session)]);
    if (words) all.push(["live", "", liveWords]);
    for (const [i, text] of session.troubles.entries()) {
      all.push([
        `trouble-${i}`,
        text,
        () => h("div", { class: "note bad-side", role: "status" }, h("p", null, ticked(text))),
      ]);
    }
    if (session.question)
      all.push([
        `question-${session.question.id}`,
        `${head.here}${app.lost}`,
        () => app.question.draw(session),
      ]);
    if (head.state === "cutoff") {
      all.push([
        "cut",
        `${head.here}${app.status}`,
        () =>
          h(
            "div",
            { class: "note warm-side" },
            h(
              "div",
              null,
              h(
                "p",
                null,
                h("strong", null, "This session was cut off."),
                " Harewire ended while it worked.",
              ),
              h("p", null, "Nothing that ran is run again by itself."),
              head.here && app.status === "open" && goOn(session),
            ),
          ),
      ]);
    }
    return all;
  }
  const running = (item) => item.state === "running";

  /** Models can think for minutes. A clock tells that from a hang. */
  function thinks(session) {
    const time = h("i");
    const box = h("pre", { tabindex: 0, "aria-label": "Its thoughts" });
    const word = h("span");
    const line = h(
      "div",
      { class: "act runs-now" },
      h("details", null, h("summary", null, word, h("b"), time), h("div", { class: "inside" }, box)),
    );
    line.tick = () => {
      const since = Math.max(session.story.stepAt, session.story.events.at(-1)?.ts ?? 0);
      const text = LIVE.text(session.thinking);
      word.textContent = text ? "Thinks" : "Waits for the model";
      time.textContent = since ? seconds(Math.max(0, Math.round((Date.now() - since) / 1000))) : "";
      if (text !== box.had) fill(box, text ? shown(text) : "It does not say what it thinks.");
      box.had = text;
    };
    line.tick();
    return line;
  }

  function liveWords() {
    const el = h("div", { class: "say writes" });
    const flow = ANSWER.flow(el);
    el.tick = (session) => flow.set(LIVE.text(session.live), true);
    return el;
  }

  // ---- drawing -----------------------------------------------------------------------------------------------------

  const items = h("div", { class: "items" });
  const ends = h("div", { class: "items" });
  const earlier = h("button", { class: "push earlier", type: "button", onclick: showEarlier });
  const el = h(
    "div",
    { class: "talk", role: "region", "aria-label": "The talk", tabindex: 0, onscroll: scrolled },
    earlier,
    items,
    ends,
  );
  const newest = h(
    "div",
    { class: "newest", hidden: true },
    h("button", { class: "push", type: "button", onclick: toEnd }, icon("down", 16), "Newest"),
  );

  let session = null;
  let first = 0; // the first item that is there
  let nodes = new Map(); // key → { node, rev, last }
  let tails = new Map(); // key → { node, sign }
  let stick = true; // stay at the end when something new comes

  /** Drawn anew in its place. What was open stays open, and what had the focus keeps it. */
  function replace(old, now) {
    if (!old?.isConnected) return now;
    if (old.querySelector("details")?.open) now.querySelector("details")?.setAttribute("open", "");
    const active = document.activeElement;
    const place = old.contains(active) ? [...old.querySelectorAll(active.tagName)].indexOf(active) : -1;
    old.replaceWith(now);
    if (place >= 0) (now.querySelectorAll(active.tagName)[place] ?? el).focus({ preventScroll: true });
    return now;
  }

  function arrange(box, wanted) {
    let at = box.firstChild;
    for (const node of wanted) {
      if (node === at) at = at.nextSibling;
      else box.insertBefore(node, at);
    }
    while (at) {
      const gone = at;
      at = at.nextSibling;
      if (gone.contains(document.activeElement)) app.box.focus();
      gone.remove();
    }
  }

  function drawItems() {
    const all = session.story.items;
    if (stick && all.length - first > MOST) first = all.length - AT_ONCE;
    first = Math.max(0, Math.min(first, all.length - 1));
    const kept = new Map();
    for (let i = first; i < all.length; i++) {
      const item = all[i];
      const interrupted = running(item) && (app.lost || session.head.state === "cutoff");
      const last = i === all.length - 1 && `${app.status}${session.head.here}${session.head.state}`;
      const had = nodes.get(item.key);
      if (had && had.rev === item.rev && had.interrupted === interrupted && had.last === (item.kind === "end" && last)) {
        kept.set(item.key, had);
        continue;
      }
      const shown = interrupted ? { ...item, state: "unknown" } : item;
      const node = (DRAW[item.kind] ?? DRAW.note)(shown, { last: !!last, session });
      node.classList.add("item");
      if (session.drawn && !had) node.classList.add("arrive");
      kept.set(item.key, {
        node: replace(had?.node, node),
        rev: item.rev,
        interrupted,
        last: item.kind === "end" && last,
      });
    }
    nodes = kept;
    arrange(
      items,
      [...kept.values()].map((n) => n.node),
    );
    earlier.hidden = first === 0;
    if (first) fill(earlier, `Show ${many(first, "earlier line")}`);
  }

  function drawTail() {
    const kept = new Map();
    for (const [key, sign, make] of tail(session)) {
      const had = tails.get(key);
      const node = had?.sign === sign ? had.node : make();
      node.classList.add("item");
      kept.set(key, { node, sign });
    }
    const asked = [...kept.keys()].find((k) => k.startsWith("question-") && tails.get(k)?.node !== kept.get(k).node);
    tails = kept;
    arrange(
      ends,
      [...kept.values()].map((n) => n.node),
    );
    for (const { node } of kept.values()) node.tick?.(session);
    if (asked) app.question.appeared(session);
    return asked ? kept.get(asked).node : null;
  }

  function draw() {
    if (app.open !== session) begin();
    // The news can be faster than the session itself. Half of it would jump as soon as the rest is there.
    if (!session?.story || !session.ready) return;
    if (!session.drawn) first = Math.max(0, session.story.items.length - AT_ONCE);
    drawItems();
    const asked = drawTail();
    session.drawn = true;
    if (asked && stick) whole(asked);
    else bottom();
  }

  /** Another session is open now. */
  function begin() {
    if (session) session.scroll = stick ? null : el.scrollTop;
    session = app.open;
    nodes = new Map();
    tails = new Map();
    items.replaceChildren();
    ends.replaceChildren();
    earlier.hidden = newest.hidden = true;
    if (session) session.drawn = false;
    stick = true;
  }

  function showEarlier() {
    const before = el.scrollHeight - el.scrollTop;
    stick = false;
    first = Math.max(0, first - AT_ONCE);
    drawItems();
    el.scrollTop = el.scrollHeight - before;
    if (earlier.hidden) el.focus({ preventScroll: true });
  }

  // ---- where it is scrolled to ----------------------------------------------------------------------------------------

  const working = () => session && (session.head.state === "working" || session.head.state === "waiting");
  /** Leads back to the end while something goes on there. Never over a question, because it would cover the answers. */
  function showNewest() {
    const card = !stick && session?.question && ends.querySelector(".ask");
    const inView = card && card.getBoundingClientRect().top < el.getBoundingClientRect().bottom - 60;
    newest.hidden = stick || !working() || !!inView;
  }
  function scrolled() {
    stick = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
    showNewest();
  }
  function bottom() {
    if (stick) el.scrollTop = el.scrollHeight;
    showNewest();
  }
  function toEnd() {
    stick = true;
    bottom();
    app.box.focus();
  }
  /** A thing that is higher than the window is shown from its beginning. */
  function whole(node) {
    if (node.offsetHeight + 60 > el.clientHeight) {
      stick = false;
      el.scrollTop += node.getBoundingClientRect().top - el.getBoundingClientRect().top - 56;
      showNewest();
    } else {
      bottom();
    }
  }

  /** Changes the room the talk has, and keeps the same passage in view. */
  function reflow(change) {
    const top = (node) => node.getBoundingClientRect().top - el.getBoundingClientRect().top;
    const anchor = !stick && [...items.children, ...ends.children].find((n) => top(n) + n.offsetHeight > 0);
    const before = anchor && top(anchor);
    change();
    if (anchor) el.scrollTop += top(anchor) - before;
    else bottom();
  }

  return {
    el,
    newest,
    draw,
    reflow,
    toEnd,
    whole,
    /** Once a second: the clocks of what it does and of the question that waits. */
    tick() {
      for (const [key, { node }] of tails) if (key === "thinks" || key.startsWith("question-")) node.tick(session);
    },
    show: (selector) => [...el.querySelectorAll(selector)].at(-1)?.scrollIntoView({ block: "center" }),
  };
};
