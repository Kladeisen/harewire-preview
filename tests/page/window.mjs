// What the browser tests share: one browser for a file, and for every test a fake of its own and a fresh page.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { edge } from "./edge.mjs";
import { start } from "./fake.mjs";

/** Errors that the browser itself writes down when a test ends the program or gets a no. All others are mistakes. */
const EXPECTED = /Failed to load resource/;

export function browser(options) {
  let running;
  before(async () => {
    running = await edge(options);
    // The first picture of a cold browser takes about a second, and nothing else is drawn until then. That is no test.
    const fake = await start();
    await running.page.go(fake.address());
    await running.page.until("document.querySelector('#scene canvas.there')", 20_000);
    await fake.stop();
  });
  after(() => running?.close());

  /** visit("what it shows", { pace: 5 }, async ({ page, fake }) => { … }) */
  return (name, given, work = given) =>
    test(name, { timeout: 60_000 }, async () => {
      const { open = true, ...settings } = work === given ? {} : given;
      const { page } = running;
      const fake = await start({ pace: 4, ...settings });
      page.said.length = 0;
      try {
        if (open) {
          await page.go(fake.address());
          await page.has(".hello", "What should get done?");
        }
        await work({ page, fake });
        const wrong = page.said.filter((line) => !EXPECTED.test(line));
        assert.deepEqual(wrong, [], "the console stays empty");
      } catch (error) {
        await page.shot("wrong").catch(() => {});
        throw error;
      } finally {
        await fake.stop();
      }
    });
}

/** Writes a message and sends it. */
export async function say(page, words) {
  await page.eval("document.querySelector('#box').focus()");
  await page.type(words);
  await page.key("Enter");
}

export const box = (page) => page.eval("document.querySelector('#box').value");
export const focus = (page) =>
  page.eval(
    "document.activeElement.id || document.activeElement.className || document.activeElement.tagName",
  );
/** The question is there, and the moment in which nothing answers is over. */
export async function asked(page) {
  await page.until("document.querySelector('.ask .answers')");
  await page.wait(430);
}
