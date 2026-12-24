// Changed files and taking them back, the list of sessions, the look, the first look, and the budget.
import assert from "node:assert/strict";
import { box, browser, focus, say } from "./window.mjs";

const visit = browser();

visit("a change can be taken back, with one more click to be sure", async ({ page, fake }) => {
  await page.click(".row", "Make an English version");
  await page.has(".tool.words", /Changed files\s*1/);
  await page.click(".end .quiet", "See 1 changed file");
  await page.has(".panel", "prices-en.html");
  await page.has(".panel", "+2 −0");
  await page.click(".sure .push", "Take back prices-en.html");
  await page.has(".sure", "This cannot be undone again.");
  assert.deepEqual(fake.asked("/api/undo"), []);
  await page.click(".sure .push", "Keep it");
  await page.click(".sure .push", "Take back prices-en.html");
  await page.click(".sure .main", "Take it back");
  await page.has(".said", "Taken back: prices-en.html");
  assert.deepEqual(fake.asked("/api/undo"), [{ session: "english", request: 1, unsure: false }]);
  await page.has(".talk", "You took the changes back.");
  await page.has(".panel", "Taken back. prices-en.html is as before.");
  await page.has(".strip", "Not checked");
  await page.key("Escape");
  assert.equal(await page.eval("document.querySelector('.panel').hidden"), true);
});

visit("a no comes in the words of the program, and then there is another way", async ({ page, fake }) => {
  await page.click(".row", "Put the opening hours");
  await page.click(".tool.words", "Changed files");
  await page.click(".sure .push", "Take back hours.html");
  await page.click(".sure .main", "Take it back");
  await page.has(
    ".said",
    "nothing was taken back: somebody else changed hours.html in the middle of the work, and that would be lost.",
  );
  assert.match(await page.text(".said"), /say --unsure$/);
  await page.click(".sure .push", "Take it back all the same");
  await page.click(".sure .main", "Take it back");
  await page.has(".said", "Taken back: hours.html");
  assert.deepEqual(
    fake.asked("/api/undo").map((b) => [b.request, b.unsure]),
    [[1, false], [1, true]],
  );
});

visit("files that somebody else may have changed stand apart", async ({ page, fake }) => {
  await page.click(".row", "The date on the invoice");
  await page.click(".tool.words", "Changed files");
  await page.has(".panel h4", "Not certain who changed these");
  await page.click("[data-undo=plain]", "Take back pdf.py");
  await page.click(".sure .main", "Take it back");
  await page.has(".said", "Taken back: pdf.py");
  await page.has(".panel", "notes.txt");
  assert.deepEqual(fake.asked("/api/undo"), [{ session: "pdf", request: 1, unsure: false }]);
});

visit("while it works nothing can be taken back", async ({ page }) => {
  await say(page, "edit");
  await page.until("document.querySelector('.ask')");
  await page.wait(430);
  await page.key("y", { alt: true });
  await page.has(".end", "Finished");
  await page.click(".tool.words", "Changed files");
  await page.has(".panel", "Take back budget.csv");
  await say(page, "slow");
  await page.has(".panel", "Can be taken back when the work is done.");
  assert.equal(await page.count("[data-undo]"), 0);
});

visit("the list: days, numbers, marks and search", async ({ page, fake }) => {
  // Just after midnight even the newest stored session is from yesterday.
  fake.change(fake.sessions.get("terminal"), { ts: Date.now() });
  await page.has(".runs", "Today");
  assert.equal(await page.count(".row"), 9);
  const row = await page.eval("document.querySelector('[data-id=english]').innerText.replace(/\\s+/g, ' ')");
  assert.match(
    row,
    /^9 Make an English version of prices\.html\. Keep the prices\. Done, checks passed \d\d:\d\d$/,
  );
  await page.key("k", { ctrl: true });
  await page.type("kiln");
  await page.wait(30);
  assert.equal(await page.count(".row"), 2);
  await page.key("ArrowDown");
  await page.key("Enter");
  await page.has(".end", "checks passed");
  await page.click(".find input");
  await page.key("Escape");
  assert.equal(await page.count(".row"), 9);
  await page.key("k", { ctrl: true });
  await page.type("#1");
  await page.wait(30);
  assert.equal(await page.text(".row b"), "Make a copy of the shop folder before the update.");
  await page.type("23456");
  await page.has(".runs", "No session with “#123456”.");
});

visit(
  "the first look: a question, three ideas, and three promises with the real numbers",
  { first: true, budget: { steps: 40, seconds: 600, tokens: 250_000, usd: null } },
  async ({ page, fake }) => {
    await page.has(".hello", "What should get done?");
    await page.has(".hello", "C:\\work\\vintervik");
    await page.has(".promise", "It stops by itself: after 40 steps, 10 minutes or 250k tokens.");
    assert.equal(await page.count(".promise li"), 3);
    assert.equal(await page.count(".ideas button"), 3);
    await page.click(".ideas button", "What is in this folder?");
    assert.equal(await box(page), "What is in this folder? Tell me in a few sentences.");
    assert.equal(await focus(page), "box");
    assert.deepEqual(fake.asked("/api/say"), []);
    await page.has(".runs", "No sessions yet.");
  },
);

visit("the look is kept, and the scene can be turned off", async ({ page }) => {
  await page.until("document.querySelector('#scene canvas.there')", 9000);
  await page.click("[aria-label=Look]");
  await page.click(".seg label", "Light");
  assert.equal(await page.eval("document.documentElement.dataset.theme"), "light");
  await page.click(".places label", "The mill");
  await page.wait(300);
  await page.reload();
  await page.has(".hello", "What should get done?");
  assert.equal(await page.eval("document.documentElement.dataset.theme"), "light");
  await page.click("[aria-label=Look]");
  assert.equal(await page.eval("document.querySelector('[name=place]:checked').value"), "mill");
  await page.has(".panel", "The sky and the mist");
  await page.click(".switch");
  assert.equal(await page.count("#scene canvas"), 0);
  assert.equal(await page.eval("document.documentElement.dataset.scene"), "off");
  await page.click(".switch");
  await page.until("document.querySelector('#scene canvas.there')", 9000);
  await page.eval("localStorage.clear()");
});

visit("the budget says which limit is the tightest", async ({ page }) => {
  await page.click(".row", "Rename the 240 kiln photos");
  await page.has(".strip", "Budget used up");
  await page.click("[data-part=budget]");
  await page.has(".budget-card", "60 of 60");
  await page.has(".budget-card", "8 min 32 s of 20 min");
  await page.has(".budget-card", "1.3M, no limit");
  await page.has(".budget-card", "$0.0312 of $0.50");
  await page.click(".sheet", "");
  assert.equal(await page.eval("document.querySelector('.budget-card').hidden"), true);
});

visit("another window undoing a request invalidates the open confirmation", async ({ page, fake }) => {
  const s = fake.sessions.get("english");
  await page.click("[data-id=english]");
  await page.click(".end .quiet");
  await page.click("[data-undo=plain]");
  await page.has(".sure", "This cannot be undone");
  const c = s.changes[0];
  c.undone = true;
  c.can = false;
  for (const [kind, data] of [
    ["undo.started", { request: c.request, changes: [{ path: "prices-en.html" }] }],
    ["undo.finished", { request: c.request, ok: true }],
  ]) fake.tell({ type: "event", session: s.id, event: fake.log(s, kind, data) });
  fake.change(s, { ts: Date.now() });
  await page.has(".talk", "You took the changes back");
  await page.wait(100);
  assert.equal(await page.count(".sure .main"), 0);
  await page.has(".panel", "Taken back.");
});

visit("a new request cannot inherit the old undo confirmation", async ({ page, fake }) => {
  const s = fake.sessions.get("english");
  await page.click("[data-id=english]");
  await page.click(".end .quiet");
  await page.click("[data-undo=plain]");
  await page.has(".sure", "This cannot be undone");
  const [c] = s.changes;
  c.can = false;
  const files = [{ ...c.files[0], path: "other.html" }];
  s.changes.unshift({ request: s.seq + 1, asked: "Other", can: true, files, unsure: [] });
  for (const [kind, data] of [
    ["message", { from: "person", task: { goal: "Other" } }],
    ["files.changed", { files }],
  ]) fake.tell({ type: "event", session: s.id, event: fake.log(s, kind, data) });
  await page.has(".panel", "other.html");
  assert.equal(await page.count(".sure .main"), 0);
  await page.has("[data-undo=plain]", "Take back other.html");
});

visit("a delayed refusal cannot offer an override in another session", async ({ page, fake }) => {
  await page.click("[data-id=shared]");
  await page.click(".end .quiet");
  await page.click("[data-undo=plain]");
  fake.delay = 350;
  await page.click(".sure .main");
  fake.delay = 0;
  await page.click("[data-id=english]");
  await page.has(".panel", "prices-en.html");
  await page.wait(500);
  assert.equal(await page.count(".panel .said, [data-undo=unsure]"), 0);
  assert.equal(await page.eval("document.querySelector('[data-undo=plain]').disabled"), false);
});

visit("a busy session refusal is no invitation to undo with unsure", async ({ page, fake }) => {
  await page.click("[data-id=english]");
  await page.click(".end .quiet");
  await page.click("[data-undo=plain]");
  fake.sessions.get("english").head.state = "working";
  await page.click(".sure .main");
  await page.has(".said", "at work");
  fake.sessions.get("english").head.state = "done";
  await page.key("Escape");
  await page.click(".end .quiet");
  await page.has("[data-undo=plain]", "prices-en.html");
  assert.equal(await page.count("[data-undo=unsure]"), 0);
});

visit("a plain undo keeps the remaining uncertain change reachable after closing the panel", async ({ page, fake }) => {
  await page.click("[data-id=pdf]");
  await page.click(".end .quiet");
  await page.click("[data-undo=plain]");
  await page.click(".sure .main");
  await page.has(".said", "Taken back: pdf.py");
  await page.has(".panel", "notes.txt");
  await page.key("Escape");
  await page.wait(100);
  assert.equal(await page.count(".tool.words:not([hidden])[aria-label='Changed files, 1']"), 1);
  await page.click(".tool.words", "Changed files");
  await page.click("[data-undo=unsure]");
  await page.click(".sure .main");
  await page.has(".said", "Taken back: notes.txt");
  assert.deepEqual(fake.asked("/api/undo").at(-1), { session: "pdf", request: 1, unsure: true });
});

visit("the status button follows the current worker even if the words do not change", async ({ page, fake }) => {
  const old = fake.sessions.get("terminal");
  const next = fake.sessions.get("english");
  await page.has("[data-part=answering]", "Working");
  fake.change(old, { state: "done", here: true });
  fake.change(next, { state: "working", limits_used: old.head.limits_used });
  await page.until("document.querySelector('[data-id=english][data-state=working]')");
  await page.click("[data-part=answering]");
  assert.equal(await page.eval("APP.open.id"), "english");
});

visit("the open budget shows new token counts even when the percentage is unchanged", async ({ page, fake }) => {
  const s = fake.sessions.get("english");
  await page.click("[data-id=english]");
  await page.has(".end", "checks passed");
  await page.click("[data-part=budget]");
  const before = await page.text(".budget-card");
  const old = await page.text("[data-part=budget]");
  fake.change(s, { limits_used: { ...s.head.limits_used, tokens: 900000 } });
  await page.until("APP.open.head.limits_used.tokens === 900000");
  await page.wait(120);
  assert.equal(await page.text("[data-part=budget]"), old);
  assert.doesNotMatch(before, /900k/);
  assert.match(await page.text(".budget-card"), /900k/);
});

visit("a later change after confirmation needs its own agreement", async ({ page, fake }) => {
  const s = fake.sessions.get("english");
  const [old] = s.changes;
  await page.click("[data-id=english]");
  await page.click(".end .quiet");
  await page.click("[data-undo=plain]");
  fake.delay = 650;
  await page.click(".sure .main");
  for (let i = 0; !fake.asked("/api/undo").length && i < 50; i++) await page.wait(10);
  assert.equal(fake.asked("/api/undo").length, 1);
  fake.delay = 0;
  old.can = false;
  const files = [{ ...old.files[0], path: "other.html" }];
  const next = { request: s.seq + 1, asked: "Other", can: true, files, unsure: [], undone: false };
  s.changes.unshift(next);
  await page.has("[data-undo=plain]", "Take back other.html");
  assert.match(await page.text(".said"), /another request/);
  assert.deepEqual([old.undone, next.undone], [false, false]);
  assert.equal(await page.count(".sure .main, [data-undo=unsure]"), 0);
  await page.click("[data-undo=plain]");
  await page.has(".sure", "other.html will be as before");
  await page.click(".sure .main");
  await page.has(".said", "Taken back: other.html");
  assert.deepEqual(fake.asked("/api/undo").map(b => b.request), [old.request, next.request]);
  assert.deepEqual([old.undone, next.undone], [false, true]);
});

visit("a session which disappears and returns has a fresh row", async ({ page, fake }) => {
  const s = fake.sessions.get("english");
  await page.has("[data-id=english]", "English");
  fake.sessions.delete(s.id);
  fake.breakNews();
  await page.until("!document.querySelector('[data-id=english]')");
  fake.sessions.set(s.id, s);
  fake.change(s, {});
  await page.click("[data-id=english]");
  await page.has(".end", "checks passed");
  assert.equal(await page.eval("APP.open === APP.sessions.get('english')"), true);
});
