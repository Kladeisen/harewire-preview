// Building the page out of elements and text nodes. Nothing here or anywhere else writes HTML, and the page's own
// security rules would refuse it: a text from a person, a model or a file can only ever be text.

const SVG = new Set(["svg", "path"]);
const FIELDS = new Set(["value", "checked", "disabled", "indeterminate", "readOnly", "selected"]);

/** h("p", { class: "fine", onclick: f }, "text", element, [more]) */
function h(tag, props, ...kids) {
  const el = SVG.has(tag)
    ? document.createElementNS("http://www.w3.org/2000/svg", tag)
    : document.createElement(tag);
  for (const [name, value] of Object.entries(props ?? {})) {
    if (value === undefined || value === null || value === false) continue;
    if (name.startsWith("on")) {
      el.addEventListener(name.slice(2), value);
    } else if (name === "style") {
      for (const [key, v] of Object.entries(value)) el.style.setProperty(key, v);
    } else if (FIELDS.has(name)) {
      el[name] = value;
    } else {
      el.setAttribute(name, value === true ? "" : String(value));
    }
  }
  for (const kid of kids.flat(9)) {
    if (kid === undefined || kid === null || kid === false || kid === "") continue;
    el.append(kid instanceof Node ? kid : document.createTextNode(String(kid)));
  }
  return el;
}

/** Other children for an element. */
function fill(el, ...kids) {
  el.replaceChildren(...h("div", null, ...kids).childNodes);
  return el;
}

/** Text from outside with its codes marked: <mark>\u{202e}</mark>. */
const shown = (text) =>
  pieces(text).map((p) => (p.code ? h("mark", { title: "A character that nobody can see" }, p.code) : p));

/** Words of the program itself, which puts names between backticks. They become code, everything else stays text. */
const ticked = (text) =>
  String(text ?? "")
    .split(/(`[^`\n]+`)/)
    .map((part) =>
      part.length > 2 && part[0] === "`" && part.at(-1) === "`"
        ? h("code", null, shown(part.slice(1, -1)))
        : shown(part),
    );

/**
 * The lines of a text, each marked with a bar if there are several. A line that is broken goes on further in, so that
 * the rest of it cannot pass for a line of its own.
 */
function barred(text) {
  const all = linesOf(text);
  const bar = all.length > 1 ? "| " : "";
  if (all.length > 5000) return shown(all.map((line) => bar + line).join("\n"));
  return all.map((line) => h("span", { class: "row-of-text" }, bar, shown(line)));
}

// ---- numbers and times ---------------------------------------------------------------------------------------------

const grouped = new Intl.NumberFormat("en-GB");
const number = (n) => grouped.format(Math.round(n));
const many = (n, one, more = `${one}s`) => `${number(n)} ${n === 1 ? one : more}`;

/** Unknown is a word, not a zero. */
function money(usd) {
  if (typeof usd !== "number") return "price unknown";
  if (usd === 0) return "$0";
  if (usd < 0.0001) return "under $0.0001";
  return `$${usd < 0.1 ? usd.toFixed(4) : usd.toFixed(2)}`;
}

function seconds(s) {
  if (s < 10) return `${Math.round(s * 10) / 10} s`;
  if (s < 60) return `${Math.round(s)} s`;
  const [m, rest] = [Math.floor(Math.round(s) / 60), Math.round(s) % 60];
  return rest ? `${m} min ${rest} s` : `${m} min`;
}

/** 32000 as 32k, 1000000 as 1M. */
function short(n) {
  if (n >= 999_500) return `${Math.round(n / 100_000) / 10}M`;
  return n >= 1000 ? `${Math.round(n / 1000)}k` : String(Math.round(n));
}

const clock = (ts) => new Date(ts).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });

function dayOf(ts, now = Date.now()) {
  const day = (t) => new Date(t).toDateString();
  if (day(ts) === day(now)) return "Today";
  const before = new Date(now);
  before.setDate(before.getDate() - 1);
  return day(ts) === before.toDateString() ? "Yesterday" : "Earlier";
}

/** The time today and yesterday, else the day. */
function whenOf(ts) {
  if (!ts) return "";
  if (dayOf(ts) !== "Earlier") return clock(ts);
  const date = new Date(ts);
  const year = date.getFullYear() === new Date().getFullYear() ? undefined : "numeric";
  return date.toLocaleDateString("en-GB", { day: "numeric", month: "short", year });
}

// ---- signs. Thin lines, never in a circle, and always next to a word or with a name of their own -------------------

const LINES = {
  menu: "M3 5h12M3 9h12M3 13h12",
  plus: "M9 3.5v11M3.5 9h11",
  send: "M9 14.5v-11M4.5 8 9 3.5 13.5 8",
  down: "M9 3.5v11M4.5 10 9 14.5 13.5 10",
  close: "M4.5 4.5l9 9M13.5 4.5l-9 9",
  search: "M8 13a5 5 0 1 0 0-10 5 5 0 0 0 0 10ZM11.7 11.7 15 15",
  files: "M5 6h8M5 6l2-2M5 6l2 2M13 12H5M13 12l-2-2M13 12l-2 2",
  look: "M2.5 13.5h13M4.5 13.5V8L9 4.5 13.5 8v5.5M7.7 13.5v-3h2.6v3",
  back: "M4 7h7a3.5 3.5 0 0 1 0 7H7M4 7l3-3M4 7l3 3",
  more: "M5.5 7.5 9 11l3.5-3.5",
};

const icon = (name, size = 18) =>
  h(
    "svg",
    { viewBox: "0 0 18 18", width: size, height: size, "aria-hidden": "true", class: "icon" },
    h("path", {
      d: LINES[name],
      fill: "none",
      stroke: "currentColor",
      "stroke-width": 1.4,
      "stroke-linecap": "round",
      "stroke-linejoin": "round",
    }),
  );

/** How a session went: its words, and a small mark that never stands without them. */
const STATES = {
  working: { words: "Working", tone: "warm", full: true, d: "M3 3h8v8H3z" },
  waiting: { words: "Waits for you", tone: "warm", full: true, d: "M7 1.6 12.4 7 7 12.4 1.6 7Z" },
  passed: { words: "Done, checks passed", tone: "good", d: "M2.5 7.4 5.8 10.6 11.5 3.8" },
  unchecked: { words: "Finished, not checked", tone: "soft", d: "M3 3h8v8H3z" },
  failed: { words: "Not done, the check fails", tone: "bad", d: "M3.2 3.2l7.6 7.6M10.8 3.2l-7.6 7.6" },
  broken: { words: "It did not work", tone: "bad", d: "M3.2 3.2l7.6 7.6M10.8 3.2l-7.6 7.6" },
  budget: { words: "Stopped, budget used up", tone: "soft", d: "M1.7 4.8h10.6v4.4H1.7z" },
  stopped: { words: "Stopped by you", tone: "soft", d: "M3 7h8" },
  cut: { words: "Cut off", tone: "warm", d: "M2 7h3M9 7h3" },
  unknown: { words: "Not known", tone: "soft", d: "M2 7h3M9 7h3" },
};

function mark(name) {
  const { d, tone, full } = STATES[name] ?? STATES.unchecked;
  const path = h("path", {
    d,
    fill: full ? "currentColor" : "none",
    stroke: "currentColor",
    "stroke-width": full ? 0 : 1.7,
    "stroke-linecap": "round",
    "stroke-linejoin": "round",
  });
  const cls = `mark ${tone}${name === "working" ? " beats" : ""}`;
  return h("svg", { viewBox: "0 0 14 14", width: 14, height: 14, "aria-hidden": "true", class: cls }, path);
}

/** From what the program says about a session to one of STATES. */
function stateOf(head) {
  if (head.state === "done") return head.checked === "passed" ? "passed" : "unchecked";
  if (head.state === "failed") return head.checked === "failed" ? "failed" : "broken";
  if (head.state === "cutoff") return "cut";
  return Object.hasOwn(STATES, head.state) ? head.state : "unchecked";
}

// ---- small things that are used in several places --------------------------------------------------------------------

/** A button that copies a text and says so. Where the browser does not let it, it selects the text instead. */
function copyButton(text, { from = null, label = "Copy" } = {}) {
  const button = h(
    "button",
    {
      class: "copy",
      type: "button",
      onclick: async () => {
        try {
          await navigator.clipboard.writeText(typeof text === "function" ? text() : text);
          fill(button, "Copied");
        } catch {
          if (from?.()) getSelection().selectAllChildren(from());
          fill(button, "Selected. Press Ctrl C");
        }
        setTimeout(() => fill(button, label), 1600);
      },
    },
    label,
  );
  return button;
}

/** A command to type in a terminal, with a button that copies it. */
function command(text) {
  const code = h("code", null, text);
  return h("span", { class: "command" }, code, copyButton(text, { from: () => code }));
}

/** Runs once, soon, however often it is asked for. In a window nobody sees there are no pictures to wait for. */
function once(work) {
  let asked = false;
  return () => {
    if (asked) return;
    asked = true;
    const run = () => {
      asked = false;
      work();
    };
    if (document.hidden) setTimeout(run, 100);
    else requestAnimationFrame(run);
  };
}
