// Decode across chunks, then split only on LF. JSON strings can contain U+2028 and U+2029.
export function lines(input, each) {
  let line = "";
  input.setEncoding("utf8").on("data", (piece) => {
    const [first, ...more] = piece.split("\n");
    line += first;
    for (const next of more) {
      each(line);
      line = next;
    }
  });
}
// Only our own fixed messages are fit to send back. Native errors can include
// paths, fragments of input, SQL or other private text.
export class Refusal extends Error {}
export function need(ok, why) {
  if (!ok) throw new Refusal(why);
}
export function fields(object, ...names) {
  return object !== null && typeof object === "object" && !Array.isArray(object)
    && Object.keys(object).every(name => names.includes(name));
}

export function serve(id, contract, start) {
  let methods;
  lines(process.stdin, line => {
    const reply = { jsonrpc: "2.0", id: null };
    try {
      const request = JSON.parse(line);
      need(request?.jsonrpc === "2.0" && Number.isSafeInteger(request.id), "Expected a numbered request.");
      const { method, params } = request;
      reply.id = request.id;
      need(typeof method === "string" && params && typeof params === "object" && !Array.isArray(params),
        "Expected a method and its arguments.");
      if (method === "hello") {
        need(!methods && params.contract === contract, "Check the plugin and slot.");
        methods = start(params.config);
        reply.result = { id, contract, version: "1.1", needs: [] };
      } else {
        need(methods && Object.hasOwn(methods, method), "Ask for hello first and check the method.");
        reply.result = methods[method](params);
      }
    } catch (e) {
      const message = e instanceof Refusal ? e.message : "Request failed. Check the input and local files.";
      reply.error = { code: -32000, message };
    }
    process.stdout.write(JSON.stringify(reply) + "\n");
  });
}

export function readTool(id, description, parameters, setup) {
  serve(id, "tool", config => {
    need(fields(config), "This tool takes no config values. Check the command line.");
    const call = setup();
    return {
      tools: () => [{ name: "", description, effect: "read", parameters }],
      call({ workspace, tool, args }) {
        try {
          need(tool === "" && typeof workspace === "string", "Expected one tool and a workspace.");
          return { output: call(workspace, args) };
        } catch (e) {
          return { is_error: true, output: e instanceof Refusal ? e.message : "Cannot read the chosen file. Check its path and access." };
        }
      },
    };
  });
}
