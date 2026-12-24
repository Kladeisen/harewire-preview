// From the events of the log to what is shown. A story is one session: a list of items such as words, a tool call, a
// check or the end. It is made the same way from a stored session and from events that arrive one by one.
//
//   const story = TELL.create();
//   TELL.add(story, events)   true if there was anything new in them
//   story.items               each with a `key` that stays and a `rev` that grows when something in it changes
//
// Every event has a number. One that was there before is left out. One that comes late is put in its place, and then
// the story is told again from the start, which is rare and quick.

const TELL = (() => {
  let revision = 0;

  const list = (value) => (Array.isArray(value) ? value : []);
  const word = (value) => (typeof value === "string" ? value : "");
  const pathKey = (path) => path.toLowerCase(); // to Windows `Readme` and `README` are one file

  function reset(story) {
    Object.assign(story, {
      items: [],
      requests: [],
      calls: new Map(), // the tool items, by the id of their call
      answers: new Map(), // what a person said to a call, until the call itself is told
      spent: { steps: 0, tokens: 0, usd: 0, unpriced: false }, // of the last request
      checked: "no",
      over: false, // the last request has ended
      begun: false,
      stepAt: 0, // when the model was asked last
      undoing: [],
      lastWords: "",
    });
    return story;
  }

  const create = () => reset({ events: [], seen: new Set() });

  // ---- one event after the other -----------------------------------------------------------------------------------

  function push(story, event, kind, more) {
    const item = { key: `${kind}-${event.seq}`, kind, ts: event.ts, rev: ++revision, ...more };
    story.items.push(item);
    return item;
  }

  const change = (item, more) => Object.assign(item, more, { rev: ++revision });

  function beginRequest(story, event, data) {
    const text = word(data.task?.goal) || word(data.text);
    Object.assign(story, {
      spent: { steps: 0, tokens: 0, usd: 0, unpriced: false },
      checked: "no",
      over: false,
      begun: false,
      lastWords: "",
    });
    story.requests.push({ seq: event.seq, asked: text, files: new Map() });
    push(story, event, "you", { text });
  }

  function say(story, event, data) {
    const text = word(data.text);
    const broke = word(data.incomplete);
    if (text.trim() || broke) push(story, event, "say", { text, broke, cut: data.cut === true });
    if (text.trim()) story.lastWords = text.trim();
  }

  /** The item of a call. A call that was refused has no beginning, so then it is made here. */
  function toolItem(story, event, data) {
    const known = story.calls.get(data.call);
    if (known) return known;
    const answered = story.answers.get(data.call) ?? {};
    const item = push(story, event, "tool", {
      tool: word(data.tool),
      args: data.args && typeof data.args === "object" ? data.args : {},
      effect: word(data.effect),
      needs: typeof data.needs === "string" ? data.needs : null,
      state: "running",
      output: "",
      cut: data.cut === true,
      files: [],
      answer: word(answered.answer),
      covers: word(answered.covers),
      instead: word(answered.instead),
      by: "",
      saw: null,
    });
    story.calls.set(data.call, item);
    return item;
  }

  function endTool(story, event, data, state) {
    const item = toolItem(story, event, data);
    change(item, {
      state,
      output: word(data.output),
      cut: item.cut || data.cut === true,
      saw: data.saw && typeof data.saw === "object" ? data.saw : null,
      ms: data.ms,
      by: word(data.by),
    });
  }

  const runningCheck = (story, n) =>
    story.items.findLast((i) => i.kind === "check" && i.n === n && i.state === "running");

  function filesChanged(story, event, data) {
    const files = list(data.files).filter((f) => f && typeof f.path === "string");
    if (files.length) {
      const known = story.requests.at(-1)?.files;
      for (const f of files) if (!f.path.endsWith("/")) known?.set(pathKey(f.path), f.path);
      const owner = data.call === undefined ? runningCheck(story, data.check) : story.calls.get(data.call);
      if (owner) change(owner, { files: [...owner.files, ...files] });
      else push(story, event, "files", { files });
    }
    // The usual folders are no news. A file that cannot come back is.
    for (const why of list(data.skipped)) {
      if (typeof why === "string" && !why.endsWith("/")) push(story, event, "note", { text: why });
    }
  }

  function finish(story, event, data) {
    for (const item of story.items) {
      if ((item.kind === "tool" || item.kind === "check") && item.state === "running")
        change(item, { state: "unknown" });
    }
    const text = word(data.text);
    const [status, checked] = [word(data.status), word(data.checked)];
    // Some loops hand over their answer only here.
    if (status === "done" && text.trim() && text.trim() !== story.lastWords)
      say(story, event, { text, cut: data.cut });
    const how =
      status === "done"
        ? checked === "passed"
          ? "passed"
          : "unchecked"
        : status === "budget"
          ? "budget"
          : status === "cancelled"
            ? "stopped"
            : checked === "failed"
              ? "failed"
              : "broken";
    story.over = true;
    story.checked = checked || "no";
    push(story, event, "end", {
      how,
      text: status === "done" ? "" : text,
      fault: word(data.fault),
      limit: word(data.limit),
      overrun: word(data.overrun),
      steps: data.steps ?? story.spent.steps,
      seconds: data.seconds ?? null,
      usd: data.usd, // undefined: no model was asked. null: nobody knows the price
      files: story.requests.at(-1)?.files.size ?? 0,
    });
  }

  const ON = {
    "run.created"(story, event, data) {
      beginRequest(story, event, data);
      if (data.copy) push(story, event, "note", { text: "This session works in a copy of the folder." });
    },
    message(story, event, data) {
      if (data.from === "person") beginRequest(story, event, data);
      else push(story, event, "back", { from: word(data.from), text: word(data.text) });
    },
    "run.started"(story, event) {
      if (story.begun || story.over) push(story, event, "went-on", {});
      Object.assign(story, { begun: true, over: false, stepAt: event.ts });
    },
    step(story, event) {
      story.spent.steps++;
      story.stepAt = event.ts;
    },
    said(story, event, data) {
      const used = data.used;
      if (used && typeof used === "object") {
        story.spent.tokens += (used.input || 0) + (used.output || 0);
        if (typeof used.usd === "number") story.spent.usd += used.usd;
        else story.spent.unpriced = true;
      }
      say(story, event, data);
    },
    approval(story, event, data) {
      story.answers.set(data.call, data);
    },
    "tool.intent": (story, event, data) => void toolItem(story, event, data),
    "tool.outcome"(story, event, data) {
      endTool(
        story,
        event,
        data,
        data.killed === true ? "unknown" : data.is_error === true ? "error" : "done",
      );
    },
    "tool.denied": (story, event, data) => endTool(story, event, data, "denied"),
    "tool.unknown": (story, event, data) => endTool(story, event, data, "unknown"),
    "tool.changed"(story, event, data) {
      push(story, event, "tools", { plugin: word(data.plugin), ok: data.ok === true, why: word(data.why) });
    },
    "files.changed": filesChanged,
    "check.started"(story, event, data) {
      push(story, event, "check", {
        n: data.n,
        name: word(data.name),
        state: "running",
        output: "",
        cut: false,
        files: [],
      });
    },
    "check.finished"(story, event, data) {
      const state = data.unavailable === true ? "unavailable" : data.passed === true ? "passed" : "failed";
      const item =
        runningCheck(story, data.n) ??
        push(story, event, "check", { n: data.n, name: word(data.name), files: [] });
      change(item, { state, output: word(data.output), cut: data.cut === true, ms: data.ms });
      story.checked = state === "passed" ? "passed" : "failed";
    },
    "check.unknown"(story, event, data) {
      const item = runningCheck(story, data.n);
      if (item) change(item, { state: "unknown" });
      else
        push(story, event, "note", {
          text: `An earlier check has no known result, so it runs again: ${word(data.name)}`,
        });
    },
    "loop.note"(story, event, data) {
      if (word(data.text).trim()) push(story, event, "note", { text: data.text });
    },
    "undo.started"(story, event, data) {
      story.undoing = list(data.changes)
        .map((c) => word(c?.path))
        .filter(Boolean);
    },
    "undo.finished"(story, event, data) {
      const request = story.requests.find((r) => r.seq === data.request);
      if (data.ok !== true || !request) return;
      const files = story.undoing.filter((path) => !path.endsWith("/"));
      for (const path of files) request.files.delete(pathKey(path));
      push(story, event, "undone", { files, asked: request.asked });
      story.undoing = [];
    },
    "run.finished": finish,
  };

  function tellOne(story, event) {
    const data = event.data && typeof event.data === "object" ? event.data : {};
    if (Object.hasOwn(ON, event.kind)) ON[event.kind](story, event, data);
  }

  // ---- in order, and only once -------------------------------------------------------------------------------------

  function add(story, events) {
    const fresh = events.filter((e) => e && !story.seen.has(e.seq) && story.seen.add(e.seq));
    if (!fresh.length) return false;
    let last = story.events.at(-1)?.seq ?? -Infinity;
    const inOrder = fresh.every((e) => e.seq > last && ((last = e.seq), true));
    story.events.push(...fresh);
    if (inOrder) {
      for (const event of fresh) tellOne(story, event);
    } else {
      story.events.sort((a, b) => a.seq - b.seq);
      reset(story);
      for (const event of story.events) tellOne(story, event);
    }
    return true;
  }

  /** How many files are different because of this session, as far as its story tells. */
  const changed = (story) => new Set(story.requests.flatMap((r) => [...r.files.keys()])).size;

  return { create, add, changed };
})();

// The session and the news can overlap. The hub supplies UTF-16 offsets. Keep the text
// overlap fallback for streams without positions.
const LIVE = (() => {
  const create = () => ({ base: "", pieces: [], whole: false, joined: false, after: -1, start: 0 });

  /** The next piece from the news. */
  function hear(live, piece, at, after) {
    if (after < live.after) return;
    if (Number.isInteger(at)) {
      if (!live.base) live.start = at;
      live.after = after ?? live.after;
      live.base += piece.slice(Math.max(0, live.start + live.base.length - at));
    } else if (live.whole) live.base += piece;
    else live.pieces.push(piece);
  }

  /** What came with the session. Not needed when the news were heard from the first word on. */
  function join(live, text, after) {
    if (live.whole) return;
    if (Number.isInteger(after)) {
      const tail = live.after < after ? "" : live.base.slice(Math.max(0, text.length - live.start));
      Object.assign(live, { base: text + tail, start: 0, after: Math.max(live.after, after), whole: true });
      return;
    }
    live.base = text;
    live.joined = true;
  }

  /** A new answer begins, and from here on nothing is missed. */
  function clear(live, after = live.after) {
    Object.assign(live, { base: "", pieces: [], whole: true, start: 0, after });
  }

  /** The news have now reached the end of an answer that the session itself told already. What came before is over. */
  function catchUp(live) {
    if (live.whole) live.base = "";
    live.pieces = [];
  }

  function text(live) {
    if (live.whole || !live.pieces.length) return live.base;
    const all = live.pieces.join("");
    if (!live.joined) return all;
    if (live.base.includes(all)) return live.base;
    // How many of the pieces does the end of the beginning have already?
    let known = all.length;
    for (let k = live.pieces.length - 1; k >= 0; k--) {
      known -= live.pieces[k].length;
      if (live.base.endsWith(all.slice(0, known))) break;
    }
    const whole = live.base + all.slice(known);
    // Far enough past the overlap there is no doubt any more.
    if (all.length - known > 200) Object.assign(live, { base: whole, pieces: [], whole: true });
    return whole;
  }

  return { create, hear, join, clear, catchUp, text };
})();
