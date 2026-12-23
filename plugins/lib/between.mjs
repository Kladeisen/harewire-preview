// Forward requests between Harewire and a child loop, preserving its private state.
import { spawn } from "node:child_process";
import { lines } from "./wire.mjs";

/** A loop that does use readline gets those two characters in a form that cannot stop it. */
const written = (m) => `${JSON.stringify({ jsonrpc: "2.0", ...m }).replace(/[\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16)}`)}\n`;

/** One of our two partners. `answer(method, params, asked)` gets what it sends; `asked` is true if it waits for the result. */
function partner(input, output, answer, broken) {
  const waiting = new Map();
  let last = 0;
  output.on("error", () => {}); // it is gone, and we hear about that elsewhere
  lines(input, async (line) => {
    let m;
    try {
      m = JSON.parse(line);
      if (typeof m !== "object" || !m) throw new Error();
    } catch {
      return broken(`sent something that is no message: ${line.slice(0, 200)}`);
    }
    if (!m.method) {
      const asked = waiting.get(m.id);
      waiting.delete(m.id);
      return m.error ? asked?.fail(new Error(m.error.message)) : asked?.done(m.result);
    }
    const asked = m.id !== undefined;
    try {
      const result = await answer(m.method, m.params ?? {}, asked);
      if (asked) output.write(written({ id: m.id, result: result ?? {} }));
    } catch (e) {
      if (!asked) return broken(`could not be understood: ${m.method}: ${e.message}`);
      output.write(written({ id: m.id, error: { code: -32000, message: e.message } }));
    }
  });
  return {
    ask: (method, params) =>
      new Promise((done, fail) => {
        waiting.set(++last, { done, fail });
        output.write(written({ id: last, method, params }));
      }),
    tell: (method, params) => void output.write(written({ method, params })),
  };
}

/**
 * Serves harewire as the loop `id`, with the loop program that stands behind `--` in our command.
 * - `hello(config)` returns `{ config, mark }`: the settings for the loop inside, and a text that stands for our own.
 * - `run(job, inner, beside)` returns the result, usually that of `inner(job)`.
 * - `on.said`, `on.tool` and so on get `(params, next)` for what the loop inside sends. `next(params)` hands it on.
 *   What they send before their first `await` keeps its place in the order.
 * - `beside(where)` returns what harewire should keep for us next to an entry of the loop inside. `run` gets it all back.
 */
export function between({ id, hello, run, on = {}, beside = () => ({}) }) {
  console.log = console.info = console.debug = console.error; // stdout belongs to the protocol
  let loop, child, by;

  const over = (why) => {
    console.error(`${id}: the loop inside ${why}`);
    child.kill();
    process.exit(1); // harewire shows the last lines of stderr, and starts us both again when it needs us
  };
  const start = () => {
    const at = process.argv.indexOf("--");
    const [program, ...args] = at < 0 ? [] : process.argv.slice(at + 1);
    if (!program) throw new Error("the command must go on with `--` and the loop program it works with. See its README");
    child = spawn(program, args, { windowsHide: true, stdio: ["pipe", "pipe", "inherit"] });
    child.on("error", (e) => over(`could not be started: ${e.message}`));
    child.on("close", (code) => over(`ended with exit code ${code}`));
    loop = partner(child.stdout, child.stdin, fromLoop, over);
  };

  const fromLoop = (method, params, asked) => {
    const next = (p) => {
      if (method === "save") p = { by, entry: p, ...beside("save") };
      if (method === "said" && p.own != null) p = { ...p, own: { by, entry: p.own, ...beside("said") } };
      return asked ? host.ask(method, p) : host.tell(method, p);
    };
    return Object.hasOwn(on, method) ? on[method](params, next) : next(params);
  };

  const fromHost = {
    async hello({ config, ...more }) {
      const mine = hello(config ?? {});
      start();
      const { contract, version, needs, id: name } = await loop.ask("hello", { ...more, config: mine.config });
      if (contract !== "loop") throw new Error(`the program after \`--\` is no loop but a ${contract} (${name})`);
      by = `${name} ${mine.mark ?? ""}`.trim();
      const [major, minor] = String(version).split(".").map(Number);
      return { id, contract, version: major === 1 && minor > 2 ? "1.2" : version, needs };
    },
    run(job) {
      // Entries go back to the loop that wrote them, under the settings it had then. For anybody else there is the story.
      const saved = job.resume?.saved ?? [];
      const mine = saved.every((e) => e.by === by);
      const kept = { save: saved, said: (job.story ?? []).map((e) => e.own).filter((o) => o?.by !== undefined) };
      const inside = {
        ...job,
        resume: job.resume && { ...job.resume, saved: mine ? saved.map((e) => e.entry) : [] },
        story: job.story?.map((e) => (e.own?.by === undefined ? e : { ...e, own: e.own.by === by ? e.own.entry : undefined })),
      };
      return run(inside, (j) => loop.ask("run", j), kept);
    },
    cancel: () => loop.tell("cancel", {}),
  };
  const host = partner(
    process.stdin,
    process.stdout,
    (method, params) => {
      if (!Object.hasOwn(fromHost, method)) throw new Error(`a loop does not have \`${method}\``);
      return fromHost[method](params);
    },
    (why) => console.error(`${id}: harewire ${why}`),
  );
  process.stdin.on("close", () => {
    child?.kill();
    process.exit(0);
  });
  return host;
}
