// The message box: which model, how hard it thinks, words that wait, and drafts.
import assert from "node:assert/strict";
import { box, browser, focus, say } from "./window.mjs";

const visit = browser();
const pick = (page) => page.text("[data-pick=model]").then((t) => t.trim());
const effort = (page) =>
  page.eval("document.querySelector('[data-pick=effort]')?.selectedOptions[0].text ?? null");
const setEffort = (page, value) =>
  page.eval(
    `(() => { const s = document.querySelector("[data-pick=effort]"); s.value = "${value}"; s.dispatchEvent(new Event("change")); })()`,
  );
const choose = async (page, words) => {
  await page.click("[data-pick=model]");
  await page.type(words);
  await page.wait(40);
  await page.key("Enter");
};

visit("the list of models: the project's own first, then all others by place", async ({ page }) => {
  assert.equal(await pick(page), "DeepSeek V4.1 Flash");
  await page.click("[data-pick=model]");
  assert.deepEqual(
    await page.eval("[...document.querySelectorAll('.options h2, .options h3')].map((e) => e.innerText)"),
    ["In this project", "OpenCode Go", "This PC", "CommandCode", "All others", "OpenCode Go", "Many Models"],
  );
  assert.equal(await page.count(".option"), 96);
  assert.equal(await page.text(".option[aria-selected=true] b"), "DeepSeek V4.1 Flash");
  await page.has(".options", "harewire key COMMANDCODE_KEY");
  await page.type("qwen");
  await page.wait(40);
  assert.deepEqual(await page.eval("[...document.querySelectorAll('.option b')].map((e) => e.innerText)"), [
    "Qwen 3 8B",
    "Qwen3.8 Max",
  ]);
  await page.key("ArrowDown");
  await page.key("Enter");
  assert.equal(await pick(page), "Qwen3.8 Max");
  assert.equal(await page.eval("document.querySelector('.chooser').hidden"), true);
  assert.equal(await page.eval("document.activeElement.dataset.pick"), "model");
  await page.has(".foot > .fine", "$2 in and $6 out per million tokens. Room for 1M tokens.");
});

visit("a model without a key can be seen and not used", async ({ page, fake }) => {
  await page.click("[data-pick=model]");
  await page.type("sonnet");
  await page.wait(40);
  await page.click(".option", "Claude Sonnet 5.5");
  await page.has(".chooser > .fine", "harewire key COMMANDCODE_KEY");
  assert.equal(await page.eval("document.querySelector('.chooser').hidden"), false);
  assert.ok(!(await page.eval("document.body.innerHTML")).includes('type="password"'));
  await page.key("Escape");
  assert.equal(await pick(page), "DeepSeek V4.1 Flash");
  fake.tell({
    type: "models",
    models: fake.state.models.map((m) => ({ ...m, ready: true })),
    models_note: "Prices are of today.",
  });
  await page.wait(60);
  await choose(page, "sonnet");
  assert.equal(await pick(page), "Claude Sonnet 5.5");
});

visit(
  "the levels are those of the model, and a missing one becomes the next weaker",
  async ({ page, fake }) => {
    assert.deepEqual(
      await page.eval("[...document.querySelector('[data-pick=effort]').options].map((o) => o.text)"),
      ["Default effort", "Low effort", "High effort", "Max effort"],
    );
    await setEffort(page, "max");
    await choose(page, "qwen3.8");
    assert.equal(await effort(page), "Extra high effort");
    await page.has(".foot > .fine", "Max effort is not there, so it uses extra high effort.");
    await choose(page, "mimo");
    assert.equal(await effort(page), null, "a model without levels has no menu for them");
    await page.has(".foot > .fine", "Extra high effort is not there, so it uses what the model decides.");
    await choose(page, "glm");
    await setEffort(page, "high");
    await say(page, "Hello");
    await page.has(".end", "Finished");
    assert.deepEqual(fake.asked("/api/say")[0], {
      session: null,
      text: "Hello",
      model: "go/glm-5.4",
      effort: "high",
      check: false,
    });
    assert.equal(await pick(page), "GLM-5.4");
    assert.equal(await effort(page), "High effort");
    await page.key("Escape");
    await page.click(".new");
    assert.equal(await pick(page), "DeepSeek V4.1 Flash", "a new session begins with the usual model");
  },
);

visit("who chooses nothing sends nothing", async ({ page, fake }) => {
  await say(page, "Hello");
  await page.has(".end", "Finished");
  await say(page, "And again");
  await page.until("document.querySelectorAll('.end').length === 2");
  const [one, two] = fake.asked("/api/say");
  assert.deepEqual([one.model, one.effort, two.model, two.effort], [null, null, null, null]);
  assert.equal(two.session, [...fake.sessions.keys()].at(-1));
});

visit("no checks in the project, no menu for them", { checks: [] }, async ({ page }) => {
  assert.equal(await page.count("[data-pick=check]"), 0);
});

visit(
  "words written while it works wait, can be taken back, and go when it is done",
  { pace: 8 },
  async ({ page, fake }) => {
    await say(page, "markdown");
    await page.has(".writes", "November");
    await page.type("First");
    await page.has(".go", "Send when done");
    await page.key("Enter");
    await say(page, "Second");
    await page.has(".later", "First\nSecond");
    await page.click(".later .quiet", "Take it back");
    assert.equal(await box(page), "First\nSecond");
    assert.equal(await page.count(".later"), 0);
    await page.key("Enter");
    await page.has(".later", "First\nSecond");
    await page.has(".talk", "You wrote: First", 15000);
    assert.equal(fake.asked("/api/say").length, 2);
    assert.equal(await page.count(".later"), 0);
  },
);

visit("after a stop the words that waited come back and are not sent", async ({ page, fake }) => {
  await say(page, "slow");
  await page.has(".writes", "word3");
  await say(page, "And then this");
  await page.has(".later", "And then this");
  await page.click("[data-go=stop]");
  await page.has(".end", "Stopped by you");
  assert.equal(await box(page), "And then this");
  await page.has(".foot > .fine", "your words were not sent");
  assert.equal(fake.asked("/api/say").length, 1);
});

visit("Esc stops the work, but closes first what is open", async ({ page, fake }) => {
  await say(page, "slow");
  await page.has(".writes", "word3");
  await page.click("[data-pick=model]");
  await page.key("Escape");
  await page.click("[data-part=budget]");
  await page.has(".budget-card", "of 60");
  await page.key("Escape");
  assert.equal(fake.asked("/api/stop").length, 0);
  await page.key("Escape");
  await page.has(".end", "Stopped by you");
});

visit("every session keeps its own words and choices", async ({ page }) => {
  await page.type("For a new session");
  await page.click(".row", "Make an English version");
  await page.has(".end", "checks passed");
  assert.equal(await box(page), "");
  await page.type("For the English one");
  await choose(page, "mimo");
  await page.click(".row", "Why is the web shop");
  await page.has(".end", "It did not work");
  assert.equal(await box(page), "");
  assert.equal(await pick(page), "DeepSeek V4.1 Flash");
  await page.click(".row", "Make an English version");
  assert.equal(await box(page), "For the English one");
  assert.equal(await pick(page), "MiMo-V2.6-Flash");
  await page.click(".new");
  assert.equal(await box(page), "For a new session");
  assert.equal(await focus(page), "box");
});

visit("a no of the program keeps the words in the box", async ({ page, fake }) => {
  fake.state.models.find((m) => m.name === "go").ready = false;
  fake.state.models.find((m) => m.name === "go").key = "OPENCODE_KEY";
  await say(page, "Hello");
  await page.has(".foot > .fine.bad", "harewire key OPENCODE_KEY");
  assert.equal(await box(page), "Hello");
  assert.equal(await page.eval("document.querySelector('#box').readOnly"), false);
});

visit("Shift Enter makes a line, and a long message is sent as it is", async ({ page, fake }) => {
  await page.type("one");
  await page.key("Enter", { shift: true });
  await page.type("two  ");
  await page.key("Enter");
  await page.has(".end", "Finished");
  assert.equal(fake.asked("/api/say")[0].text, "one\ntwo");
  assert.equal(await page.text(".you p"), "one\ntwo");
});

visit("a slow answer is waited for, and nothing is sent twice", async ({ page, fake }) => {
  fake.delay = 700;
  await say(page, "Hello");
  await page.key("Enter");
  await page.has(".foot > .fine", "Sending");
  await page.has(".end", "Finished");
  assert.equal(fake.asked("/api/say").length, 1);
  assert.equal(await box(page), "");
});

visit("a request that ended before it was in the log is told", async ({ page, fake }) => {
  fake.tell({ type: "trouble", session: null, text: "The plugin `mail` did not start: no such file" });
  await page.has(".foot > .fine.bad", "The plugin mail did not start");
  assert.equal(await page.text(".foot > .fine.bad code"), "mail");
  await say(page, "Hello");
  await page.has(".end", "Finished");
  fake.tell({ type: "trouble", session: [...fake.sessions.keys()].at(-1), text: "it ended too early" });
  await page.has(".talk .bad-side", "it ended too early");
});

visit("identical pickers still belong to different drafts", async ({ page, fake }) => {
  await page.click("[data-id=english]");
  await page.has(".end", "checks passed");
  await setEffort(page, "high");
  await page.eval(`(() => {
    const s = document.querySelector("[data-pick=check]");
    s.value = "yes";
    s.dispatchEvent(new Event("change"));
  })()`);
  await say(page, "Next");
  await page.has(".talk", "You wrote: Next");
  const [sent] = fake.asked("/api/say");
  assert.deepEqual([sent.session, sent.effort, sent.check], ["english", "high", true]);
  await page.click(".new");
  assert.equal(await effort(page), "Default effort");
});

visit("identical stop buttons stop the open session", async ({ page, fake }) => {
  for (const id of ["english", "pdf"]) fake.change(fake.sessions.get(id), { state: "working" });
  await page.click("[data-id=english][data-state=working]");
  await page.click("[data-id=pdf][data-state=working]");
  await page.click("[data-go=stop]");
  assert.deepEqual(fake.asked("/api/stop"), [{ session: "pdf" }]);
});

visit("one send cannot unlock another draft or send it twice", async ({ page, fake }) => {
  await page.eval(`{
    const post = APP.link.post;
    APP.link.post = async (path, body) => {
      const result = await post(path, body);
      if (body.session === "english") await new Promise(done => self.release = done);
      return result;
    };
  }`);
  await page.click("[data-id=english]");
  await say(page, "First draft");
  await page.until("self.release");
  await page.click("[data-id=pdf]");
  await say(page, "Other draft");
  await page.until("!document.querySelector('#box').readOnly");
  await page.click("[data-id=english]");
  const locked = await page.eval("document.querySelector('#box').readOnly");
  await page.key("Enter");
  await page.eval("release()");
  await page.until("!document.querySelector('#box').value");
  assert.equal(locked, true);
  assert.deepEqual(fake.asked("/api/say").map((m) => m.text), ["First draft", "Other draft"]);
});

visit("a queued message refused with 409 stays with its draft after another window finishes", async ({ page, fake }) => {
  const s = fake.sessions.get("english");
  fake.change(s, { state: "working" });
  await page.click("[data-id=english][data-state=working]");
  await say(page, "Queued");
  await page.has(".later", "Queued");
  await page.type("Still writing");
  fake.change(s, { state: "done" });
  fake.change(s, { state: "working", requests: 2 });
  await page.until("!document.querySelector('.later')");
  for (let i = 0; i < 40 && !fake.asked("/api/say").length; i++) await page.wait(10);
  fake.change(s, { state: "done" });
  await page.wait(450);
  assert.equal(fake.asked("/api/say").length, 1);
  assert.equal(await box(page), "Queued\nStill writing");
});

visit("a background send finishing does not pull focus out of another session", async ({ page }) => {
  await page.eval(`{
    const post = APP.link.post;
    APP.link.post = async (...args) => {
      const result = await post(...args);
      await new Promise(done => self.release = done);
      return result;
    };
  }`);
  await page.click("[data-id=english]");
  await say(page, "A message");
  await page.until("self.release");
  await page.until("document.querySelectorAll('.end').length === 2");
  await page.click("[data-id=pdf]");
  await page.has(".end", "Not done");
  await page.key("k", { ctrl: true });
  await page.eval("release()");
  await page.until("APP.sessions.get('english').draft === ''");
  assert.equal(await page.eval("document.activeElement === APP.list.find"), true);
});

visit("what is typed is not sent to a spell checker", async ({ page }) => {
  await page.has(".hello", "What should get done?");
  const box = "document.querySelector('#box')";
  assert.deepEqual(await page.eval(`[${box}.spellcheck, ${box}.getAttribute("writingsuggestions")]`), [false, "false"]);
});
