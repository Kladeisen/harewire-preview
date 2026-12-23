// loop.pi: pi's agent loop behind harewire's loop 1.3 contract (see docs/plugin-api.md).
//
// This process talks to the model and to harewire, nothing else. Its tools are proxies: each asks
// harewire over stdio and waits. It has no file or shell tool, and the example config also starts
// node with --permission, so node itself refuses file writes and child processes.

import { runAgentLoopContinue } from "@earendil-works/pi-agent-core";
import {
  createModels, createProvider, fauxAssistantMessage, fauxProvider, fauxText, fauxToolCall,
  getCurrentTools, getToolStateChanges, isRetryableAssistantError, toToolDeclaration,
} from "@earendil-works/pi-ai";
import { openAICompletionsApi } from "@earendil-works/pi-ai/api/openai-completions.lazy";
import { opencodeGoProvider } from "@earendil-works/pi-ai/providers/opencode-go";

const SYSTEM =
  "You are an agent working in one workspace directory through the tools you are given. " +
  "File paths are relative to that directory. A tool call can be denied; if so, do not retry it, " +
  "say what was denied and carry on with what you can do. Be brief.";
const TRIES = 6;
const DEFAULT_OUTPUT = 32_000;
const LONGEST_WAIT = 60; // seconds; the same as loop.native

// ---- wire: one JSON object per line -----------------------------------------------------------

console.log = console.info = console.debug = console.error; // stdout belongs to the protocol
const send = (message) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
const tell = (method, params) => send({ method, params });
const waiting = new Map();
let nextId = 0;
const ask = (method, params) =>
  new Promise((resolve, reject) => {
    waiting.set(++nextId, { resolve, reject });
    send({ id: nextId, method, params });
  });

// ---- model ------------------------------------------------------------------------------------

let settings, model, models, key, faux;

function takeKey(name) {
  const value = process.env[name ?? ""];
  if (!value) throw new Error("`key_env` must name a variable that the config also lists in `env`");
  delete process.env[name];
  return value;
}

function configure(config) {
  const { provider, model: chosen, key_env, base_url, max_tokens, script, retry_ms = 1000, ...rest } = config;
  if (Object.keys(rest).length) throw new Error(`unknown config: ${Object.keys(rest).join(", ")}`);
  settings = { max_tokens: max_tokens ?? DEFAULT_OUTPUT, script, retry_ms };
  models = createModels();
  if (provider === "faux") {
    // pi's own scripted provider: the real loop without a network.
    faux = fauxProvider();
    models.setProvider(faux.provider);
    model = faux.getModel();
  } else if (provider === "opencode-go") {
    models.setProvider(opencodeGoProvider());
    model = models.getModel(provider, chosen);
    if (!model) throw new Error(`OpenCode Go has no model \`${chosen}\` in pi-ai 1.11.0`);
    key = takeKey(key_env);
    if (base_url) model = { ...model, baseUrl: base_url };
  } else if (typeof chosen === "object") {
    describe(chosen);
  } else {
    throw new Error(`unknown provider \`${provider}\``);
  }
}

/** A `[models.…]` entry of harewire.toml: the same table loop.native reads. */
function describe(m) {
  key = m.key_env ? takeKey(m.key_env) : "none";
  settings = { ...settings, max_tokens: m.max_output ?? settings.max_tokens, price: m.price ?? null, extra: m.extra, session_header: m.session_header };
  model = {
    id: m.model,
    name: m.model,
    api: "openai-completions",
    provider: "harewire",
    baseUrl: m.url.replace(/\/+$/, ""),
    headers: m.headers ?? {},
    reasoning: true,
    input: ["text"],
    cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 }, // worked out below, with peak hours
    contextWindow: m.context,
    maxTokens: m.max_output ?? m.context,
    compat: {
      supportsStore: false,
      supportsDeveloperRole: false,
      supportsReasoningEffort: false, // `extra` says what to send
      maxTokensField: "max_tokens",
      requiresReasoningContentOnAssistantMessages: true,
      thinkingFormat: "openai",
    },
  };
  models.setProvider(createProvider({
    id: "harewire",
    auth: { apiKey: { name: "key", resolve: async () => ({ auth: { apiKey: key }, source: "harewire" }) } },
    models: [model],
    api: openAICompletionsApi(),
  }));
}

/**
 * What went in, what came out, and whether a part of that is a guess. 0 is what the provider did not say. It can leave out a count and still
 * give the total, and the total can be more than the two, because some count the thinking only there. `native.rs` has the same.
 */
function counted(input, output, thought, total, guess) {
  if (!input && !output) {
    const out = total ? Math.min(guess.output, total) : guess.output;
    return [total ? total - out : guess.input, out, true];
  }
  if (!input) return total > output ? [total - output, output, false] : [guess.input, output, true];
  if (!output) return total > input ? [input, total - input, false] : [input, guess.output, guess.output > 0];
  return [input, Math.max(output, total - input), total - input > output + thought];
}

/** Tokens and money of one reply, as harewire counts them: `input` includes what was cached. `total` is what the provider said. */
function used(m, payload, total) {
  const { input, output: reported, cacheRead, cacheWrite, reasoning = 0 } = m.usage;
  const estimate = (data) => Math.ceil(Buffer.byteLength(JSON.stringify(data)) / 4);
  const guess = { input: estimate(payload), output: m.content.length && estimate(m.content) }; // with thinking and tool arguments
  const [all, output, estimated] = counted(input + cacheRead + cacheWrite, reported, reasoning, total, guess);
  let usd = null; // pi has a price list, but it does not know peak hours, so it could be half the truth
  if (settings.price) {
    const { input: fresh, cached = fresh, output: out, peak } = settings.price;
    const now = new Date();
    const weekday = now.getUTCDay() % 6 !== 0;
    const busy = peak && weekday && peak.utc_hours.some(([from, to]) => now.getUTCHours() >= from && now.getUTCHours() < to);
    usd = (((all - cacheRead) * fresh + cacheRead * cached + output * out) / 1e6) * (busy ? peak.times : 1);
  }
  return { model: m.model, input: all, cached: cacheRead, output, usd, estimated };
}

/** One scripted model reply: `{say?, calls?: [{tool, args}]}`, with tool names as the model writes them. */
function fauxTurn({ say, calls = [] }) {
  const blocks = calls.map((c) => fauxToolCall(c.tool, c.args));
  if (say) blocks.unshift(fauxText(say));
  return fauxAssistantMessage(blocks, { stopReason: calls.length ? "toolUse" : "stop" });
}

// ---- the conversation as pi keeps it ----------------------------------------------------------

const textOf = (m) => m.content.filter((b) => b.type === "text").map((b) => b.text).join("");
const callsOf = (m) => m.content.filter((b) => b.type === "toolCall");
const person = (text) => ({ role: "user", content: text, timestamp: Date.now() });
const resultOf = (id, name, text, isError) => ({
  role: "toolResult",
  toolCallId: id,
  toolName: name,
  content: [{ type: "text", text }],
  details: {},
  isError,
  timestamp: Date.now(),
});

/** Harewire's account of the conversation as pi's messages. What pi itself said comes back in `own`, word for word. */
function fromStory(story, tools) {
  const nameOf = (id) => tools.find((t) => t.id === id)?.name ?? id.replace(/[^A-Za-z0-9_-]/g, "_");
  const usage = { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, totalTokens: 0, cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0 } };
  return story.flatMap((e) => {
    if (e.role === "person") return [person(e.text)];
    if (e.wants > 0 && e.calls.length === 0) return []; // cut off before its first tool: as if never said
    const mine = Array.isArray(e.own?.content);
    // Harewire got pi's ids as `<turn>:<id>`.
    const id = (c) => mine ? c.call.slice(c.call.indexOf(":") + 1) : c.call.replace(/[^A-Za-z0-9_-]/g, "_");
    const ran = new Set(e.calls.map(id));
    const content = mine ? e.own.content.filter((b) => b.type !== "toolCall" || ran.has(b.id)) : [
      ...(e.text ? [{ type: "text", text: e.text }] : []),
      ...e.calls.map((c) => ({ type: "toolCall", id: id(c), name: nameOf(c.tool), arguments: Object(c.args) === c.args ? c.args : { not_valid_json: c.args } })),
    ];
    const by = mine ? e.own : { api: model.api, provider: model.provider, model: model.id };
    const stopReason = e.calls.length ? "toolUse" : "stop";
    return [
      { role: "assistant", content, api: by.api, provider: by.provider, model: by.model, usage, stopReason, timestamp: Date.now() },
      ...e.calls.map((c) => resultOf(id(c), nameOf(c.tool), c.output, c.is_error)),
    ];
  });
}

// ---- run --------------------------------------------------------------------------------------

let abort = new AbortController();

async function run({ goal, tools, run: runId, instructions, story }) {
  abort = new AbortController();
  const signal = abort.signal;
  const system = { role: "system", content: instructions ?? SYSTEM, timestamp: Date.now() };
  // What counts: a retry starts from here, not from what pi made of a broken answer.
  const transcript = [system, ...(story ? fromStory(story, tools) : [person(goal)])];
  const last = transcript.at(-1);
  if (last.role === "assistant") return textOf(last); // it had answered; only the ending was lost

  // Model call ids can repeat across turns, so harewire gets `<turn>:<id>`.
  let turn = story?.filter((m) => m.role === "model").length ?? 0;
  const asked = new Set();
  faux?.setResponses(settings.script.slice(turn).map(fauxTurn)); // a resume goes on where it was

  const proxy = (t) => ({
    name: t.name ?? t.id.replaceAll(".", "_"), // providers want [A-Za-z0-9_-]; harewire ids have dots
    label: t.id,
    description: t.description,
    parameters: t.parameters,
    execute: async (id, args) => {
      asked.add(id);
      const reply = await ask("tool", { call: `${turn}:${id}`, tool: t.id, args });
      return { content: [{ type: "text", text: reply.output }], details: {}, isError: reply.is_error };
    },
  });

  let incomplete, sentPayload;
  let total = 0; // tokens of the reply under way, as the provider says. pi keeps only the sum of the counts that came
  const onEvent = (event) => {
    if (incomplete) return; // ignore local results for a truncated tool batch
    if (event.type === "turn_start") asked.clear();
    if (event.type === "message_update") {
      const { type, delta } = event.assistantMessageEvent;
      if (type === "text_delta") tell("live", { text: delta });
      if (type === "thinking_delta") tell("live", { thinking: delta });
      if (type === "toolcall_delta") tell("live", { thinking: "" }); // still busy
    }
    if (event.type === "tool_execution_end" && !asked.has(event.toolCallId)) {
      // Local validation never invoked the proxy. Keep the exchange for another loop.
      const request = transcript.findLast((m) => m.role === "assistant");
      const call = callsOf(request).find((c) => c.id === event.toolCallId);
      const tool = offered.find((t) => t.name === event.toolName)?.label ?? event.toolName;
      const output = textOf(event.result);
      tell("note", {
        text: `pi refused ${event.toolName}: ${output}`,
        rejected: { call: `${turn}:${event.toolCallId}`, tool, args: call.arguments, output },
      });
    }
    if (event.type !== "message_end") return;
    const m = event.message;
    if (m.role === "assistant") {
      if (m.stopReason === "error" || m.stopReason === "aborted") {
        // With a reason for its end it has a price, also if nobody says which.
        if (m.usage.totalTokens || total || m.rawStopReason) {
          tell("said", { text: textOf(m), used: used(m, sentPayload, total), incomplete: "interrupted" });
        }
        return;
      }
      const text = textOf(m);
      const wants = callsOf(m).length;
      if (m.stopReason === "length") incomplete = "length";
      else if (!wants && !text.trim()) incomplete = "empty";
      const { content, api, provider, model: by } = m;
      tell("said", { text, wants, used: used(m, sentPayload, total), incomplete, own: incomplete ? undefined : { content, api, provider, model: by } });
      if (incomplete) return;
      turn++;
    }
    transcript.push(m);
  };

  let left = null;
  let comeBack; // seconds, if the provider said so with its last refusal
  const config = {
    model,
    convertToLlm: (all) => all,
    toolExecution: "sequential",
    sessionId: runId,
    getApiKey: () => key,
    maxRetries: 0, // retry below, where prepareRequest obtains a fresh step
    finishTurn: () => incomplete ? { action: "end" } : undefined,
    onPayload: (payload) => {
      const body = { ...payload, ...settings.extra };
      if (payload.max_tokens != null) body.max_tokens = payload.max_tokens;
      if (payload.max_completion_tokens != null) body.max_completion_tokens = payload.max_completion_tokens;
      sentPayload = body;
      return body;
    },
    // pi has no turn limit. This runs before every model call, and a "no" ends the loop.
    prepareRequest: async ({ context }) => {
      let step;
      try {
        step = await ask("step", {});
      } catch (e) {
        return void abort.abort(e);
      }
      left = step.tokens_left ?? null;
      if (!step.tools) return;
      const now = step.tools.map(proxy);
      const change = getToolStateChanges(getCurrentTools(context.messages), now.map(toToolDeclaration));
      const update = { role: "system", content: "", timestamp: Date.now(), ...change };
      transcript.push(update);
      offered = now;
      return { context: { ...context, tools: now, messages: [...context.messages, update] } };
    },
  };
  if (settings.session_header) config.headers = { [settings.session_header]: runId };
  const stream = (m, context, options) => {
    sentPayload = context; // fallback for providers without an onPayload callback
    total = 0;
    const onProviderStreamEvent = (chunk) => {
      const usage = chunk?.usage ?? chunk?.choices?.[0]?.usage; // where pi looks for it
      if (usage) total = Number.isInteger(usage.total_tokens) ? usage.total_tokens : 0;
    };
    const limits = [settings.max_tokens, left].filter((n) => n != null);
    const onResponse = ({ status, headers }) => {
      const seconds = Number.parseFloat(headers["retry-after"]);
      comeBack = status >= 400 && seconds >= 0 ? seconds : undefined;
    };
    return models.streamSimple(m, context, {
      ...options, onResponse, onProviderStreamEvent, maxTokens: limits.length ? Math.min(...limits) : undefined,
    });
  };

  let offered = tools.map(proxy);
  for (let tries = 1; ; tries++) {
    // Only new messages generate events, so nothing that was said before counts as a new turn.
    const added = await runAgentLoopContinue({ messages: [...transcript], tools: offered }, config, onEvent, signal, stream);
    const final = added.findLast((m) => m.role === "assistant");
    const text = final ? textOf(final) : "";
    if (incomplete || final?.stopReason === "stop") return text;
    const why = final?.errorMessage ?? `the model stopped early (${final?.stopReason})`;
    const fault = final?.stopReason === "error" ? "provider" : "model"; // 1.3: whose doing it was
    if (signal.aborted || tries >= TRIES || !final || !isRetryableAssistantError(final)) throw Object.assign(new Error(why), { fault });
    if (comeBack > LONGEST_WAIT) throw Object.assign(new Error(`the provider says to wait ${Math.ceil(comeBack / 60)} minutes. ${why}`), { fault });
    const wait = comeBack != null ? comeBack * 1000 : settings.retry_ms * 2 ** (tries - 1);
    comeBack = undefined;
    // The answer broke off. What pi has said and done before it still stands.
    tell("live", { retry: why }); // what was streamed since the last answer no longer counts
    tell("note", { text: `${why}. Trying again`, retry: { n: tries + 1, of: TRIES, wait_ms: Math.round(wait), why } });
    await new Promise((done) => setTimeout(done, wait));
    if (signal.aborted) throw new Error("cancelled");
  }
}

// ---- dispatch ---------------------------------------------------------------------------------

const methods = {
  hello: ({ config }) => {
    configure(config);
    return { id: "loop.pi", contract: "loop", version: "1.3", needs: [{ contract: "tool", version: "1.0" }] };
  },
  run: async (job) => ({ text: await run(job) }),
  cancel: () => abort.abort(new Error("cancelled")),
};

// A line ends at "\n" and nowhere else. `readline` also ends one at U+2028 and U+2029, which JSON allows inside a text.
let begun = "";
process.stdin.setEncoding("utf8").on("data", (piece) => {
  const lines = piece.split("\n");
  lines[0] = begun + lines[0];
  begun = lines.pop();
  lines.forEach(hear);
});
process.stdin.on("end", () => process.exit(0));

async function hear(line) {
  const { id, method, params, result, error } = JSON.parse(line);
  if (!method) {
    const w = waiting.get(id);
    waiting.delete(id);
    return error ? w?.reject(new Error(error.message)) : w?.resolve(result);
  }
  try {
    const answer = await methods[method](params);
    if (id !== undefined) send({ id, result: answer });
  } catch (e) {
    if (id !== undefined) send({ id, error: { code: -32000, message: String(e?.message ?? e), data: e?.fault && { fault: e.fault } } });
  }
}
