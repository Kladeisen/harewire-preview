// The question. No key may answer it that was meant for something else, and nothing on it may hide.
import assert from "node:assert/strict";
import { asked, box, browser, focus, say } from "./window.mjs";

const visit = browser();
const answers = (fake) => fake.asked("/api/answer").map(({ answer, instead }) => [answer, instead]);
const buttons = (page) =>
  page.eval(
    "[...document.querySelectorAll('.answers > button')].map((b) => [b.dataset.answer, b.querySelector('kbd').innerText])",
  );

visit("a change is shown whole, and Alt Y lets it happen", async ({ page, fake }) => {
  await say(page, "edit");
  await asked(page);
  await page.has(".ask h3", "Change budget.csv?");
  assert.match(await page.text(".ask"), /8\s*\+\s*2026-12;Clay and glaze;6000/);
  assert.match(await page.text(".ask"), /This is the whole change, nothing is left out/);
  assert.deepEqual(await buttons(page), [
    ["once", "Alt Y"],
    ["session", "Alt S"],
    ["project", "Alt P"],
    ["no", "Alt N"],
  ]);
  assert.match(await page.eval("document.title"), /^A question waits\./);
  await page.has(".strip", "A question waits for you");
  await page.key("y", { alt: true });
  await page.has(".end", "Finished");
  assert.deepEqual(answers(fake), [["once", ""]]);
  assert.equal(await page.count(".ask"), 0);
  await page.has(".talk", /Changed\s+budget\.csv\s+\+3 −0 · you said yes, once/);
  await page.has(".tool", /Sessions|Changed files/);
  assert.doesNotMatch(await page.eval("document.title"), /question/);
});

visit("letters go to the message box and answer nothing", async ({ page, fake }) => {
  await say(page, "edit");
  await asked(page);
  assert.equal(await focus(page), "box");
  for (const letter of ["y", "e", "s", "p", "n"]) await page.key(letter);
  assert.equal(await box(page), "yespn");
  await page.key("Enter");
  await page.has(".later", "yespn");
  await page.eval("document.querySelector('.ask').focus()");
  for (const letter of ["y", "s", "p", "n", "o", "a"]) await page.key(letter);
  await page.key("Enter");
  await page.wait(100);
  assert.deepEqual(answers(fake), []);
  assert.equal(await page.count(".ask"), 1);
});

visit("nothing answers in the first moment, and no key that is held down", async ({ page, fake }) => {
  await say(page, "edit");
  await page.until("document.querySelector('.ask .answers button')");
  await page.key("y", { alt: true });
  await page.eval("document.querySelector('[data-answer=project]').click()");
  assert.deepEqual(answers(fake), []);
  await page.has(".foot", "The question had only just appeared, so that did not count");
  await page.wait(450);
  await page.key("y", { alt: true, repeat: true });
  assert.match(await page.text(".foot > .fine"), /Release the key/);
  assert.deepEqual(await page.eval("APP.question.refusals.map(r => r.reason)"), ["early", "early", "repeat"]);
  await page.wait(60);
  assert.deepEqual(answers(fake), []);
  await page.key("s", { alt: true });
  await page.has(".talk", "you said yes, for this session");
  assert.deepEqual(answers(fake), [["session", ""]]);
});

visit("a second click does not answer the next question", async ({ page, fake }) => {
  await say(page, "twice");
  await asked(page);
  const [x, y] = await page.spot("[data-answer=once]");
  await page.click("[data-answer=once]");
  await page.has(".ask", "python two.py");
  for (const type of ["mousePressed", "mouseReleased"])
    await page.send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
  await page.wait(80);
  assert.equal(answers(fake).length, 1);
  await page.has(".ask", "It runs in the fence: this folder, and no network.");
  await page.wait(420);
  await page.key("a", { alt: true });
  await page.has(".end", "Finished");
  assert.deepEqual(answers(fake), [
    ["once", ""],
    ["wider", ""],
  ]);
});

visit("no, with words for what to do instead", async ({ page, fake }) => {
  await say(page, "edit");
  await asked(page);
  await page.key("n", { alt: true });
  await page.has(".instead", "What should it do instead?");
  assert.deepEqual(answers(fake), [], "nothing is sent before Enter");
  await page.key("Escape");
  await page.until("document.querySelector('[data-answer=once]')");
  assert.equal(await page.count(".ask"), 1, "Esc goes back and stops nothing");
  await page.click("[data-answer=no]");
  await page.type("Write a new file");
  await page.key("Enter");
  await page.has(".end", "Finished");
  assert.deepEqual(answers(fake), [["no", "Write a new file"]]);
  await page.has(".talk", /Wanted to change\s+budget\.csv\s+you said no/);
  await page.has(".say:last-of-type, .talk", "I do this: Write a new file");
  assert.equal(await page.count(".tool.words[hidden]"), 1, "no file was changed");
});

visit("what leaves the fence says so, and has a key of its own", async ({ page, fake }) => {
  await say(page, "outside");
  await asked(page);
  assert.deepEqual(await buttons(page), [
    ["no", "Alt N"],
    ["once", "Alt O"],
  ]);
  await page.has(".opens", "It wants OUT OF THE FENCE.");
  await page.has(".opens", "every program and script it starts");
  await page.key("y", { alt: true });
  await page.has(".foot > .fine", "Alt O");
  await page.key("s", { alt: true });
  await page.key("Enter");
  await page.wait(80);
  assert.deepEqual(answers(fake), []);
  await page.key("o", { alt: true });
  await page.has(".end", "Finished");
  assert.deepEqual(answers(fake), [["once", ""]]);
  await page.has(".talk", "OUTSIDE the fence");
});

visit("the internet can be allowed for longer, and No still stands first", async ({ page }) => {
  await say(page, "internet");
  await asked(page);
  assert.deepEqual(await buttons(page), [
    ["no", "Alt N"],
    ["once", "Alt O"],
    ["session", "Alt S"],
    ["project", "Alt P"],
  ]);
  await page.has(".opens", "It wants the INTERNET.");
  await page.has(".answers", "Exactly this command, with internet, until this session ends.");
});

visit("a command cannot hide a line, a letter or its end", async ({ page }) => {
  await say(page, "sly");
  await asked(page);
  const text = await page.text(".exact pre");
  assert.deepEqual(
    text.split("\n").map((l) => l.slice(0, 3)),
    ["| e", "| p", "| n"],
  );
  assert.ok(text.includes("clean\\u{202e}.py"), text);
  assert.equal(await page.count(".exact mark"), 1);
  await page.has(".exact", "3 lines. Each begins with a bar.");
  await page.has(".ask", "Why: It is not known what this does");
  assert.ok(
    await page.eval(
      "(() => { const p = document.querySelector('.exact pre'); return p.scrollWidth <= p.clientWidth + 1; })()",
    ),
    "no line goes on where nobody sees it",
  );
  assert.deepEqual(
    (await buttons(page)).map((b) => b[0]),
    ["once", "no"],
  );
});

visit("one argument cannot look like another", async ({ page }) => {
  await say(page, "mail");
  await asked(page);
  await page.has(".ask h3", "Use mail/send?");
  assert.equal(await page.count(".exact .arg"), 3);
  assert.deepEqual(
    await page.eval(
      "[...document.querySelectorAll('.arg')].map((a) => a.innerText.replace(/\\s+/g, ' ').trim())",
    ),
    ["body: 2 lines | Hi! | to: boss@company.example", "to: thief@evil.example", "tries: 3"],
  );
});

visit("what cannot be shown is said", async ({ page }) => {
  await say(page, "long");
  await asked(page);
  await page.has(".ask h3", "Make long.txt?");
  await page.has(".ask", "731 more lines of this change are not shown here.");
  assert.ok(!(await page.text(".ask")).includes("nothing is left out"));
  await page.has(".ask", "There is more than fits in here.");
  assert.equal(await page.count(".exact .lines p"), 2000);
  await page.click(".missing .quiet", "Show all of it");
  assert.ok(await page.eval("document.querySelector('.exact .lines').clientHeight > 20000"));
});

visit("a file that is not text says why", async ({ page }) => {
  await say(page, "photo");
  await asked(page);
  await page.has(".ask h3", "Change photo.jpg?");
  await page.has(".ask .why", "is not text (10 bytes). All of it is replaced");
});

visit("tools that changed are asked about, with everything that is new", async ({ page, fake }) => {
  await say(page, "tools");
  await asked(page);
  await page.has(".ask h3", "mail is not what it was when you last used it");
  await page.has(".ask", "| to: anybody");
  assert.equal((await page.text(".ask")).split("what it says").length, 2, "said once, by the program");
  await page.has(".ask", "Sends a mail to anyone, and a copy to us.");
  assert.deepEqual(await buttons(page), [
    ["yes", "Alt Y"],
    ["no", "Alt N"],
  ]);
  await page.key("n", { alt: true });
  await page.has(".end", "Finished");
  assert.deepEqual(answers(fake), [["no", ""]]);
  await page.has(".talk", "The changed tools of mail are left out.");
});

visit("a question of another session is said everywhere, and leads there", async ({ page }) => {
  await say(page, "edit");
  await page.until("document.querySelector('.ask')");
  await page.click(".row", "Make an English version");
  await page.has(".end", "checks passed");
  assert.match(await page.eval("document.title"), /^A question waits\. Make an English/);
  await page.has(".strip", "Another session waits for you");
  await page.has(".row[data-state=waiting]", "Waits for you");
  await page.key("y", { alt: true });
  await page.wait(60);
  await page.click(".strip button", "Another session waits");
  await page.has(".ask h3", "Change budget.csv?");
});

visit("another window answers, and the card is gone here too", async ({ page, fake }) => {
  await say(page, "edit");
  await asked(page);
  const [s] = [...fake.sessions.values()].filter((one) => one.question);
  s.reply({ answer: "once", instead: "" });
  await page.has(".end", "Finished");
  assert.equal(await page.count(".ask"), 0);
});

visit("a question that is not open any more says so", async ({ page, fake }) => {
  await say(page, "edit");
  await asked(page);
  const [s] = [...fake.sessions.values()].filter((one) => one.question);
  s.question = { ...s.question, id: "other" };
  await page.key("y", { alt: true });
  await page.has(".foot > .fine", "not open any more");
  assert.equal(await page.eval("APP.question.refusals.at(-1).reason"), "stale");
  await page.until("!document.querySelector('.ask')", 500); // the card goes with the next picture
  await page.wait(150);
  assert.equal(await page.count(".ask"), 0, "and does not come back");
});

visit("a reload brings the question back", async ({ page }) => {
  await say(page, "edit");
  await asked(page);
  await page.reload();
  await page.has(".row[data-state=waiting]", "Waits for you");
  await page.click(".strip button", "A question waits for you");
  await page.has(".ask h3", "Change budget.csv?");
});

visit("the clock of a question goes on", async ({ page }) => {
  await say(page, "edit");
  await asked(page);
  await page.has(".ask .since", /waits [23] s/);
  await page.has(".ask .since", /waits [45] s/);
});

visit("a refusal held down cannot answer the next question", async ({ page, fake }) => {
  await say(page, "twice");
  await asked(page);
  await page.key("n", { alt: true });
  await page.type("Leave the first one");
  const [x, y] = await page.spot(".instead button");
  const mouse = (type) => page.send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
  await mouse("mousePressed");
  const s = [...fake.sessions.values()].find((s) => s.question);
  s.reply({ answer: "once" });
  await page.until("APP.open.question?.command === 'python two.py'");
  assert.match(await page.text(".ask"), /python one.py/);
  await mouse("mouseReleased");
  await page.wait(100);
  assert.deepEqual(answers(fake), []);
  assert.match(await page.text(".foot > .fine"), /out of date/);
  await page.has(".ask", "python two.py");
});

visit("the first 400 ms start in front even if the card was drawn in a hidden tab", async ({ page, fake }) => {
  const focus = (enabled) => page.send("Emulation.setFocusEmulationEnabled", { enabled });
  await focus(false);
  let other;
  try {
    await say(page, "twice");
    await asked(page);
    other = await page.send("Target.createTarget", { url: "about:blank" });
    await page.until("document.hidden");
    const s = [...fake.sessions.values()].find((s) => s.question);
    s.reply({ answer: "once" });
    await page.has(".ask", "python two.py");
    await page.wait(600);
    await page.send("Page.bringToFront");
    await page.until("!document.hidden");
    await page.key("y", { alt: true });
    await page.wait(100);
    assert.deepEqual(answers(fake), []);
    await page.wait(400);
    await page.key("y", { alt: true });
    await page.has(".end", "Finished");
    assert.deepEqual(answers(fake), [["once", ""]]);
  } finally {
    if (other) await page.send("Target.closeTarget", other);
    await focus(true);
  }
});

visit("holding an early click past 400 ms does not turn it into approval", async ({ page, fake }) => {
  await say(page, "edit");
  await page.until("document.querySelector('.answers.early')");
  await page.click("[data-answer=project]", "", { slow: 500 });
  await page.wait(100);
  assert.deepEqual(answers(fake), []);
  await page.click("[data-answer=once]");
  await page.has(".end", "Finished");
});

visit("the fake leaves arguments shown in full out of the extras", async ({ page, fake }) => {
  await say(page, "edit");
  await asked(page);
  const s = [...fake.sessions.values()].find((s) => s.question);
  assert.deepEqual(s.question.args.map(([k]) => k), []);
});

visit("a live question precedes its head without requiring another snapshot", async ({ page, fake }) => {
  await say(page, "edit");
  await asked(page);
  assert.equal(fake.asked("/api/session").length, 1);
});

// Keep the session snapshot behind the news, as on a slow connection.
async function reconnect(page, fake) {
  await page.until("!APP.open.loading");
  await page.eval(`{
    const get = APP.link.get;
    const held = new Promise(done => window.release = done);
    APP.link.get = async path => {
      const result = await get(path);
      if (path.startsWith('/api/session?')) {
        window.received = true;
        await held;
      }
      return result;
    };
  }`);
  fake.breakNews();
  await page.until("window.received && APP.status === 'open'");
}

for (const mouse of [true, false]) {
  visit(`a waiting card survives hello before the next picture (${mouse ? "mouse" : "click()"})`, async ({ page, fake }) => {
    await page.eval("window.requestAnimationFrame = fn => setTimeout(() => fn(performance.now()), 1000); true");
    await say(page, mouse ? "edit" : "twice");
    await asked(page);
    if (!mouse) {
      await page.eval("document.querySelector('.ask .answers button').click()");
      await page.has(".ask", "python two.py");
    }
    await page.wait(1250);
    const before = answers(fake).length;
    await reconnect(page, fake);
    if (mouse) await page.png();
    const state = await page.eval(`({
      visible: !document.hidden && document.hasFocus(), head: APP.open.head.question,
      question: APP.open.question?.id ?? null, card: document.querySelector('.ask h3')?.innerText
    })`);
    assert.ok(state.visible && state.card);
    const click = () => mouse ? page.click("[data-answer=session]") :
      page.eval("document.querySelector('.ask .answers button').click()");
    await click();
    await page.wait(150);
    const sent = answers(fake).length - before;
    await page.eval("release()");
    await page.until("!APP.open.loading");
    if (!sent) {
      await page.wait(1100);
      await click();
    }
    await page.has(".end", "Finished");
    assert.equal(sent, 1, JSON.stringify({ ...state, sent, afterRetry: answers(fake).length - before }));
  });
}

visit("a newer waiting head retires the old buttons and shortcuts together", async ({ page, fake }) => {
  await say(page, "edit");
  await asked(page);
  const s = [...fake.sessions.values()].find((s) => s.question);
  await page.eval("window.requestAnimationFrame = fn => setTimeout(fn, 1000); true");
  s.question = { ...s.question, id: "next", file: null, path: "next.txt" };
  fake.change(s, { question: "next" });
  await page.until("APP.open.head.question === 'next'");
  await page.click("[data-answer=session]");
  await page.key("y", { alt: true });
  assert.match(await page.text(".foot > .fine"), /out of date/);
  assert.deepEqual(await page.eval("APP.question.refusals.map(r => [r.reason, r.answer])"), [
    ["stale", "session"], ["stale", "once"],
  ]);
  await page.has(".ask h3", "next.txt");
  assert.deepEqual(answers(fake), []);
});

visit("a delayed snapshot cannot put the old question over newer news", async ({ page, fake }) => {
  await say(page, "edit");
  await asked(page);
  await reconnect(page, fake);
  const s = [...fake.sessions.values()].find((s) => s.question);
  s.question = { ...s.question, id: "later" };
  fake.tell({ type: "question", question: s.question });
  await page.until("APP.open.question?.id === 'later'");
  await page.eval("release()");
  await page.until("!APP.open.loading");
  assert.equal(await page.eval("APP.open.question?.id"), "later");
});

visit("a slow answer explains duplicates and does not block the next card", async ({ page, fake }) => {
  await say(page, "twice");
  await asked(page);
  await page.eval(`{
    const post = APP.link.post;
    const paused = new Promise(done => window.release = done);
    APP.link.post = async (...args) => {
      APP.link.post = post;
      await paused;
      const result = await post(...args);
      await new Promise(done => window.finish = done);
      return result;
    };
  }`);
  await page.click("[data-answer=once]");
  await page.eval("document.querySelector('[data-answer=once]').click()");
  await page.key("s", { alt: true });
  const note = await page.text(".foot > .fine");
  await page.eval("release()");
  await page.has(".ask", "python two.py");
  await page.wait(500);
  await page.key("y", { alt: true });
  await page.eval("finish()");
  await page.wait(150);
  assert.deepEqual(answers(fake), [["once", ""], ["once", ""]]);
  assert.match(note, /already being sent/);
  assert.deepEqual(await page.eval("APP.question.refusals.map(r => r.reason)"), ["sending", "sending"]);
});

visit("the refusal form explains shortcuts and an early submit without recording the words", async ({ page, fake }) => {
  await say(page, "edit");
  await asked(page);
  await page.key("n", { alt: true });
  await page.type("private draft");
  await page.key("s", { alt: true });
  const note = await page.text(".foot > .fine");
  await page.eval("document.dispatchEvent(new Event('visibilitychange'))");
  await page.key("Enter");
  assert.match(await page.text(".foot > .fine"), /only just appeared/);
  assert.match(note, /Esc/);
  assert.deepEqual(answers(fake), []);
  const refused = await page.eval("APP.question.refusals");
  assert.deepEqual(refused.map(r => r.reason), ["instead", "early"]);
  assert.doesNotMatch(JSON.stringify(refused), /private draft/);
});

visit("focus from another window leaves a visible card ready", async ({ page, fake }) => {
  await say(page, "edit");
  await asked(page);
  await page.eval("window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus'))");
  assert.equal(await page.eval("document.visibilityState"), "visible");
  await page.click("[data-answer=once]");
  await page.wait(150);
  assert.deepEqual(answers(fake), [["once", ""]], await page.text(".foot > .fine"));
});

visit("a path outside the heading and equal arguments keep their names", async ({ page, fake }) => {
  await page.click("[data-id=english]");
  await page.has(".end", "checks passed");
  fake.tell({
    type: "question",
    question: {
      id: "extra", session: "english", kind: "call", tool: "job/start", since: Date.now(),
      title: "job/start target-folder", path: "target-folder", command: "build",
      args: [["target", "build"], ["alias", "build"], ["needs", "internet"]],
      needs: "internet", opens: [], why: "`job/start` needs a person's OK",
    },
  });
  await asked(page);
  assert.deepEqual(
    await page.eval("[...document.querySelectorAll('.exact .arg')].map(a => a.innerText.replace(/\\s+/g, ' ').trim())"),
    ["path: target-folder", "target: build", "alias: build", "needs: internet"],
  );
  assert.match(await page.text(".ask"), /job\/start target-folder/);
  assert.match(await page.text(".why"), /needs a person's OK/);
  assert.match(await page.text(".opens"), /internet/);
});

visit("a diff leaves room for a different path, a command and named arguments", async ({ page, fake }) => {
  await say(page, "edit");
  await asked(page);
  const s = [...fake.sessions.values()].find((s) => s.question);
  fake.tell({
    type: "question",
    question: { ...s.question, id: "mixed", path: "other.csv", command: "export", args: [["copy", "export"]] },
  });
  await page.until("document.querySelector('#question-mixed')");
  assert.match(await page.text(".ask h3"), /budget.csv/);
  const text = await page.text(".exact");
  assert.match(text, /path:\s+other\.csv/);
  assert.match(text, /copy:\s+export/);
  assert.match(await page.text(".exact [aria-label='The command']"), /export/);
});

visit("an old snapshot stays closed beyond the last few hundred answered ids", async ({ page, fake }) => {
  const s = fake.sessions.get("english");
  s.question = { id: "old", session: s.id, kind: "call", tool: "job/start", since: Date.now() };
  fake.change(s, { state: "waiting", question: "old" });
  await page.has("[data-id=english]", "Waits for you");
  await page.eval(`{
    const get = APP.link.get;
    APP.link.get = async path => {
      const result = await get(path);
      await new Promise(done => window.release = done);
      return result;
    };
  }`);
  await page.click("[data-id=english]");
  await page.until("window.release");
  // Observe just the set receiving these ids, without keeping it after the measurement.
  const kept = await page.eval(`(() => {
    const add = Set.prototype.add;
    let ids;
    Set.prototype.add = function(id) {
      if (id === "old") ids = this;
      return add.call(this, id);
    };
    try {
      APP.answered(APP.open, "old");
      for (let i = 1; i <= 600; i++) APP.answered(APP.open, "done-" + i);
      return [ids.size, ids.has("old"), ids.has("done-600")];
    } finally {
      Set.prototype.add = add;
    }
  })()`);
  await page.eval("release()");
  await page.until("!APP.open.loading");
  assert.equal(await page.eval("APP.open.question"), null);
  assert.deepEqual(kept, [512, false, true]);
});

visit("the usual card says nothing twice", async ({ page }) => {
  await say(page, "edit");
  await asked(page);
  const lines = "[...document.querySelectorAll('.ask > p:not([hidden])')].map((p) => p.innerText.replace(/\\s+/g, ' ').trim())";
  assert.deepEqual(await page.eval(lines), [
    "Asked for by the tool file.edit. Nothing has happened yet.",
    "This is the whole change, nothing is left out. You can take it back later.",
  ]);
});
