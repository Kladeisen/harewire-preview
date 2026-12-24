// The real program with a model that is played here. For tests that need both sides, the page and the program.
import { spawn, spawnSync } from "node:child_process";
import { createServer } from "node:http";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";
import { join } from "node:path";
import { HERE } from "./parts.mjs";

const NAMES = ["../../target/release/harewire.exe", "../../target/debug/harewire.exe"].map((n) => join(HERE, n));
export const EXE = process.env.HAREWIRE_EXE ?? NAMES.find(existsSync);

const USED = { prompt_tokens: 1000, completion_tokens: 50, total_tokens: 1050 };

/** `play(goal, n, body)` says what the model does at step n of a request: `{ text, call: [tool, args], pause }`. */
async function model(play) {
  const server = createServer(async (request, answer) => {
    let text = "";
    for await (const piece of request) text += piece;
    if (request.method !== "POST") return answer.end('{"object":"list","data":[]}');
    const body = JSON.parse(text);
    const last = body.messages.findLastIndex((m) => m.role === "user");
    const goal = [body.messages[last].content].flat().map((p) => p.text ?? p).join("");
    const step = body.messages.slice(last).filter((m) => m.role === "tool").length;
    const { text: words = "", call, pause = 20 } = play(goal, step, body);
    answer.writeHead(200, { "content-type": "text/event-stream", connection: "close" });
    const send = (delta, end = null, more = {}) => {
      const choices = [{ index: 0, delta, finish_reason: end }];
      answer.write(`data: ${JSON.stringify({ id: "x", object: "chat.completion.chunk", choices, ...more })}\n\n`);
    };
    for (const word of words.split(/(?<= )/)) {
      if (answer.destroyed) return;
      send({ content: word });
      await sleep(pause);
    }
    if (call) {
      const names = body.tools.map((t) => t.function.name);
      const name = names.find((n) => n.replaceAll("_", ".") === call[0]) ?? call[0];
      const what = { name, arguments: JSON.stringify(call[1]) };
      send({ tool_calls: [{ index: 0, id: `call-${body.messages.length}`, type: "function", function: what }] });
    }
    send({}, call ? "tool_calls" : "stop", { usage: USED });
    answer.end("data: [DONE]\n\n");
  });
  await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
  return server;
}

/** Starts it in a new folder. Gives back the address for the window, the folder, and `close`. */
export async function program(play) {
  const server = await model(play);
  mkdirSync(join(HERE, "shots"), { recursive: true });
  const root = mkdtempSync(join(HERE, "shots", "program-"));
  const folder = join(root, "work");
  mkdirSync(folder);
  const env = { ...process.env, HAREWIRE_HOME: join(root, "home"), HAREWIRE_OFFLINE: "1" };
  spawnSync(EXE, ["init", "local"], { cwd: folder, env, stdio: "ignore" });
  const config = join(folder, "harewire.toml");
  const here = `http://127.0.0.1:${server.address().port}/v1`;
  writeFileSync(config, readFileSync(config, "utf8").replace(/http:\/\/127\.0\.0\.1:\d+\/v1/, here));
  const child = spawn(EXE, ["app", "--no-window", "--trust"], { cwd: folder, env, stdio: ["ignore", "pipe", "pipe"] });
  let said = "";
  for (const from of [child.stdout, child.stderr]) from.on("data", (piece) => (said += piece));
  const close = async () => {
    child.kill();
    server.closeAllConnections();
    server.close();
    for (let i = 0; i < 40; i++) {
      try {
        return rmSync(root, { recursive: true, force: true });
      } catch {
        await sleep(100);
      }
    }
  };
  process.once("exit", () => child.kill());
  for (let i = 0; i < 200 && !/#\S+/.test(said) && child.exitCode === null; i++) await sleep(50);
  const url = said.match(/http:\/\/127\.0\.0\.1:\d+\/#\S+/)?.[0];
  if (url) return { url, folder, close };
  await close();
  throw new Error(`Harewire did not start: ${said}`);
}
