// Drives one headless Edge over the DevTools protocol. Its profile and all pictures lie in shots/, which git ignores.
// It cannot reach any network but this PC, and it is closed by its own pid. Only one runs at a time: another one waits.
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";
import { dirname, join } from "node:path";
import { HERE } from "./parts.mjs";

const SHOTS = join(HERE, "shots");
const LOCK = join(SHOTS, "edge.pid");
const EDGE = [
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
];

const alive = (pid) =>
  spawnSync("tasklist", ["/FI", `PID eq ${pid}`, "/FO", "CSV", "/NH"], { encoding: "utf8" }).stdout.includes(
    "msedge.exe",
  );
const kill = (pid) => spawnSync("taskkill", ["/PID", String(pid), "/T", "/F"]);

const CODES = {
  Enter: 13,
  Escape: 27,
  Tab: 9,
  ArrowDown: 40,
  ArrowUp: 38,
  ArrowLeft: 37,
  ArrowRight: 39,
  " ": 32,
  Home: 36,
  End: 35,
  Backspace: 8,
};

async function launch({ width, height, args }) {
  mkdirSync(SHOTS, { recursive: true });
  for (let i = 0; existsSync(LOCK) && alive(readFileSync(LOCK, "utf8").trim()); i++) {
    if (i > 600) throw new Error("another headless Edge of these tests is still running");
    await sleep(500);
  }
  // Windows sometimes holds a profile for some seconds after its browser is gone. The next round removes it.
  for (const old of readdirSync(SHOTS).filter((n) => /^edge-\d+-\d+$/.test(n))) {
    try {
      rmSync(join(SHOTS, old), { recursive: true, force: true });
    } catch {
      // Then the round after that.
    }
  }
  const profile = join(SHOTS, `edge-${process.pid}-${Date.now()}`);
  const child = spawn(
    EDGE.find(existsSync),
    [
      "--headless=new",
      "--remote-debugging-port=0",
      `--user-data-dir=${profile}`,
      `--window-size=${width},${height}`,
      "--no-first-run",
      "--no-default-browser-check",
      "--mute-audio",
      "--disable-extensions",
      "--disable-sync",
      "--disable-background-networking",
      "--disable-component-update",
      "--disable-domain-reliability",
      "--no-pings",
      "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1",
      ...args,
      "about:blank",
    ],
    { stdio: "ignore" },
  );
  writeFileSync(LOCK, String(child.pid));
  let closed = false;
  process.once("exit", () => closed || kill(child.pid));
  const close = async () => {
    if (closed) return;
    closed = true;
    kill(child.pid);
    rmSync(LOCK, { force: true });
    for (let i = 0; i < 40; i++) {
      try {
        rmSync(profile, { recursive: true, force: true });
        return;
      } catch {
        await sleep(100);
      }
    }
  };
  return { profile, close, pid: child.pid };
}

/** Starts the browser. Gives back a page to drive, and `close`. */
export async function edge({ width = 1440, height = 900, dark = true, still = false, args = [] } = {}) {
  const { profile, close, pid } = await launch({ width, height, args });
  try {
    const file = join(profile, "DevToolsActivePort");
    let port = 0;
    for (let i = 0; i < 200 && !port; i++) {
      await sleep(100);
      if (existsSync(file)) port = Number(readFileSync(file, "utf8").split("\n")[0]);
    }
    if (!port) throw new Error("Edge did not start");
    const tabs = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
    const ws = new WebSocket(tabs.find((t) => t.type === "page").webSocketDebuggerUrl);
    await new Promise((ok, no) => {
      ws.onopen = ok;
      ws.onerror = no;
    });
    const page = drive(ws, pid);
    await page.ready({ width, height, dark, still });
    return { page, close };
  } catch (error) {
    await close();
    throw error;
  }
}

function drive(ws, pid) {
  let id = 0;
  const open = new Map();
  const waits = [];
  const said = []; // everything in the console. It has to stay empty

  const send = (method, params = {}) =>
    new Promise((ok, no) => {
      const n = ++id;
      open.set(n, { ok, no, method });
      ws.send(JSON.stringify({ id: n, method, params }));
    });
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    if (m.id) {
      const call = open.get(m.id);
      open.delete(m.id);
      return m.error ? call.no(new Error(`${call.method}: ${m.error.message}`)) : call.ok(m.result);
    }
    const { params } = m;
    if (m.method === "Runtime.consoleAPICalled")
      said.push(`${params.type}: ${params.args.map((a) => a.value ?? a.description).join(" ")}`);
    if (m.method === "Runtime.exceptionThrown")
      said.push(`error: ${params.exceptionDetails.exception?.description ?? params.exceptionDetails.text}`);
    if (m.method === "Log.entryAdded")
      said.push(`${params.entry.level}: ${params.entry.text} ${params.entry.url ?? ""}`);
    for (const wait of [...waits]) {
      if (wait.method !== m.method) continue;
      waits.splice(waits.indexOf(wait), 1);
      wait.ok(params);
    }
  };
  const event = (method) => new Promise((ok) => waits.push({ method, ok }));

  const mouse = (type, x, y) =>
    send("Input.dispatchMouseEvent", {
      type,
      x,
      y,
      button: type === "mouseMoved" ? "none" : "left",
      clickCount: type === "mouseMoved" ? 0 : 1,
    });

  const page = {
    send,
    said,
    pid,
    wait: sleep,
    async ready({ width, height, dark, still }) {
      for (const domain of ["Page", "Runtime", "Log"]) await send(`${domain}.enable`);
      await send("Emulation.setFocusEmulationEnabled", { enabled: true });
      await page.size(width, height);
      await page.media({ dark, still });
    },
    size: (w, h, zoom = 1) =>
      send("Emulation.setDeviceMetricsOverride", {
        width: Math.round(w / zoom),
        height: Math.round(h / zoom),
        deviceScaleFactor: zoom,
        mobile: false,
      }),
    media: ({ dark = true, still = false, forced = false } = {}) =>
      send("Emulation.setEmulatedMedia", {
        features: [
          { name: "prefers-color-scheme", value: dark ? "dark" : "light" },
          { name: "prefers-reduced-motion", value: still ? "reduce" : "no-preference" },
          { name: "forced-colors", value: forced ? "active" : "none" },
        ],
      }),
    /** The page's clock shows this hour. The scene follows the clock, so this is how it gets its light. */
    async hour(wanted) {
      const utc = new Date().getUTCHours();
      const ahead = ((Math.floor(wanted) - utc + 36) % 24) - 12;
      await send("Emulation.setTimezoneOverride", {
        timezoneId: ahead === 0 ? "Etc/GMT" : `Etc/GMT${ahead > 0 ? "-" : "+"}${Math.abs(ahead)}`,
      });
    },
    async go(url) {
      const loaded = event("Page.loadEventFired");
      await send("Page.navigate", { url: "about:blank" });
      await loaded;
      const done = event("Page.loadEventFired");
      await send("Page.navigate", { url });
      await done;
    },
    async reload() {
      const done = event("Page.loadEventFired");
      await send("Page.reload");
      await done;
    },
    async eval(expression) {
      const r = await send("Runtime.evaluate", {
        expression,
        awaitPromise: true,
        returnByValue: true,
        userGesture: true,
      });
      if (r.exceptionDetails)
        throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
      return r.result.value;
    },
    async until(expression, ms = 6000) {
      const end = Date.now() + ms;
      while (Date.now() < end) {
        if (await page.eval(`!!(${expression})`)) return true;
        await sleep(25);
      }
      throw new Error(`never came true: ${expression}`);
    },
    text: (selector) => page.eval(`document.querySelector(${JSON.stringify(selector)})?.innerText ?? ""`),
    count: (selector) => page.eval(`document.querySelectorAll(${JSON.stringify(selector)}).length`),
    /** Waits until the words are there. They can be a regular expression. */
    async has(selector, words, ms = 6000) {
      const end = Date.now() + ms;
      let text = "";
      while (Date.now() < end) {
        text = await page.text(selector);
        if (words instanceof RegExp ? words.test(text) : text.includes(words)) return text;
        await sleep(25);
      }
      throw new Error(`${selector} never said ${words}. It says: ${text.slice(0, 400)}`);
    },
    /** The middle of a thing that can really be clicked there: nothing lies over it. */
    async spot(selector, words = "") {
      const find = `(() => {
        const all = [...document.querySelectorAll(${JSON.stringify(selector)})].filter((e) => e.checkVisibility({ visibilityProperty: true }) && e.innerText.includes(${JSON.stringify(words)}));
        const el = all[0];
        if (!el) return null;
        el.scrollIntoView({ block: "nearest" });
        const r = el.getBoundingClientRect();
        const [x, y] = [r.x + r.width / 2, r.y + r.height / 2];
        const hit = document.elementFromPoint(x, y);
        return hit && (el.contains(hit) || hit.contains(el)) && !el.disabled ? [x, y] : null;
      })()`;
      for (let i = 0; i < 160; i++) {
        const at = await page.eval(find);
        if (at) return at;
        await sleep(25);
      }
      throw new Error(`cannot be clicked: ${selector} ${words}`);
    },
    /** A real click. `slow`: how long the button is held down. */
    async click(selector, words = "", { slow = 0 } = {}) {
      const [x, y] = await page.spot(selector, words);
      await mouse("mouseMoved", x, y);
      await mouse("mousePressed", x, y);
      if (slow) await sleep(slow);
      await mouse("mouseReleased", x, y);
      await sleep(30);
    },
    async hover(selector, words) {
      const [x, y] = await page.spot(selector, words);
      await mouse("mouseMoved", x, y);
    },
    async key(key, { ctrl = false, shift = false, alt = false, repeat = false } = {}) {
      const code = CODES[key] ?? key.toUpperCase().charCodeAt(0);
      const params = {
        key,
        code: key.length === 1 && /[a-z]/i.test(key) ? `Key${key.toUpperCase()}` : key,
        windowsVirtualKeyCode: code,
        autoRepeat: repeat,
        modifiers: (alt ? 1 : 0) | (ctrl ? 2 : 0) | (shift ? 8 : 0),
      };
      const text = key === "Enter" ? "\r" : key.length === 1 && !ctrl && !alt ? key : undefined;
      await send("Input.dispatchKeyEvent", { type: text ? "keyDown" : "rawKeyDown", text, ...params });
      await send("Input.dispatchKeyEvent", { type: "keyUp", ...params });
    },
    type: (text) => send("Input.insertText", { text }),
    png: async () => Buffer.from((await send("Page.captureScreenshot", { format: "png" })).data, "base64"),
    async shot(name) {
      const path = join(SHOTS, `${name}.png`);
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, await page.png());
      return path;
    },
  };
  return page;
}
