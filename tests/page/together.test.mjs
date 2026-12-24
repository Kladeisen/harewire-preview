// The page and the program together: the real harewire.exe, with a model that is played here. All other tests of the page
// use fake.mjs, which can only be as right as what we believe about the program.
//
// It needs a build: cargo build --release, or HAREWIRE_EXE.
import assert from "node:assert/strict";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { edge } from "./edge.mjs";
import { EXE, program } from "./program.mjs";
import { asked, say } from "./window.mjs";

const OLD = "    return sum(price for price, count in items)";
const NEW = "    return sum(price * count for price, count in items)";

/** Two questions with work between them, as a real model would have them. */
function play(goal, step) {
  if (goal.includes("slowly")) return { text: "word ".repeat(400), pause: 30 };
  const word = goal.trim().split(" ").at(-1);
  if (goal.startsWith("make"))
    return step ? { text: `${word} is there.` } : { call: ["file.write", { path: `${word}.txt`, content: "x\n" }] };
  const calls = [
    ["file.read", { path: "prices.py" }],
    ["shell", { command: `echo ${word}` }],
    ["file.edit", { path: "prices.py", old: OLD, new: NEW }],
  ];
  return { text: calls[step] ? `Step **${step + 1}**.` : `All of it is done, ${word}.`, call: calls[step] };
}

let real;
let browser;
let page;
const options = { skip: !EXE && "there is no harewire.exe yet", timeout: 90_000 };
const prices = () => join(real.folder, "prices.py");

before(async () => {
  if (!EXE) return;
  real = await program(play);
  browser = await edge();
  page = browser.page;
  await page.go(real.url);
  await page.has(".hello", "What should get done?", 20_000);
});
after(async () => {
  await browser?.close();
  await real?.close();
});

async function begin(words) {
  writeFileSync(prices(), `def total(items):\n${OLD}\n`);
  await page.click("button", "New session");
  await page.has(".hello", "What should get done?");
  await say(page, words);
}

test("a whole job by clicks: two questions, a change, and the change taken back", options, async () => {
  assert.doesNotMatch(await page.eval("location.href"), /#/, "the ticket does not stay in the address");
  await begin("mend it, please");
  await page.has(".ask h3", "Run this command?");
  await asked(page);
  await page.has(".ask", "echo please");
  await page.click(".answers button", "Yes, once");
  await page.has(".ask h3", "Change prices.py?");
  await asked(page);
  assert.ok(readFileSync(prices(), "utf8").includes(OLD), "nothing happens before the answer");
  await page.click(".answers button", "Yes, once");
  await page.has(".end", "Finished");
  await page.has(".talk", "All of it is done, please.");
  assert.ok(readFileSync(prices(), "utf8").includes(NEW));
  await page.click("button", "See 1 changed file");
  await page.click("button", "Take back prices.py");
  await page.click("button", "Take it back");
  await page.has(".talk", "You took the changes back");
  assert.ok(readFileSync(prices(), "utf8").includes(OLD));
});

test("no click on an answer is ever lost", options, async () => {
  for (let i = 0; i < 6; i++) {
    await begin(`mend it, number${i}`);
    for (const heading of ["Run this command?", "Change prices.py?"]) {
      await page.has(".ask h3", heading);
      await asked(page);
      await page.click(".answers button", "Yes, once");
      await page.until("!document.querySelector('.ask')", 3000);
    }
    await page.has(".end", "Finished");
  }
});

test("undo takes back what was confirmed, not what came in the meantime", options, async () => {
  await begin("make older");
  await page.has(".ask h3", "Make older.txt?");
  await asked(page);
  await page.click(".answers button", "Yes, for this session");
  await page.has(".end", "Finished");
  await page.click("button", "See 1 changed file");
  await page.click("button", "Take back older.txt");
  // Between the click and the program somebody else gets a newer request done in the same session.
  await page.eval(`(() => {
    const { post, get } = APP.link;
    const session = APP.open.id;
    APP.link.post = async (path, body) => {
      if (path !== "/api/undo") return post(path, body);
      APP.link.post = post;
      await post("/api/say", { session, text: "make newer", model: null, effort: null, check: false });
      for (let state = ""; state !== "done"; ) {
        await new Promise((ok) => setTimeout(ok, 50));
        const { head } = await get("/api/session?id=" + session);
        state = head.requests === 2 ? head.state : "";
      }
      return post(path, body);
    };
  })()`);
  await page.click("button", "Take it back");
  await page.has("body", "Nothing was taken back");
  assert.ok(existsSync(join(real.folder, "older.txt")) && existsSync(join(real.folder, "newer.txt")));
  await page.click("button", "Take back newer.txt");
  await page.click("button", "Take it back");
  await page.has(".talk", "You took the changes back");
  assert.ok(existsSync(join(real.folder, "older.txt")) && !existsSync(join(real.folder, "newer.txt")));
});

test("a file that changed while the question was open is left alone", options, async () => {
  await begin("mend it, whole");
  await page.has(".ask h3", "Run this command?");
  await asked(page);
  await page.click(".answers button", "Yes, once");
  await page.has(".ask h3", "Change prices.py?");
  await asked(page);
  const mine = `${readFileSync(prices(), "utf8")}# mine\n`;
  writeFileSync(prices(), mine);
  await page.click(".answers button", "Yes, once");
  await page.until("!document.querySelector('.ask')", 3000);
  await page.has(".end", "Finished");
  assert.equal(readFileSync(prices(), "utf8"), mine);
});

test("stop, and the session is there again in a window that is loaded anew", options, async () => {
  await begin("count slowly");
  await page.has(".talk", "word word word");
  await page.click("button", "Stop");
  await page.has(".end", /Stopped/);
  await page.reload();
  await page.click(".list button, nav button, aside button", "count slowly");
  await page.has(".end", /Stopped/);
});

test("the program ends, and the page says so and how to go on", options, async () => {
  assert.ok(existsSync(EXE));
  await real.close();
  await page.has("body", /Harewire has ended/, 30_000);
  assert.deepEqual(page.said.filter((line) => !/Failed to load resource/.test(line)), []);
});
