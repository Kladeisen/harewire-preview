// With the keyboard, for a screen reader, in every size, and as people set their system.
import assert from "node:assert/strict";
import { asked, browser, say } from "./window.mjs";

const visit = browser();

/** What sticks out of the window or of its own box, by name. */
const TOO_WIDE = `(() => {
  const wide = [];
  if (document.documentElement.scrollWidth > innerWidth) wide.push("the page");
  for (const el of document.querySelectorAll("#app *")) {
    if (!el.checkVisibility({ visibilityProperty: true, opacityProperty: true }) || el.closest(".side:not(.open), .heard, option, .lines, pre, .scroll")) continue;
    const r = el.getBoundingClientRect();
    if (r.width && (r.right > innerWidth + 1 || r.left < -1)) wide.push(el.className || el.tagName);
  }
  return [...new Set(wide)];
})()`;

for (const [w, h, zoom] of [
  [360, 740, 1],
  [390, 844, 1],
  [820, 700, 1],
  [1100, 760, 1],
  [1440, 900, 1],
  [1440, 900, 2],
  [2560, 1440, 1],
]) {
  visit(
    `${w} x ${h}${zoom > 1 ? ` at ${zoom * 100}%` : ""}: everything is there and nothing sticks out`,
    async ({ page }) => {
      const small = w / zoom < 860;
      await page.size(w, h, zoom);
      try {
        await page.wait(80);
        assert.deepEqual(await page.eval(TOO_WIDE), [], "home");
        await say(page, "edit");
        await asked(page);
        assert.deepEqual(await page.eval(TOO_WIDE), [], "question");
        await page.click("[data-answer=once]");
        await page.has(".end", "Finished");
        if (small) await page.click(".only-small");
        await page.click(".row", "Show me the whole log");
        await page.has(".end", "checks passed");
        assert.deepEqual(await page.eval(TOO_WIDE), [], "answer");
        await page.click("[data-pick=model]");
        assert.deepEqual(await page.eval(TOO_WIDE), [], "models");
        await page.key("Escape");
        if (small) await page.click(".only-small");
        await page.click(".row", "The date on the invoice");
        await page.has(".end", "Not done");
        await page.click(".tool.words", "");
        await page.has(".panel", "Take back pdf.py");
        assert.deepEqual(await page.eval(TOO_WIDE), [], "files");
        await page.key("Escape");
        await page.click("[aria-label=Look]");
        assert.deepEqual(await page.eval(TOO_WIDE), [], "look");
      } finally {
        await page.size(1440, 900);
      }
    },
  );
}

visit("everything can be reached with the keyboard, and it can be seen where one is", async ({ page }) => {
  await page.click(".row", "Make an English version");
  await page.has(".end", "checks passed");
  const at = () =>
    page.eval(`(() => {
      const e = document.activeElement;
      const s = getComputedStyle(e);
      const box = e.id === "box" && getComputedStyle(e.closest(".box")).borderColor !== getComputedStyle(document.querySelector(".new")).borderColor;
      return { name: (e.getAttribute("aria-label") || e.innerText || e.tagName).trim().split("\\n")[0].slice(0, 40), seen: box || (s.outlineStyle !== "none" && parseFloat(s.outlineWidth) >= 2), body: e === document.body };
    })()`);
  const way = [];
  for (let i = 0; i < 45; i++) {
    await page.key("Tab");
    const here = await at();
    if (here.body) continue;
    assert.ok(here.seen, `no visible focus on ${here.name}`);
    way.push(here.name);
  }
  for (const name of [
    "New session",
    "Find a session",
    "The talk",
    "Message",
    "Model: DeepSeek V4.1 Flash",
    "How hard it thinks",
    "Check when it is done",
    "Changed files, 1",
    "Look",
    "See 1 changed file",
  ]) {
    assert.ok(way.includes(name), `${name} is not among: ${way.join(" > ")}`);
  }
});

visit("a question can be answered with Tab and Enter", async ({ page, fake }) => {
  await say(page, "outside");
  await asked(page);
  await page.click(".strip button", "A question waits for you");
  assert.equal(await page.eval("document.activeElement.className"), "ask opening item");
  await page.key("Tab");
  await page.key("Tab");
  assert.equal(
    await page.eval("document.activeElement.dataset.answer"),
    "no",
    "the first button is not the one that opens the fence",
  );
  await page.key("Enter");
  await page.key("Enter");
  await page.has(".end", "Finished");
  assert.deepEqual(
    fake.asked("/api/answer").map((b) => b.answer),
    ["no"],
  );
});

visit("every control has a name, and what happens is said", async ({ page }) => {
  await say(page, "edit");
  await asked(page);
  await page.click("[aria-label=Look]");
  const { nodes } = await page.send("Accessibility.getFullAXTree");
  const roles = new Set([
    "button",
    "textbox",
    "searchbox",
    "combobox",
    "link",
    "radio",
    "switch",
    "checkbox",
    "option",
    "region",
    "navigation",
    "dialog",
  ]);
  const nameless = nodes.filter((n) => !n.ignored && roles.has(n.role?.value) && !n.name?.value);
  assert.deepEqual(
    nameless.map((n) => n.role.value),
    [],
  );
  const names = nodes.filter((n) => !n.ignored).map((n) => `${n.role?.value}: ${n.name?.value}`);
  for (const wanted of [
    "navigation: Sessions",
    "region: The talk",
    "region: Change budget.csv?",
    "group: Your answer",
    "textbox: Message",
    "contentinfo: What is going on",
  ]) {
    assert.ok(names.includes(wanted), `${wanted} is missing`);
  }
  assert.match(
    await page.eval("document.querySelector('#app > .heard').textContent"),
    /^Harewire asks: Change budget\.csv\? Alt Y: Yes, once/,
  );
  await page.key("y", { alt: true });
  await page.until("document.querySelector('#app > .heard').textContent.startsWith('Finished, not checked')");
});

visit("with less motion nothing moves, and with forced colours all of it can be seen", async ({ page }) => {
  await page.media({ still: true, forced: true });
  try {
    await say(page, "slow");
    await page.has(".writes", "word5");
    assert.equal(await page.eval("document.getAnimations().length"), 0);
    assert.equal(await page.eval("getComputedStyle(document.querySelector('#scene')).display"), "none");
    assert.notEqual(
      await page.eval("getComputedStyle(document.querySelector('.gauge i')).backgroundColor"),
      "rgba(0, 0, 0, 0)",
    );
  } finally {
    await page.media({ dark: true });
  }
});
