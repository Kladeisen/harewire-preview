// Puts the page together from parts.txt, the same way as the Rust program does, and lends single parts to tests that
// need no browser.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

export const HERE = dirname(fileURLToPath(import.meta.url));
export const PAGE = join(HERE, "..", "..", "crates", "harewire", "page");
export const read = (file) => readFileSync(join(PAGE, file), "utf8").replaceAll("\r\n", "\n");

/** [["css", "src/app.css"], …] in the order of the file. */
export const parts = () =>
  read("parts.txt")
    .split("\n")
    .filter((line) => line.trim())
    .map((line) => {
      const [, kind, file] = /^(css|scene|app) (\S+)$/.exec(line) ?? [];
      if (!kind) throw new Error(`parts.txt: ${line}`);
      return [kind, file];
    });

const hash = (text) => `'sha256-${createHash("sha256").update(text).digest("base64")}'`;

/** The finished page and its rules. `frame-ancestors` only counts in a header, so the header has one word more. */
export function assemble() {
  const of = (kind) =>
    parts()
      .filter(([k]) => k === kind)
      .map(([, file]) => read(file))
      .join("\n");
  const css = of("css");
  const scene = `"use strict";\n${of("scene")}`;
  const app = `"use strict";\n${of("app")}`;
  for (const [name, code] of [
    ["scene", scene],
    ["app", app],
  ]) {
    if (/<\/script|<!--/i.test(code)) throw new Error(`${name} would end its own script tag`);
  }
  if (/<\/style/i.test(css)) throw new Error("the style would end its own tag");
  const csp = [
    "default-src 'none'",
    `script-src ${hash(scene)} ${hash(app)}`,
    `style-src ${hash(css)}`,
    "img-src data:",
    "worker-src blob:",
    "connect-src 'self'",
    "frame-src 'none'",
    "base-uri 'none'",
    "form-action 'none'",
    "require-trusted-types-for 'script'",
    "trusted-types scene",
  ].join("; ");
  const html = read("page.html")
    .replace("%CSP%", () => csp)
    .replace("%CSS%", () => css)
    .replace("%SCENE%", () => scene)
    .replace("%APP%", () => app);
  return { html, header: `${csp}; frame-ancestors 'none'`, css, scene, app };
}

/** Some of the page's files as one script, and what they define: take(["plain"], ["safe"]).safe("…") */
export function take(files, names) {
  const code = files.map((name) => read(`src/${name}.js`)).join("\n");
  return new Function(`"use strict";\n${code}\nreturn { ${names.join(", ")} };`)();
}
