// Takes pictures of the page to look at:   node tests/page/look.mjs folder view view …
// A view is  what,theme,hour,WIDTHxHEIGHT and more, for example  english,dark,22,1440x900  or  edit,light,12,390x844
//   what   home, first, a session of the fake (english, pdf, photos, copy, away, big, huge, terminal), or a script (edit …)
//   hour   0 to 23, or `off` for no picture behind the page
//   more   files, look, budget, models, list, all (open every line), up, no, zoom2, forced, still, wait
import { edge } from "./edge.mjs";
import { start } from "./fake.mjs";

const [folder, ...views] = process.argv.slice(2);
const DO = {
  files: (page) => page.click(".tool.words", "Changed files"),
  look: (page) => page.click("[aria-label=Look]"),
  budget: (page) => page.click("[data-part=budget]"),
  models: (page) => page.click("[data-pick=model]"),
  list: (page) => page.click(".only-small"),
  all: (page) => page.eval("document.querySelectorAll('.talk details').forEach((d) => (d.open = true))"),
  up: (page) => page.eval("document.querySelector('.talk').scrollTop = 0"),
  no: (page) => page.key("n", { alt: true }),
  wait: (page) => page.wait(1500),
  dead: (page, fake) => fake.die().then(() => page.has(".lost", "has ended")),
};

const { page, close } = await edge();
try {
  for (const view of views) {
    const [what, theme = "dark", hour = "22", size = "1440x900", ...more] = view.split(",");
    const [w, h] = size.split("x").map(Number);
    const fake = await start({ first: what === "first", pace: 8 });
    const zoom = Number(more.find((m) => m.startsWith("zoom"))?.slice(4) ?? 1);
    await page.size(w, h, zoom);
    await page.media({
      dark: theme === "dark",
      forced: more.includes("forced"),
      still: more.includes("still"),
    });
    await page.hour(hour === "off" ? 12 : Number(hour));
    await page.go(fake.address());
    await page.eval(
      `localStorage.setItem("harewire.look", ${JSON.stringify(JSON.stringify({ on: hour !== "off" }))})`,
    );
    await page.go(fake.address());
    await page.has(".hello", "What should get done?");
    if (fake.sessions.has(what)) {
      await page.eval(`document.querySelector('[data-id="${what}"]').click()`);
      await page.until("document.querySelectorAll('.items > .item').length > 1");
    } else if (what !== "home" && what !== "first") {
      await page.type(`${what} please`);
      await page.key("Enter");
      await page.until("document.querySelector('.ask, .end')", 20000);
    }
    if (hour !== "off" && !more.includes("forced"))
      await page.until("document.querySelector('#scene canvas.there')");
    await page.wait(600);
    for (const m of more) if (DO[m]) await DO[m](page, fake).then(() => page.wait(250));
    await page.wait(hour === "off" ? 100 : 700);
    console.log(await page.shot(`${folder}/${view.replaceAll(",", "_")}`));
    await fake.stop();
  }
  console.log(page.said.length ? page.said.join("\n") : "the console is empty");
} finally {
  await close();
}
