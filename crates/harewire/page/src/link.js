// The line to the program. The ticket from the address is traded for a key, and the key goes with every request. News
// come as one long answer with a line for each. When that breaks, it connects again and starts over.
//
//   const link = LINK({ news, change });
//   link.start();
//   await link.get("/api/session?id=…");      throws Trouble with words for a person
//   await link.post("/api/say", { … });

/** What went wrong, in words for a person. `gone`: nobody answered. */
class Trouble extends Error {
  constructor(words, { status = 0, gone = false } = {}) {
    super(words);
    this.status = status;
    this.gone = gone;
  }
}

/** Cuts what arrives into lines. A line can come in pieces, and one piece can hold many lines. */
function lineCutter() {
  let rest = "";
  return (piece) => {
    const lines = (rest + piece).split("\n");
    rest = lines.pop();
    return lines;
  };
}

const LINK = ({ news, change }) => {
  const KEPT = "harewire.key";
  const PAUSES = [150, 400, 1000, 2000, 4000, 8000, 15000]; // ms before it tries again
  const SILENCE = 25000; // the program says something every 10 seconds
  let key = null;
  let status = "entering"; // entering, open, again, ended, refused
  let round = 0; // a new ticket begins a new round, and the old one ends by itself
  let wake = () => {};
  let current = null;

  function become(next, why = "") {
    if (next === status && next !== "refused") return;
    status = next;
    change(status, why);
  }

  function keep(value) {
    key = value;
    try {
      if (value) sessionStorage.setItem(KEPT, value);
      else sessionStorage.removeItem(KEPT);
    } catch {
      // Without storage the key lasts as long as the page.
    }
  }

  function kept() {
    try {
      return sessionStorage.getItem(KEPT);
    } catch {
      return null;
    }
  }

  // ---- one request -------------------------------------------------------------------------------------------------

  const brokenReply = () =>
    new Trouble("The answer broke off. Look whether it happened before you try again.", { gone: true });

  async function ask(method, path, body, signal) {
    const headers = {};
    const used = key;
    if (key) headers.Authorization = `Bearer ${key}`;
    if (body !== undefined) headers["Content-Type"] = "application/json";
    let answer;
    try {
      answer = await fetch(path, {
        method,
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
        cache: "no-store",
        credentials: "omit",
        redirect: "error",
        signal,
      });
    } catch {
      wake();
      if (method === "POST") throw brokenReply();
      throw new Trouble("Harewire does not answer. Nothing was sent.", { gone: true });
    }
    if (answer.ok) return answer;
    let words = "";
    try {
      words = (await answer.json()).error;
    } catch {
      // Then only the number is known.
    }
    const trouble = new Trouble(words || `Harewire said no (${answer.status}).`, { status: answer.status });
    // A no to an earlier key says nothing about the one that came meanwhile.
    if (answer.status === 401 && path !== "/api/enter" && used === key) refuse("old");
    throw trouble;
  }

  async function json(method, path, body) {
    const answer = await ask(method, path, body);
    try {
      return await answer.json();
    } catch {
      throw brokenReply();
    }
  }

  function refuse(why) {
    keep(null);
    round++;
    current?.abort();
    become("refused", why);
  }

  // ---- the news ----------------------------------------------------------------------------------------------------

  const pause = (ms) =>
    new Promise((done) => {
      const timer = setTimeout(done, ms);
      wake = () => {
        clearTimeout(timer);
        done();
      };
    });

  /** Reads until it breaks. Gives back whether the program was there at all. */
  async function read(mine) {
    const stop = new AbortController();
    current = stop;
    let heard = Date.now();
    let greeted = false;
    const guard = setInterval(() => Date.now() - heard > SILENCE && stop.abort(), 5000);
    try {
      const answer = await ask("GET", "/api/news", undefined, stop.signal);
      const reader = answer.body.pipeThrough(new TextDecoderStream()).getReader();
      const cut = lineCutter();
      for (;;) {
        const { value, done } = await reader.read();
        if (done || mine !== round) return greeted;
        heard = Date.now();
        for (const line of cut(value)) {
          if (!line.trim()) continue;
          const message = JSON.parse(line);
          if (message.type === "hello") {
            greeted = true;
            become("open");
          }
          news(message);
        }
      }
    } catch {
      return greeted;
    } finally {
      clearInterval(guard);
      stop.abort();
    }
  }

  async function listen() {
    const mine = ++round;
    for (let fails = 0; mine === round;) {
      const greeted = await read(mine);
      if (mine !== round) return;
      fails = greeted ? 0 : fails + 1;
      become(fails > 1 ? "ended" : "again");
      await pause(PAUSES[Math.min(fails, PAUSES.length - 1)]);
    }
  }

  // ---- the door ----------------------------------------------------------------------------------------------------

  async function start() {
    const ticket = decodeURIComponent(location.hash.slice(1).replace(/%(?![0-9a-f]{2})/gi, "%25"));
    // It works once and is of no use to anyone after that, but it need not stand in the address and in the history.
    if (location.hash) history.replaceState(null, "", location.pathname + location.search);
    current?.abort();
    const old = kept();
    key = null;
    if (ticket) {
      try {
        keep((await json("POST", "/api/enter", { ticket })).key);
      } catch (trouble) {
        if (trouble.status !== 401 && !old)
          return become(trouble.gone ? "ended" : "refused", trouble.message);
        // A ticket works once. This window may have been in already.
        if (old) keep(old);
      }
    } else {
      key = old;
    }
    if (!key) return refuse(ticket ? "used" : "none");
    return listen();
  }

  addEventListener("hashchange", () => location.hash.length > 1 && start());
  addEventListener("focus", () => wake());

  return {
    start,
    get status() {
      return status;
    },
    get: (path) => json("GET", path),
    post: (path, body) => json("POST", path, body),
  };
};
