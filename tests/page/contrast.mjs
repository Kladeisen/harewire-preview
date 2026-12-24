// How well can the words be read, measured on real pictures: every text is compared with every pixel that lies behind
// it, and only the worst one counts. Asked for: at least 4.5 to 1.
//
//   node tests/page/contrast.mjs [home | talk | panels | small]
import { inflateSync } from "node:zlib";
import { edge } from "./edge.mjs";
import { start } from "./fake.mjs";

const LINEAR = Float64Array.from({ length: 256 }, (_, i) => {
  const v = i / 255;
  return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
});
const light = (r, g, b) => 0.2126 * LINEAR[r] + 0.7152 * LINEAR[g] + 0.0722 * LINEAR[b];

function readPng(b) {
  let p = 8;
  let [w, h, type] = [0, 0, 2];
  const parts = [];
  while (p < b.length) {
    const n = b.readUInt32BE(p);
    const kind = b.toString("latin1", p + 4, p + 8);
    const d = b.subarray(p + 8, p + 8 + n);
    if (kind === "IHDR") [w, h, type] = [d.readUInt32BE(0), d.readUInt32BE(4), d[9]];
    if (kind === "IDAT") parts.push(d);
    p += 12 + n;
  }
  const ch = type === 6 ? 4 : 3;
  const raw = inflateSync(Buffer.concat(parts));
  const stride = w * ch;
  const px = Buffer.alloc(stride * h);
  for (let y = 0; y < h; y++) {
    const filter = raw[y * (stride + 1)];
    for (let x = 0; x < stride; x++) {
      const v = raw[y * (stride + 1) + 1 + x];
      const a = x >= ch ? px[y * stride + x - ch] : 0;
      const u = y ? px[(y - 1) * stride + x] : 0;
      const c = x >= ch && y ? px[(y - 1) * stride + x - ch] : 0;
      let q = [0, a, u, (a + u) >> 1, 0][filter];
      if (filter === 4) {
        const e = a + u - c;
        const [pa, pb, pc] = [Math.abs(e - a), Math.abs(e - u), Math.abs(e - c)];
        q = pa <= pb && pa <= pc ? a : pb <= pc ? u : c;
      }
      px[y * stride + x] = (v + q) & 255;
    }
  }
  return { w, h, px, ch };
}

/** All words that can be seen right now: where each line of them stands, and in which colour. */
const WORDS = `(() => {
  const out = [];
  const see = (r, el, colour, text) => {
    let [x0, y0, x1, y1] = [Math.max(0, r.left), Math.max(0, r.top), Math.min(innerWidth, r.right), Math.min(innerHeight, r.bottom)];
    for (let p = el; p; p = p.parentElement) {
      const s = getComputedStyle(p);
      if (Number(s.opacity) < 1) return;
      if (s.overflowX === "visible") continue;
      const c = p.getBoundingClientRect();
      const fade = p.classList.contains("talk") ? [62, 24] : [1, 3]; // words fade out at both ends of the talk
      [x0, x1, y0, y1] = [Math.max(x0, c.left), Math.min(x1, c.right), Math.max(y0, c.top + fade[0]), Math.min(y1, c.bottom - fade[1])];
    }
    if (x1 - x0 < 2 || y1 - y0 < 4) return;
    const hit = document.elementFromPoint((x0 + x1) / 2, (y0 + y1) / 2);
    if (!hit || !(hit === el || el.contains(hit) || hit.contains(el))) return;
    out.push([x0, y0, x1, y1, colour, text.trim().slice(0, 46)]);
  };
  const walk = document.createTreeWalker(document.getElementById("app"), NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const n = walk.currentNode;
    const el = n.parentElement;
    if (!n.data.trim() || el.closest(".heard, option, select, button:disabled") || !el.checkVisibility({ visibilityProperty: true })) continue;
    const range = document.createRange();
    range.selectNodeContents(n);
    for (const r of range.getClientRects()) see(r, el, getComputedStyle(el).color, n.data);
  }
  for (const f of document.querySelectorAll("#app input:not([type=checkbox]):not([type=radio]), #app textarea, #app select")) {
    const [b, s] = [f.getBoundingClientRect(), getComputedStyle(f)];
    if (!b.width) continue;
    const r = { left: b.left + parseFloat(s.paddingLeft), right: b.right - Math.max(8, parseFloat(s.paddingRight)), top: b.top + 6, bottom: Math.min(b.bottom - 5, b.top + 40) };
    const colour = f.value || f.tagName === "SELECT" ? s.color : getComputedStyle(f, "::placeholder").color;
    const text = f.value || f.placeholder || "choice";
    // Only as far as the words go. Something else can lie over the empty rest of a field.
    if (f.tagName !== "SELECT") {
      const pen = document.createElement("canvas").getContext("2d");
      pen.font = s.font;
      r.right = Math.min(r.right, r.left + pen.measureText(text).width);
    }
    see(r, f, colour, text);
  }
  return out;
})()`;

const HIDE = `(() => {
  const css = new CSSStyleSheet();
  css.replaceSync("*, *::placeholder { color: transparent !important; caret-color: transparent !important; text-decoration-color: transparent !important; transition: none !important; animation: none !important; } svg, .lampling, .gauge { visibility: hidden !important; }");
  self.hide = (on) => { document.adoptedStyleSheets = on ? [css] : []; };
})()`;

const worst = new Map();
const count = { views: 0, texts: 0, low: 0, restless: 0 };

function judge(view, words, png) {
  count.views++;
  for (const [x0, y0, x1, y1, colour, text] of words) {
    const c = colour.match(/[\d.]+/g).map(Number);
    const rgb = colour.startsWith("color(") ? c.slice(0, 3).map((v) => v * 255) : c.slice(0, 3);
    const a = c[3] ?? 1;
    let [min, at] = [99, null];
    count.texts++;
    for (let y = Math.floor(y0); y < Math.min(png.h, Math.ceil(y1)); y++) {
      for (let x = Math.floor(x0); x < Math.min(png.w, Math.ceil(x1)); x++) {
        const o = (y * png.w + x) * png.ch;
        const behind = [png.px[o], png.px[o + 1], png.px[o + 2]];
        const back = light(...behind);
        const front = light(...behind.map((v, k) => Math.round(v + (rgb[k] - v) * a)));
        const k = front > back ? (front + 0.05) / (back + 0.05) : (back + 0.05) / (front + 0.05);
        if (k < min) [min, at] = [k, [x, y]];
      }
    }
    if (min < 4.5) count.low++;
    const key = text.replace(/\d+/g, "#");
    if (!worst.has(key) || min < worst.get(key).min) worst.set(key, { min, view, text, at });
  }
}

const began = Date.now();
const wanted = process.argv[2];
const HOURS = [0, 7, 9, 10, 12, 14, 15, 16, 21];
const { page, close } = await edge();
const fake = await start({ pace: 3 });
try {
  const enter = async () => {
    await page.go(fake.address());
    await page.has(".hello", "What should get done?");
    await page.eval(HIDE);
  };
  const look = async (name, { dark, hour, place = "cove", on = true, w = 1440, h = 900 }) => {
    await page.size(w, h);
    await page.media({ dark, still: true });
    await page.hour(on ? hour : 12);
    // The look belongs to the page, so it is changed as a person would, only without the clicks.
    await page.eval(`(() => {
      document.querySelector("[aria-label=Look]").click();
      const scene = document.querySelector("[name=scene]");
      if (scene.checked !== ${on}) scene.click();
      if (${on}) document.querySelector("[name=place][value=${place}]").click();
    })()`);
    await page.eval(`document.querySelector(".panel.look .x")?.click()`);
    if (on) await page.until("document.querySelector('#scene canvas.there')");
    await page.wait(260);
    const places = (words) => JSON.stringify(words.map((one) => one.slice(0, 4).map(Math.round)));
    for (let n = 0; n < 8; n++) {
      const words = await page.eval(WORDS);
      await page.eval("hide(true)");
      await page.wait(40);
      const png = readPng(await page.png());
      await page.eval("hide(false)");
      // Something can move between the list and the picture. Then both are taken again.
      if (places(words) !== places(await page.eval(WORDS))) continue;
      return judge(
        `${name} ${dark ? "dark" : "light"} ${on ? `${hour}h ${place}` : "no scene"} ${w}x${h}`,
        words,
        png,
      );
    }
    count.restless++;
  };
  const both = async (name, hours, more = {}) => {
    for (const dark of [true, false]) for (const hour of hours) await look(name, { dark, hour, ...more });
  };
  const open = async (id) => {
    await page.eval(`document.querySelector('[data-id="${id}"]').click()`);
    await page.until("document.querySelectorAll('.items > .item').length > 1");
  };
  const ask = async (words) => {
    await page.eval("document.querySelector('.new').click()");
    await page.type(words);
    await page.key("Enter");
    await page.until("document.querySelector('.ask, .end')", 20000);
  };
  const VIEWS = {
    async home() {
      await both("home", HOURS);
      for (const place of ["light", "mill"]) await both("home", [0, 9, 12, 15], { place });
      await both("home", [12], { on: false });
    },
    async talk() {
      for (const id of ["english", "pdf", "photos", "copy", "away", "terminal"]) {
        await open(id);
        await both(id, [0, 9, 12]);
      }
      for (const words of ["markdown", "edit", "outside", "tools", "denied"]) {
        await ask(words);
        await both(words, [0, 9, 12, 15]);
        await both(words, [12], { on: false });
      }
      await page.eval("document.querySelectorAll('.talk details').forEach((d) => (d.open = true))");
      await both("all open", [0, 12]);
    },
    async panels() {
      await open("pdf");
      await page.click(".tool.words", "Changed files");
      await both("files", [0, 12]);
      await page.key("Escape");
      for (const [name, button] of [
        ["budget", "[data-part=budget]"],
        ["models", "[data-pick=model]"],
      ]) {
        for (const dark of [true, false]) {
          for (const hour of [0, 12]) {
            await look(name, { dark, hour });
            await page.eval(`document.querySelector("${button}").click()`);
            await look(name, { dark, hour });
            await page.key("Escape");
          }
        }
      }
    },
    async small() {
      for (const [w, h] of [
        [360, 740],
        [720, 450],
        [1024, 768],
        [1920, 1080],
        [2560, 1440],
      ]) {
        await page.eval("document.querySelector('.new').click()");
        await both("home", [0, 9, 12], { w, h });
        await open("huge");
        await both("answer", [0, 9, 12], { w, h });
        await ask("internet");
        await both("question", [0, 12], { w, h });
      }
    },
  };
  for (const [name, view] of Object.entries(VIEWS)) {
    if (wanted && wanted !== name) continue;
    await enter();
    await view();
  }
} finally {
  await close();
  await fake.stop();
}
const list = [...worst.values()].sort((a, b) => a.min - b.min);
for (const v of list.slice(0, 12)) console.log(v.min.toFixed(2), `“${v.text}”`, v.view, `at ${v.at}`);
const restless = count.restless ? `, ${count.restless} NEVER STILL` : "";
console.log(
  `${wanted ?? "all"}: ${count.views} pictures, ${count.texts} texts, ${count.low} below 4.5, worst ${list[0]?.min.toFixed(2)}${restless}, ${Math.round((Date.now() - began) / 1000)} s`,
);
process.exitCode = count.low || !count.views ? 1 : 0;
