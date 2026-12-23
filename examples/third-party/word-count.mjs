// A tool plugin from outside: no harewire code, no dependencies, only the lines in docs/plugin-api.md.
// Counts the words in a text. Config: { "max": <refuse longer texts, in characters> }

let max = 10_000;

const answers = {
  hello({ config }) {
    max = config.max ?? max;
    return { id: "acme.word-count", contract: "tool", version: "1.0" };
  },
  spec: () => ({
    description: "Count the words in a text.",
    effect: "read",
    parameters: { type: "object", required: ["text"], properties: { text: { type: "string" } } },
  }),
  call({ args }) {
    if (typeof args.text !== "string") return { output: "`text` must be a string", is_error: true };
    if (args.text.length > max) return { output: `longer than ${max} characters`, is_error: true };
    return { output: String(args.text.split(/\s+/).filter(Boolean).length) };
  },
};

// A line ends at "\n" and nowhere else. `readline` also ends one at U+2028 and U+2029, which JSON allows inside a text.
let begun = "";
process.stdin.setEncoding("utf8").on("data", (piece) => {
  const lines = piece.split("\n");
  lines[0] = begun + lines[0];
  begun = lines.pop();
  lines.forEach(hear);
});

function hear(line) {
  const { id, method, params } = JSON.parse(line);
  console.log(JSON.stringify({ jsonrpc: "2.0", id, result: answers[method](params) }));
}
