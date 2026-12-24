// The scene as the page sees it. This is the whole interface, and anything that answers to it can take its place:
//
//   const scene = STAGE(host)
//   scene.set({ tries, budgetLeft, answering, waiting, checks })   what Harewire is doing, see state.js
//   scene.look({ place, hour, on, still })   which place, which hour (null: the clock), on or off, moving or not
//   scene.point("tries" | "budget" | "answering" | "waiting" | "checks" | null)
//   scene.where(part)                        where that part is in the window, in CSS pixels, or null
//   scene.cost()                             pictures and working time since the last question
//   scene.stop()
//
// The drawing itself runs in a worker. Its code is the other script of the page, and it is started from there as it
// stands. That is the one place where the page makes code out of text, so it is the one Trusted Types policy it has.

/** The last line of the worker: it waits for its canvas, then for wishes. */
const WORKER_END = `
self.onmessage = ({ data }) => {
  const tell = RASTER(data.canvas, PLACES, (m) => postMessage(m));
  self.onmessage = (e) => tell(e.data);
};`;

const STAGE = (host, { places = ["cove", "light", "mill"], onchange = () => {} } = {}) => {
  const mine = { place: places[0], hour: null, on: true, still: false },
    media = matchMedia("(prefers-reduced-motion: reduce)");
  let canvas = null,
    send = null,
    worker = null,
    spots = {},
    cell = 3,
    state = {},
    asked = [],
    timer = 0,
    sized = 0;
  const info = { alive: false, resting: false, slow: false, card: "", why: "" };
  const hour = () => {
    if (mine.hour !== null) return mine.hour;
    const d = new Date();
    return d.getHours() + d.getMinutes() / 60;
  };
  const still = () => mine.still || media.matches;
  const css = (c) =>
    `rgb(${c.map((v) => Math.round(255 * (v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055))).join(" ")})`;
  /** Without WebGL, and until the first picture is there: only the colours of the hour. */
  const calm = () => {
    const { sky } = HOURS.at(hour()),
      down = [
        [4, 0.5, 60],
        [3, 0.42, 68],
        [2, 0.36, 78],
        [1, 0.32, 89],
        [0, 0.3, 100],
      ];
    const stops = [
      ...sky.map((c, i) => `${css(c)} ${Math.round((i / 5) * 55)}%`),
      ...down.map(([i, k, at]) => `${css(sky[i].map((v) => v * k))} ${at}%`),
    ];
    host.style.background = `linear-gradient(${stops.join(", ")})`;
  };
  function size() {
    const w = innerWidth,
      h = innerHeight,
      r = devicePixelRatio || 1,
      want = Math.max(2, Math.floor(Math.min(w / 470, h / 280) + 0.15)),
      k = Math.max(1, Math.round(want * r)),
      cols = Math.min(960, Math.ceil((w * r) / k)),
      rows = Math.ceil((h * r) / k);
    cell = k / r;
    if (canvas) {
      canvas.style.width = `${cols * cell}px`;
      canvas.style.height = `${rows * cell}px`;
    }
    send?.({ size: [cols, rows] });
  }
  function hear(m) {
    if (m.ready) {
      info.alive = true;
      info.card = m.card;
    }
    if ("slow" in m) info.slow = m.slow;
    if (m.where) spots = m.where;
    if ("resting" in m) {
      info.resting = m.resting;
      if (canvas && !canvas.classList.contains("there")) canvas.classList.add("there");
    }
    if (m.failed) {
      info.alive = false;
      info.why = m.failed;
      drop();
    }
    if ("lost" in m) {
      info.alive = !m.lost;
      canvas?.classList.toggle("there", !m.lost);
    }
    if (m.cost) asked.shift()?.(m.cost);
    onchange({ ...info });
  }
  function raise() {
    if (canvas || !mine.on) return;
    calm();
    canvas = document.createElement("canvas");
    canvas.setAttribute("aria-hidden", "true");
    host.append(canvas);
    try {
      const offscreen = canvas.transferControlToOffscreen(),
        code = document.getElementById("scene-code").textContent,
        link = URL.createObjectURL(new Blob([code, WORKER_END], { type: "text/javascript" }));
      const safe = self.trustedTypes?.createPolicy
        ? (raise.policy ??= trustedTypes.createPolicy("scene", {
            createScriptURL: (u) => {
              if (!u.startsWith("blob:")) throw new Error("only the scene");
              return u;
            },
          })).createScriptURL(link)
        : link;
      worker = new Worker(safe);
      URL.revokeObjectURL(link);
      worker.onmessage = (e) => hear(e.data);
      worker.onerror = (e) => {
        e.preventDefault();
        hear({ failed: e.message || "the worker stopped" });
      };
      worker.postMessage({ canvas: offscreen }, [offscreen]);
      send = (m) => worker.postMessage(m);
    } catch {
      // no worker here: draw in the page
      canvas.remove();
      canvas = document.createElement("canvas");
      canvas.setAttribute("aria-hidden", "true");
      host.append(canvas);
      const tell = RASTER(canvas, PLACES, (m) => queueMicrotask(() => hear(m)));
      send = tell;
    }
    size();
    send({
      state,
      place: mine.place,
      hour: hour(),
      still: still(),
      front: document.hasFocus(),
      seen: !document.hidden,
    });
  }
  function drop() {
    worker?.terminate();
    worker = null;
    send = null;
    canvas?.remove();
    canvas = null;
    info.alive = false;
    info.resting = true;
    spots = {};
  }
  const front = () => send?.({ front: document.hasFocus(), seen: !document.hidden });
  const resize = () => {
    cancelAnimationFrame(sized);
    sized = requestAnimationFrame(() => {
      size();
    });
  };
  addEventListener("focus", front);
  addEventListener("blur", front);
  document.addEventListener("visibilitychange", front);
  addEventListener("resize", resize);
  media.addEventListener("change", () => send?.({ still: still() }));
  timer = setInterval(() => {
    if (mine.hour !== null || document.hidden) return;
    calm();
    send?.({ hour: hour() });
  }, 60000);
  calm();
  raise();
  return {
    // both only speak up when something is different: every word wakes the scene for another three quarters of a
    // minute
    set(next) {
      if (JSON.stringify(next) === JSON.stringify(state)) return;
      state = next;
      send?.({ state });
    },
    look(next) {
      const was = { ...mine };
      Object.assign(mine, next);
      if (Object.keys(mine).every((k) => mine[k] === was[k])) return;
      calm();
      if (mine.on !== was.on) {
        if (mine.on) raise();
        else {
          drop();
          host.style.background = "";
          onchange({ ...info });
        }
      } else
        send?.({
          place: mine.place,
          hour: hour(),
          still: still(),
          jump: mine.hour !== was.hour || mine.place !== was.place,
        });
      if (!mine.on) host.style.background = "";
    },
    point(part) {
      send?.({ point: part });
    },
    where(part) {
      const s = spots[part];
      if (!s || !canvas || !info.alive) return null;
      const x0 = innerWidth - spots.cells[0] * cell;
      return { x: x0 + (s[0] - s[2]) * cell, y: (s[1] - s[3]) * cell, w: s[2] * 2 * cell, h: s[3] * 2 * cell };
    },
    get hour() {
      return hour();
    },
    get day() {
      return HOURS.at(hour()).day;
    },
    get info() {
      return { ...info, on: mine.on, place: mine.place, still: still() };
    },
    cost: () =>
      new Promise((ok) => {
        if (!send) return ok({ pictures: 0, work: 0, seconds: 0 });
        asked.push(ok);
        send({ cost: true });
      }),
    stop() {
      clearInterval(timer);
      drop();
    },
  };
};
