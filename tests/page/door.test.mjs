// Coming in, staying in touch, and what the page says when the program is gone.
import assert from "node:assert/strict";
import { browser, say, box } from "./window.mjs";

const visit = browser();

visit("the ticket leaves the address at once, and a reload needs none", async ({ page, fake }) => {
  assert.equal(await page.eval("location.hash + location.href.includes('#')"), "false");
  assert.equal(await page.eval("sessionStorage.getItem('harewire.key').length > 20"), true);
  await page.reload();
  await page.has(".hello", "What should get done?");
  assert.equal(fake.listeners.size, 1);
});

visit(
  "an address that was used before says so, and a new ticket lets it in",
  { open: false },
  async ({ page, fake }) => {
    const address = fake.address();
    await page.go(address);
    await page.has(".hello", "What should get done?");
    await page.eval("sessionStorage.clear()");
    await page.go(address);
    await page.has(".lost", "works only once");
    await page.eval(`location.hash = ${JSON.stringify(new URL(fake.address()).hash)}`);
    await page.has(".hello", "What should get done?");
    assert.equal(await page.eval("document.querySelector('.lost').hidden"), true);
    await page.eval("sessionStorage.clear()");
    await page.go(address.split("#")[0]);
    await page.has(".lost", "Press Enter in the terminal");
  },
);

visit("the news break off and come again, and nothing shows twice", { pace: 12 }, async ({ page, fake }) => {
  await say(page, "markdown");
  await page.has(".writes", "November cost");
  fake.breakNews();
  await page.wait(60);
  fake.breakNews();
  await page.has(".end", "Finished, not checked", 15000);
  assert.equal(await page.count(".you"), 1);
  assert.equal(await page.count(".say"), 1);
  assert.equal(await page.count(".act"), 2);
  assert.equal(await page.count(".say table"), 1);
  assert.equal(await page.eval("document.querySelector('.lost').hidden"), true);
});

visit(
  "the program ends: the page says how to start it again, and keeps what was written",
  async ({ page, fake }) => {
    await page.click(".row", "Make an English version");
    await page.has(".end", "checks passed");
    await page.click("#box");
    await page.type("Now in Norwegian");
    await fake.die();
    const words = await page.has(".lost", "Harewire has ended.");
    assert.match(words, /Start it again with:\s*harewire app/);
    assert.equal(await page.eval("document.querySelector('[data-go=send]').disabled"), true);
    await page.has(".strip", "Harewire has ended");
    await page.key("Enter");
    assert.equal(await box(page), "Now in Norwegian");
    await page.has(".foot > .fine", "nothing was sent");
    await fake.again();
    await page.until("document.querySelector('.lost').hidden", 20000);
    await page.key("Enter");
    await page.has(".talk", "You wrote: Now in Norwegian", 9000);
  },
);

visit("a late no to a request without the new key does not throw the new key away", async ({ page, fake }) => {
  // The door is slow, and the no to what was asked meanwhile is slower still.
  await page.eval(`(() => {
    const [real, late] = [fetch, (ms) => new Promise((ok) => setTimeout(ok, ms))];
    self.answers = [];
    self.fetch = async (path, options) => {
      const answer = await real(path, options);
      if (!options.headers.Authorization) await late(path === "/api/enter" ? 400 : 600);
      answers.push(answer.status);
      return answer;
    };
  })()`);
  await page.eval(`location.hash = ${JSON.stringify(new URL(fake.address()).hash)}`);
  await page.until("answers.includes(401)");
  await page.wait(100);
  assert.equal(await page.eval("document.querySelector('.lost').hidden"), true);
  assert.equal(await page.eval("sessionStorage.getItem('harewire.key').length > 20"), true);
});

visit("a key that is refused is said in words", async ({ page, fake }) => {
  fake.forgetKeys();
  fake.breakNews();
  await page.has(".lost", "not let in any more");
  assert.equal(await page.eval("sessionStorage.getItem('harewire.key')"), null);
  await page.wait(700);
  assert.equal(fake.listeners.size, 0);
});

visit("a stream that is silent for too long is not trusted", async ({ page, fake }) => {
  assert.equal(fake.connections(), 1);
  await page.eval("Date.now = ((now) => () => now() + 30000)(Date.now)");
  for (let i = 0; i < 80 && fake.connections() === 1; i++) await page.wait(100);
  assert.equal(fake.connections(), 2);
  await page.has(".hello", "What should get done?");
});

visit(
  "when the program ends in the middle of the work, nothing claims that it goes on",
  async ({ page, fake }) => {
    await say(page, "quiet");
    await page.has(".runs-now", "Waits for the model");
    await page.has(".strip", "Working");
    await fake.die();
    await page.has(".strip", "Harewire has ended");
    await page.wait(200);
    assert.equal(await page.count(".runs-now"), 0);
    assert.doesNotMatch(await page.text(".strip"), /Working|Budget|question/i);
    assert.doesNotMatch(await page.text("#app"), /Working/, "neither the list nor the mark at the top");
  },
);

visit("a question cannot be answered when nobody is there, and the card says so", async ({ page, fake }) => {
  await say(page, "edit");
  await page.until("document.querySelector('.ask .answers button')");
  await fake.die();
  await page.has(".ask .answers", "Harewire has ended");
  assert.equal(await page.count(".ask .answers button"), 0);
  assert.equal(await page.text(".ask .since"), "");
  assert.match(await page.eval("document.querySelector('#box').placeholder"), /^Harewire is not there/);
  assert.doesNotMatch(await page.eval("document.title"), /question/);
});

visit("a broken reply after the log write does not promise nothing was sent", async ({ page, fake }) => {
  await page.eval(`{
    const request = window.fetch;
    window.fetch = async (...args) => {
      const response = await request(...args);
      if (args[0] === "/api/say") throw new TypeError("lost the response");
      return response;
    };
  }`);
  await say(page, "Remember this");
  await page.has(".row", "Remember this");
  const words = await page.has(".foot .bad", /./);
  assert.doesNotMatch(words, /nothing was sent/i);
  assert.match(words, /before you try again/);
  assert.equal(await box(page), "Remember this");
  assert.equal(fake.asked("/api/say").length, 1);
});

visit("a tool in progress becomes unknown when the program ends", async ({ page, fake }) => {
  fake.change(fake.sessions.get("copy"), { state: "working" });
  await page.click("[data-id=copy]");
  await page.has(".runs-now", "robocopy");
  await fake.die();
  await page.has(".strip", "Harewire has ended");
  assert.equal(await page.count(".runs-now"), 0);
  await page.has(".act", "nobody knows whether it happened");
});

visit("without a ticket the model button cannot open an empty broken dialog", { open: false }, async ({ page, fake }) => {
  await page.go(fake.address().split("#")[0]);
  await page.has(".lost", "no ticket");
  await page.eval("document.querySelector('[data-pick=model]').click()");
  assert.equal(await page.eval("document.querySelector('.chooser').hidden"), true);
});
