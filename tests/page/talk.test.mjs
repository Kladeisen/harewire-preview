// The talk: an answer as it arrives, the work in lines, how it ended, and very much of all that.
import assert from "node:assert/strict";
import { browser, box, say } from "./window.mjs";

const visit = browser();

visit("an answer arrives word by word and ends as Markdown", { pace: 6 }, async ({ page }) => {
  await say(page, "markdown");
  await page.has(".runs-now", "Thinks");
  await page.click(".runs-now summary");
  await page.has(".runs-now pre", "The person wants to know about the money.");
  await page.has(".writes", "Where the money went");
  assert.equal(await page.count(".writes h4"), 1, "a heading is one while it is written");
  await page.until("document.querySelector('.writes table')");
  await page.has(".end", "Finished, not checked", 15000);
  assert.equal(await page.count(".writes"), 0);
  assert.equal(await page.count(".say"), 1);
  assert.deepEqual(
    await page.eval(
      "['h4', 'table', 'ol > li', 'ul > li', '.code pre', 'blockquote', 'a', 'strong', 'em'].map((s) => document.querySelectorAll('.say ' + s).length)",
    ),
    [1, 1, 3, 2, 1, 1, 2, 2, 1],
  );
  assert.equal(
    await page.eval("getComputedStyle(document.querySelector('.say td:last-child')).textAlign"),
    "right",
  );
  assert.deepEqual(
    await page.eval(
      "[...document.querySelectorAll('.say a')].map((a) => [a.href, a.rel, a.target, a.innerText.trim()])",
    ),
    [
      [
        "https://example.com/guide/money?from=november",
        "noopener noreferrer",
        "_blank",
        "the guide example.com/guide/money?from=november",
      ],
      ["https://example.com/kiln", "noopener noreferrer", "_blank", "example.com/kiln"],
    ],
  );
  assert.deepEqual(
    await page.eval(
      "[...document.querySelectorAll('.act summary')].map((s) => s.innerText.replace(/\\s+/g, ' ').trim())",
    ),
    ["Looked into the folder 3 lines", "Read bank-2026-11.csv 42 lines"],
  );
  assert.match(await page.text(".end"), /2 steps · [\d.]+ s · \$0\.00\d\d/);
});

visit(
  "nothing is drawn before the session is there, so no line jumps away under the mouse",
  async ({ page, fake }) => {
    await page.eval(`(() => {
    self.came = [];
    new MutationObserver((all) => all.forEach((m) => m.addedNodes.forEach((n) => n.classList?.contains("item") && came.push(n.classList[0])))).observe(document.querySelector(".talk"), { childList: true, subtree: true });
  })()`);
    fake.delay = 300; // the news are faster than the session itself
    await say(page, "quiet");
    await page.has(".runs-now", "Waits for the model");
    assert.equal((await page.eval("came"))[0], "you");
  },
);

visit("a model that does not say what it thinks: that is said", async ({ page }) => {
  await say(page, "quiet");
  await page.has(".runs-now", "Waits for the model");
  await page.click(".runs-now summary");
  await page.has(".runs-now pre", "It does not say what it thinks.", 1000);
});

visit("a button copies the code, letter by letter", async ({ page, fake }) => {
  await page.send("Browser.grantPermissions", {
    origin: `http://127.0.0.1:${fake.port}`,
    permissions: ["clipboardReadWrite", "clipboardSanitizedWrite"],
  });
  await say(page, "markdown");
  await page.has(".end", "Finished", 15000);
  await page.click(".code .copy");
  await page.has(".code .copy", "Copied");
  assert.equal(
    await page.eval("navigator.clipboard.readText().then((t) => t.replaceAll('\\r\\n', '\\n'))"),
    "def total(lines):\n    # add first, round once\n    return round(sum(line.price for line in lines), 2)",
  );
});

visit("what a model writes makes no elements, and hides nothing", async ({ page }) => {
  await say(page, "evil");
  await page.has(".end", "Finished");
  assert.equal(await page.count(".say img, .say script"), 0);
  assert.notEqual(await page.eval("document.title"), "owned");
  const text = await page.text(".say");
  assert.ok(
    text.includes("<img src=x onerror=") &&
      text.includes("abc\\u{202e}dcb") &&
      text.includes("rm\\u{200b} -rf"),
    text,
  );
  assert.deepEqual(
    await page.eval("[...document.querySelectorAll('.say a')].map((a) => [a.href, a.innerText.trim()])"),
    [["https://evil.example/bank.example", "your bank evil.example/bank.example"]],
  );
  // The page behind it gets neither a hold on this window nor its address.
  assert.deepEqual(await page.eval("[...document.querySelectorAll('.say a')].map((a) => [a.target, a.rel])"), [
    ["_blank", "noopener noreferrer"],
  ]);
});

visit("words that are void after a break do not stay", async ({ page }) => {
  await say(page, "retry");
  await page.has(".writes", "These words are void.");
  await page.has(".end", "Finished");
  assert.equal(await page.text(".say"), "These words count.");
  assert.equal(await page.count(".say"), 1);
});

visit("refusals, notes and files that cannot come back are said", async ({ page }) => {
  await say(page, "denied");
  await page.has(".end", "Finished");
  const text = await page.text(".talk");
  assert.match(text, /Wanted to run\s+type C:\\secret\.txt\s+refused: shell is not granted/);
  assert.match(text, /HTTP 503, upstream is overloaded/);
  assert.match(text, /video\.mp4 is too big to be remembered/);
  assert.ok(!text.includes("node_modules"));
});

visit("a check that fails, sends it back and fails again", async ({ page }) => {
  await say(page, "broken");
  await page.has(".end", "Not done, the check fails");
  const text = await page.text(".talk");
  assert.match(text, /Check failed\s+python test\.py\s+1 of 6 failed/);
  assert.match(text, /The check failed, so it goes back to work/);
  assert.match(text, /still fails after 2 tries/);
  await page.has(".strip", "Check failed");
  await page.click(".act summary", "Check failed");
  await page.has(".act details[open] pre", "wanted  Invoice, 24.12.2026");
});

visit("with a check the end says that it passed", async ({ page, fake }) => {
  await page.eval(
    "(() => { const s = document.querySelector('[data-pick=check]'); s.value = 'yes'; s.dispatchEvent(new Event('change')); })()",
  );
  await say(page, "Hello");
  await page.has(".end", "Done, checks passed");
  await page.has(".strip", "Checks passed");
  assert.equal(fake.asked("/api/say")[0].check, true);
});

visit("the provider is away, and the budget is used up", async ({ page, fake }) => {
  await say(page, "away");
  await page.has(".end", "It did not work");
  await page.has(".talk", "HTTP 503 from OpenCode Go");
  await page.click(".next .push", "Go on");
  await page.has(".talk", "It went on from here.");
  assert.equal(fake.asked("/api/resume").length, 1);
  await page.click(".new");
  await say(page, "spent");
  await page.has(".end", "Stopped, budget used up");
  await page.has(".strip", "Budget used up");
  await page.click(".next .push", "Go on with a new budget");
  assert.equal(await box(page), "Go on where you stopped.");
});

visit("a session that was cut off can go on", async ({ page, fake }) => {
  await page.click(".row", "Make a copy of the shop");
  await page.has(".talk", "This session was cut off.");
  await page.click(".next .push", "Go on");
  await page.has(".talk", "The copy is complete.");
  assert.deepEqual(fake.asked("/api/resume"), [{ session: "copy", model: null, effort: null }]);
  await page.until("!document.querySelector('.talk').innerText.includes('was cut off')");
});

visit("2,500 lines open quickly, and the older ones on request", async ({ page }) => {
  const start = Date.now();
  await page.click(".row", "Read all notes");
  await page.has(".end", "Finished");
  const ms = Date.now() - start;
  assert.ok(ms < 1500, `it took ${ms} ms`);
  assert.equal(await page.count(".items > .item"), 300);
  await page.eval("document.querySelector('.talk').scrollTop = 0");
  const first = await page.eval("document.querySelector('.items > .item').innerText");
  await page.click(".earlier");
  assert.equal(await page.count(".items > .item"), 600);
  const moved = await page.eval(
    `(() => { const n = [...document.querySelectorAll('.items > .item')].find((i) => i.innerText === ${JSON.stringify(first)}); return n.getBoundingClientRect().top; })()`,
  );
  assert.ok(moved > 0 && moved < 200, `what was read stays in view: ${moved}`);
});

visit("5,000 events while it works do not hold up the page", async ({ page }) => {
  await page.eval(
    "self.longest = 0; new PerformanceObserver((l) => l.getEntries().forEach((e) => (longest = Math.max(longest, e.duration)))).observe({ type: 'longtask', buffered: false })",
  );
  await say(page, "flood");
  await page.has(".end", "Finished", 20000);
  assert.ok((await page.count(".items > .item")) <= 900);
  const longest = await page.eval("longest");
  assert.ok(longest < 400, `the page stood still for ${longest} ms`);
  await page.has(".say", "All of them are read.");
});

visit("a very long output opens at once and says what is missing", async ({ page }) => {
  await page.click(".row", "Show me the whole log");
  await page.has(".end", "checks passed");
  const start = Date.now();
  await page.click(".act summary", "type kiln.log");
  await page.has(".act details[open]", "its middle is left out");
  assert.ok(Date.now() - start < 700);
});

visit(
  "a slow click counts while words arrive, and what is open stays open",
  { pace: 10 },
  async ({ page }) => {
    await say(page, "markdown");
    await page.has(".writes", "November cost");
    await page.click(".act summary", "Read", { slow: 350 });
    assert.equal(await page.count(".act details[open]"), 1);
    await page.has(".end", "Finished", 15000);
    assert.equal(await page.count(".act details[open]"), 1);
  },
);

visit("whoever reads further up is left there", { pace: 5 }, async ({ page }) => {
  await page.click(".row", "Show me the whole log");
  await page.has(".end", "checks passed");
  await page.size(1440, 500);
  await say(page, "markdown");
  await page.has(".writes", "November cost");
  await page.eval("document.querySelector('.talk').scrollTop = 40");
  await page.wait(400);
  assert.equal(await page.eval("document.querySelector('.talk').scrollTop"), 40);
  await page.click(".newest .push");
  await page.wait(100);
  assert.ok(
    await page.eval(
      "(() => { const t = document.querySelector('.talk'); return t.scrollHeight - t.scrollTop - t.clientHeight < 60; })()",
    ),
  );
  await page.size(1440, 900);
});

visit("a session of another program can only be watched", async ({ page }) => {
  await page.click(".row", "Tidy up the old invoices");
  await page.has(".say", "I look at the invoices.");
  assert.match(
    await page.eval("document.querySelector('#box').placeholder"),
    /Another program works on this session/,
  );
  assert.equal(await page.count("[data-go=stop]"), 0);
  await page.type("Hello");
  await page.key("Enter");
  await page.has(".foot > .fine", "only watch");
});

visit(
  "what another program does comes with the news, and nothing is fetched again for it",
  async ({ page, fake }) => {
    await page.click(".row", "Tidy up the old invoices");
    await page.has(".say", "I look at the invoices.");
    const s = fake.sessions.get("terminal");
    const fetched = () => fake.requests.filter((r) => r.path === "/api/session").length;
    const before = fetched();
    for (let i = 1; i <= 3; i++) {
      const event = fake.log(s, "said", { text: `Invoice ${i} is done.`, wants: 1 });
      fake.tell({ type: "event", session: s.id, event });
      fake.change(s, { ts: Date.now() });
    }
    await page.until("document.querySelectorAll('.say').length === 4");
    await page.wait(100);
    assert.equal(fetched(), before);
  },
);

visit("joining a repeated phrase keeps the new words and ignores late history", async ({ page, fake }) => {
  const s = fake.sessions.get("terminal");
  s.head.here = true;
  const step = fake.log(s, "step", { n: 2 });
  s.live = { text: "🐇 hello ", thinking: "why " };
  fake.change(s, {});
  await page.click("[data-id=terminal]");
  await page.has(".writes", "🐇 hello");
  const piece = { type: "live", session: s.id, after: step.seq, at: s.live.text.length, text: "hello " };
  fake.tell(piece);
  await page.wait(120);
  assert.equal(await page.text(".writes"), "🐇 hello hello");
  fake.tell(piece);
  fake.tell({ type: "event", session: s.id, event: step });
  fake.tell({ type: "live", session: s.id, after: step.seq - 1, at: 0, text: "old" });
  fake.tell({ ...piece, at: piece.at + 6, text: "world" });
  await page.has(".writes", "world");
  assert.equal(await page.text(".writes"), "🐇 hello hello world");
});

visit("a cut-off session does not show its last tool as running", async ({ page }) => {
  await page.click("[data-id=copy]");
  await page.has(".talk", "This session was cut off");
  assert.equal(await page.count(".runs-now"), 0);
  await page.has(".act", "nobody knows whether it happened");
});

visit("changing sessions clears the earlier button before the next history arrives", async ({ page, fake }) => {
  await page.click("[data-id=big]");
  await page.has(".earlier", "Show");
  fake.delay = 500;
  await page.click("[data-id=english]");
  await page.until("!document.querySelector('.loading').hidden");
  assert.equal(await page.count(".earlier:not([hidden])"), 0);
  await page.has(".end", "checks passed");
});
