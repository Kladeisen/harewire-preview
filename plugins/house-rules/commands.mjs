// What is in a command line: its commands, taken apart the way cmd.exe does it, and what each of them does with the words it is
// given. This is all that is known here about programs. Nothing in this file looks at the disk or runs anything.

/** Why it cannot be known what a call is about. */
export class CannotTell extends Error {}

const set = (words) => new Set(words.split(" "));
export const slash = (text) => text.replaceAll("\\", "/");

// ---- what is known about programs --------------------------------------------------------------

/** They are given words, not files, or only ask whether a file is there. */
const SAY = set("echo rem title set cd chdir pushd where set-location sl push-location write-host write-output test-path join-path split-path resolve-path convert-path test [ [[ printf tr export basename dirname");
export const GOES = /^(cd|chdir|pushd|set-location|sl|push-location)$/;
const READ = set("type more sort find findstr fc comp dir tree gc gci sls import-csv");
/** They only read, too, but do not take their words the way cmd.exe does. */
const LOOK = set("http-server serve code explorer notepad gofmt cat ls head tail less nl wc diff grep rg fd bat jq yq stat du file strings od xxd cut uniq md5sum sha256sum sed awk gawk");
/** What these are given first is what to look for or to do: `rg .env src`, `sed -n 1,5p a.txt`. */
const PATTERN = set("grep rg findstr find select-string sls sed jq yq");
const CHANGE = set("del erase rd rmdir md mkdir attrib icacls rm touch truncate tee remove-item ri clear-content clc");
/** The thing is gone from its old name, or gets a second one. */
const BOTH = set("move ren rename mv mklink ln move-item mi rename-item rni");
const COPY = set("copy xcopy robocopy cp copy-item cpi compress-archive expand-archive");
/** PowerShell: the first name is the file, and what follows is what to put there. */
const PUT = set("set-content sc add-content ac out-file tee-object export-csv epcsv new-item ni");
/** PowerShell: these only look or count, whatever they are given, and these take a `{ … }` that is a command of its own. */
const PS_LOOKS = /^(get|compare|measure|select|sort|group|convertfrom|convertto)-\w+$|^format-(table|list|hex)$/;
const PS_BLOCK = /^(%|\?|foreach|foreach-object|where-object|if|while|do|switch|for|function|try|\d+)$/;
/** PowerShell: what follows these says how, and never which file. */
const PS_HOW = /^-(exclude|include|filter|encoding|itemtype|type|width|delimiter|stream|variable|erroraction|ea)$/i;
const PS_WHAT = /^-(value|inputobject|name)$/i;
/** `Env:PATH` looks like a file on another drive, and is none. */
const PS_DRIVE = /^(env|variable|function|alias|cert|hk\w\w):/i;
const GIT_READ = set("status diff log show blame shortlog grep");
/** Here git only takes note of files and leaves them as they are. */
const GIT_NOTES = /^(?:add|commit|reset|restore\b.* --staged\b(?!.* --worktree)|rm\b.* --cached)\b/;
/** Here it writes over files, puts them away or throws them out, and nobody has to name them. */
const GIT_REWRITES =
  /^(?:stash\b(?! (?:list|show|drop|clear)\b)|reset\b.* --(?:hard|merge|keep)\b|clean\b(?!.* (?:-\w*n|--dry-run))|checkout\b.* (?:-f|--force)\b|(?:apply|am)\b(?!.* --(?:check|stat|cached)\b))/;
/** It leaves alone what `.gitignore` names, unless it is told not to. And what is in a patch, nobody knows. */
const GIT_ALL = /^(?:add\b.* (?:-\w*f|--force)|clean\b.* -\w*[xX]|stash\b.* (?:-\w*a|--all)|(?:apply|am)\b)/;
/** To them `/app/x` and `web:/app/x` are on another computer. */
const REMOTE = /^(docker|podman|kubectl|ssh|scp|rsync)$/;
/** Not programs of their own, but the start of another command: in cmd.exe, and in bash. */
const PREFIX = set("call start else do");
const SH_PREFIX = set("if elif then else while until do ! exec command builtin eval");
const STARTER = set("npx bunx env cross-env sudo nohup time");
const SHELL = set("cmd powershell pwsh bash sh wsl");
/** What belongs to cmd.exe, or comes with Windows and reads its words the same way. */
const KNOWN = new Set([...SAY, ...READ, ...CHANGE, ...BOTH, ...COPY, ...PREFIX]);
/** cmd.exe does these itself, and they may be glued to what follows: `cd\Windows`, `del/q x`. */
const GLUED = /^(@*(?:echo|cd|chdir|pushd|type|dir|del|erase|rd|rmdir|md|mkdir|ren|rename|move|copy|mklink|start|cmd(?=\/)))([\\/].*)$/is;
/** The file they are given is a program, and running it does not change it. */
const RUNS = /^(node|python[\d.]*|py|tsx|ts-node|bun|deno|ruby|php|perl)$/;
/** A test run or a check reads what it is given, unless it is told to repair it, or to take what comes out now for what should. */
const CHECK = /^(--test|(test|lint|check|e2e)(:(?!fix|update|write)\S+)?|pytest|unittest|jest|vitest|mocha|ava|tape|tap|cypress|rspec|phpunit|pip[\d.]*|eslint|flake8|pylint|pyright|mypy|clippy|json\.tool|--check|--noemit)$/i;
const REPAIR = /^(--fix|--write|-u|--update\S*|--\S*-update\S*)$/i;
/** Makes things tidy or new, by itself or as in `npm run format`, `cargo fmt` and `ruff format`. */
const TIDY = /^(prettier|black|isort|format|fmt|fix|\S+:(fix|update|write)|update-\S+)$/i;
const RUNNER = set("npm pnpm yarn bun cargo dotnet deno go");
/** The list of what a project needs. These change it without saying so. */
const LISTS = new Map(
  Object.entries({
    npm: "package.json package-lock.json", pnpm: "package.json pnpm-lock.yaml", yarn: "package.json yarn.lock", bun: "package.json bun.lock", cargo: "Cargo.toml Cargo.lock",
    uv: "pyproject.toml uv.lock", poetry: "pyproject.toml poetry.lock", composer: "composer.json composer.lock", go: "go.mod go.sum", dotnet: "*.??proj",
  }),
);
/** The first kind only with a name behind it: `npm install` by itself takes the list as it is. */
const LISTING = /^(?:(?:install|add|uninstall|un|remove|rm|require|get|version|pkg (?:set|delete)) .|(?:init|update|upgrade|up|lock|audit fix|mod (?:tidy|init|edit))\b)/;
/** Words that write, in code on the command line. */
const WRITING = /(?<!std(?:out|err)\.)write|append|unlink|\brm|remove|rename|copy|truncate|mkdir|makedir|\bmove|\bopen\([^)]*,\s*(mode\s*=\s*)?['"][wax]/i;
/** What is called in code that only looks. Whatever else is called may do more. */
const READING =
  /^(require|import|log|print\w*|write|read\w*|exists\w*|\w*stat(sync)?|open|load\w*|parse\w*|stringify|dumps|keys|values|entries|items|map|filter|for_?each|find\w*|some|every|reduce|flat\w*|sort\w*|reverse|slice|split|join|trim\w*|strip|replace\w*|test|match\w*|includes|startswith|endswith|indexof|tostring|len|sum|min|max|str|int|list|dict|set|range|get|has|push|resolve|basename|dirname|extname|is(dir\w*|file)|glob\w*|walk|(list|iter|scan)dir|then|catch|count|date|number|string|regexp|if|for|while|function)$/i;
/** In PowerShell: `[IO.File]::WriteAllText(…)` and `$file.Delete()`. */
const PS_METHOD = /(?:::|\.)\w*(?:write|append|delete|move|copy|create)\w*\$\(\)/i;

// ---- what a command does with a file -----------------------------------------------------------

const gitWord = (args) => args.find((a, i) => !a.startsWith("-") && !/^-[cC]$/.test(args[i - 1] ?? ""));
/** `stash push -u`, without what stands before it. */
const gitLine = (args) => args.slice(args.indexOf(gitWord(args))).join(" ");
/** The program and what comes first behind it. `node node_modules/jest/bin/jest.js` is jest. */
const beginning = ({ program, args }) => [program, ...args.slice(0, 3).map((a) => (/node_modules/.test(a) ? programOf(a).replace(/\.[cm]?js$/, "") : a))];
const tidies = (c) => (RUNNER.has(c.program) ? beginning(c) : [c.program, c.args[0]]).some((w) => TIDY.test(w));
const repairs = (c) => c.args.some((a) => REPAIR.test(a));
/** `prettier -c` and `black --diff` only show what they would do. */
const checks = (c) => beginning(c).some((w) => CHECK.test(w)) || (tidies(c) && c.args.some((a) => /^(--?check|-c|-l|--list-different|--diff)$/.test(a)));
/** `sed -i` and `perl -pi -e`. */
const inPlace = ({ program, args }) => args.some((a) => (program === "gofmt" ? a === "-w" : /^(sed|perl|yq|g?awk)$/.test(program) && /^(-[a-z]*i|--in-?place)/i.test(a)));
/** `node -e "…"` */
const isCode = ({ args }, i) => /^-(\w*[ec]|p|-eval|-print)$/.test(args[i - 1] ?? "");
function codeDoes(code, program) {
  if (program === "perl" && /^s\W/.test(code)) return null; // `perl -pe "s/a/b/"`
  if (WRITING.test(code)) return "write";
  if (![...code.matchAll(/(\w+)\s*\(/g)].every(([, name]) => READING.test(name))) return "maybe";
  if (/open|read(?!dir)/i.test(code)) return "take";
  return /(require|import)\(['"][./]|from|dir|glob|walk/i.test(code) ? "check" : null; // or it only asks whether something is there
}
/** Whether this word says what to do, as in `npm run build` and `git log`. It is no file, even if there is a folder of that name. But `go run build/x.go` runs one. */
const isTask = ({ program, args }, i) =>
  program === "git" ? i === args.indexOf(gitWord(args)) || /^(ls-files|check-ignore)$/.test(gitWord(args)) : program === "gh" ? i < 2 : RUNNER.has(program) && (i === 0 || args[0] === "pkg" || (i === 1 && /^(run|task)$/.test(args[0]) && !/[\\/]|\.\w+$/.test(args[1])));
/** Where to put what comes out: `curl -sSLo x.json`, `--outfile=x`. But `-o wide` and `--output json` say how. */
function isOutput({ program, args }, i) {
  const [option, name = ""] = args[i].startsWith("-") ? args[i].split(/=(.*)/s) : [args[i - 1] ?? "", args[i]];
  if (/^(--?out(put)?-?(file|dir|path|document))$/i.test(option)) return name !== "";
  if (program === "git" && option === "-o") return false;
  return (/^(-o|--out(put)?)$/i.test(option) || (/^(curl|wget)$/.test(program) && /^(-\w+[oO]|-[cD]|--cookie-jar|--dump-header)$/.test(option))) && /[\\/.]/.test(name) && !name.includes("://");
}
/** What to look for is no file. It stands behind `-e` or comes first. */
function isPattern({ program, args, script }, i) {
  const git = program === "git" ? args.indexOf("grep") : -1;
  if (git < 0 && (!PATTERN.has(program) || (program === "find" && script))) return false;
  if (program === "sed" && /[rw]\s/i.test(args[i])) return false; // `r x` and `w x` in it do name one
  const [before, power] = [args[i - 1] ?? "", /^s(elect-string|ls)$/.test(program)];
  if ((power ? /^-patt\w*$/i : /^(-\w*e|--regexp|--expression)$/).test(before) || /^(--(regexp|expression)=|\/c:)/i.test(args[i])) return true;
  if (args.some((a) => (power ? /^-patt\w*$/i : /^(-\w*[ef]|--(regexp|expression|file)\b|\/[cg]:)/i).test(a))) return false;
  const free = (a, n) => n > git && !(script ? /^-/ : /^[/-]/).test(a) && !(power && /^-(?!case|simple|quiet|list|all|not|raw|noemph)/i.test(args[n - 1] ?? ""));
  return i === args.findIndex(free);
}
/** The words that name files, and are no options and nothing that belongs to one. */
const given = ({ args, script }) => [...args.keys()].filter((n) => !(script ? /^-/ : /^[/-]/).test(args[n]) && !(script && (PS_HOW.test(args[n - 1] ?? "") || PS_WHAT.test(args[n - 1] ?? ""))));

/** `tests/$f.txt` lies in `tests`, whatever `$f` is. */
export const lies = (word) => /^[^$`]*[\\/][^$`]*\$/.test(word);
/** Whether this is the first of them, or in one list with it: `a.txt, b.txt`. */
const isFirst = (c, i) => i === given(c)[0] || (/,$/.test(c.args[i - 1] ?? "") && isFirst(c, i - 1));

/** Which word says where a copied or moved thing goes, or -1. */
function target(c) {
  if (!COPY.has(c.program) && !/^(move|mv|move-item|mi)$/.test(c.program)) return -1;
  const names = given(c);
  return c.args.findIndex((a) => /^-des\w*$/i.test(a) || a === "-t") + 1 || (names.length > 1 ? names.at(c.program === "robocopy" ? 1 : -1) : -1);
}
/** What goes there. */
export const sources = (c) => given(c).filter((n) => n !== target(c)).map((n) => c.args[n]);

/**
 * What a command does with one of its words, or null if that is no file at all.
 *   read     reads it                                    into    puts something there, perhaps under its old name
 *   take     reads it, or some of what is in it          fill    puts there what comes out
 *   check    reads it, and nothing that is not named     repair  is told to change it, if it is there
 *   change   writes it or removes it                     write   is code that writes and names it
 *   both     reads it, and its name is gone or new       maybe   gets it. The rest nobody knows
 */
export function does(c, i) {
  const { program, args, script } = c;
  const [word, before] = [args[i], args[i - 1] ?? ""];
  if (c.how) return c.how;
  if (REMOTE.test(program) && /^(\/|[\w.@-]{2,}:)/.test(word)) return null; // on another computer
  if (SAY.has(program)) return program === "where" && /^\/r$/i.test(before) ? "read" : null;
  if (isTask(c, i) || (script && (PS_BLOCK.test(program) || PS_HOW.test(before) || PS_DRIVE.test(word)))) return null;
  // What `$x` stands for, nobody knows. But something that is there may be meant.
  const sure = (how) => (script && /[${]/.test(word) && !lies(word) ? "repair" : how);
  if (program === "find" && args.some((a) => /^-(delete|exec\w*)$/.test(a))) return "repair";
  if (isPattern(c, i)) return null;
  if (program === "sort" && /^[/-]o(utput)?$/i.test(before)) return "change";
  if (READ.has(program) || PS_LOOKS.test(program) || (LOOK.has(program) && !inPlace(c))) return "read";
  if (CHANGE.has(program)) return /^(attrib|icacls)$/.test(program) && args.length < 2 ? "read" : sure("change");
  if (i === target(c)) return sure(/^(robocopy|xcopy)$|-archive$/.test(program) ? "fill" : "into");
  if (BOTH.has(program)) return sure("both");
  if (COPY.has(program)) return "read";
  if (PUT.has(program) && (script || program.includes("-"))) return isFirst(c, i) ? sure("change") : null;
  if (isOutput(c, i)) return sure("fill");
  if (program === "git") return GIT_READ.has(gitWord(args)) ? "read" : GIT_NOTES.test(gitLine(args)) ? "take" : "repair";
  if (/^(gh|curl)$/.test(program) || (/^(docker|podman)$/.test(program) && args[0] === "build")) return "take";
  if (program === "cmake" && args[0] !== "-E") return before === "-B" ? "fill" : "check";
  if (program === "tar" && args.some((a, n) => (n ? /^-\w*c/ : /^-?\w*c/).test(a))) return /^-?\w*f$/.test(before) ? sure("change") : "take";
  if (/^(vue-)?tsc$/.test(program) && /^(-p|-b|--project|--build|--rootdir)$/i.test(before)) return "check";
  if ((checks(c) && !repairs(c)) || (program === "go" && !tidies(c))) return "check";
  if (RUNS.test(program)) {
    if (isCode(c, i)) return codeDoes(word, program);
    const file = args.findIndex((a, n) => !/^-|^run$/.test(a) && !/^-(\w*[mr]|-import|-require|-loader)$/.test(args[n - 1] ?? ""));
    if (i === file && !args.some((a, n) => isCode(c, n))) return "check";
  }
  if (/^[*/]$/.test(word) && /^[$\d(]/.test(args[i + 1])) return null; // `$_ * 2` in PowerShell
  return repairs(c) || tidies(c) || inPlace(c) ? "repair" : "maybe";
}

/**
 * In PowerShell and bash a `$x`, or what comes through a `|`, can stand for any name in the text. This says what may happen to it: "write",
 * "maybe", "take", or null if every name is spelled out where it is used.
 */
function vague(found) {
  const kinds = found.flatMap((c) => {
    const { program, args, word, writes } = c;
    const open = (w) => w.includes("$") && !lies(w);
    const of = args.map((a, i) => (open(a) ? does(c, i) : null)).filter((how, i) => how !== "read" || !/^\$*\(\)$/.test(args[i].replace("$()", "()")));
    if (((CHANGE.has(program) || BOTH.has(program) || /^(set|add)-content$|^[sa]c$/.test(program)) && !sources(c).length) || writes.some(open) || PS_METHOD.test(word)) of.push("repair");
    if (word.includes("::")) of.push("take");
    return of;
  });
  return kinds.includes("repair") ? "write" : kinds.includes("maybe") ? "maybe" : kinds.some(Boolean) ? "take" : null;
}

/** Whether a word can say what the command works on. An option cannot, and neither can the `x.js` of `--config x.js`. */
export const isAim = ({ program, args }, i) =>
  program === "git" ? !/^(apply|am)$/.test(gitWord(args)) : program !== "patch" && !args[i].startsWith("-") && (!/^(-[cgkmpt]|--\S+)$/.test(args[i - 1] ?? "") || REPAIR.test(args[i - 1]));

/** What a command does to this whole folder although it does not say so: "take", "rewrite" or null. */
export function unsaid(c) {
  if (c.how) return c.how === "write" ? "rewrite" : null;
  if (c.program === "git") return GIT_REWRITES.test(gitLine(c.args)) ? "rewrite" : /^add\b.* (?:-\w*A|--all)/.test(gitLine(c.args)) ? "take" : null;
  if (KNOWN.has(c.program) || LOOK.has(c.program) || makes(c).length) return null;
  if (checks(c)) return repairs(c) ? "rewrite" : null;
  return tidies(c) || c.program === "patch" || c.args.some((a) => /^--(fix|write)$/.test(a)) ? "rewrite" : null;
}

/** The files a command writes without a word: `npm install x` the list of what the project needs, and `curl -O https://x.org/a.json` an `a.json`. */
export function makes({ program, args, at }) {
  if (program === "curl" ? args.some((a) => /^(-[fgijkLnNRJsSv#]*O\w*|--remote-name)$/.test(a)) : program === "wget" && !args.some((a) => /^(-\w*O|--output-document|--spider)/.test(a))) {
    return args.filter((a) => /^https?:\/\//i.test(a)).map((a) => a.split(/[?#]/)[0].split("/").slice(3).pop() || "index.html");
  }
  if (/^(ncu|npm-check-updates)$/.test(program) && args.includes("-u")) return ["package.json"];
  const words = args.filter((a, i) => !a.startsWith("-") && !/^--(registry|workspace|omit|include|loglevel)$/.test(args[i - 1] ?? ""));
  if (!LISTS.has(program) || !LISTING.test(words.join(" ")) || args.some((a) => /^(-g|--global|--no-save|--dry-run)$/.test(a)) || (program === "cargo" && words[0] === "install")) return [];
  return LISTS.get(program).split(" ").map((file) => (at ? `${at}/${file}` : file));
}

/** Goes through folders by itself. */
export const goesDown = ({ program, args }) =>
  COPY.has(program) || program === "rg" || (/^(findstr|grep|diff|del|erase|attrib|forfiles)$/.test(program) && args.some((a) => /^(\/s|-\w*r\w*|--recursive)$/i.test(a)));
/** `rg KEY` and `grep -r KEY` look through this folder without being told which. */
export const looksHere = (c) => /^(rg|grep)$/.test(c.program) && goesDown(c) && c.args.filter((a) => !a.startsWith("-")).length < 2;
/** Whether it leaves alone what `.gitignore` names, and whether it does so with every `.name`, too. */
export const skips = ({ program, args }) => ({
  ignored: program === "git" ? !GIT_ALL.test(gitLine(args)) : program === "rg" && !args.some((a) => /^(-u+|--no-ignore\S*|--unrestricted)$/.test(a)),
  hidden: program === "rg" && !args.some((a) => /^(-uu+|-\.|--hidden)$/.test(a)),
});

// ---- command lines -----------------------------------------------------------------------------

export const plain = (word) => word.replaceAll('"', "").replace(/^'(.*)'$/s, "$1");
export const programOf = (word) =>
  slash(plain(word)).split("/").pop().replace(/^@+/, "").replace(/\.(exe|cmd|bat|com|ps1)$/i, "").toLowerCase();

/** `src/{a,b}.js` is two names, to bash and to programs like prettier. */
export function braces(word) {
  const names = [word];
  for (let i = 0; i < names.length; ) {
    const name = names[i];
    const found = [...name.matchAll(/\{([^{}\s"':]*)\}/g)].find((m) => m[1].includes(","));
    if (!found) i++;
    else names.splice(i, 1, ...found[1].split(",").map((x) => name.slice(0, found.index) + x + name.slice(found.index + found[0].length)));
    if (names.length > 500) throw new CannotTell("there are too many `{ }` in it");
  }
  return names;
}

/**
 * The commands in one line: `{ program, word, args, reads, writes, script, before, after, here }`. `reads` and `writes` are for `<` and `>`.
 * `script` is set for what PowerShell ("ps") or bash ("sh") is given: there a `;` ends a command, and `'` is a quote. `before` and `after` say what
 * stands next to it, such as `&&`. `here` is the same for all that share one folder, so that a `cd` counts for each of them: `up` is what it
 * stands in, and `own` says that it cannot lead that one elsewhere.
 */
export function commands(line, depth = 0, script = "", up = null, own = false) {
  const found = [], here = { up, own };
  let before = "";
  let words = [], reads = [], writes = [], inner = [], word = "", quote = "", to = null, open = 0, empty = false, lost = 0;
  const wordEnds = () => {
    if (!word && !empty) return;
    const file = { "<": reads, ">": writes, "&": [] }[to];
    file ? file.push(plain(word)) : words.push(...(script === "sh" && !empty ? braces(word) : [word]));
    [word, to, empty] = ["", null, false];
  };
  const commandEnds = (after) => {
    wordEnds();
    if (words.length + reads.length + writes.length) {
      const [first, ...more] = unwrap(words, depth, script, here);
      found.push({ ...first, reads, writes }, ...more);
    }
    for (const [text, given] of inner) found.push(...commands(text, depth + 1, script, here).filter((c) => !given || c.inner).map((c) => ({ ...c, inner: true })));
    for (let i = found.length - 1; i >= 0 && !(found[i].here === here && "before" in found[i]); i--) if (!found[i].here) Object.assign(found[i], { here, before, after });
    [words, reads, writes, inner, to, before] = [[], [], [], [], null, after];
  };
  const escape = { "": "^", ps: "`", sh: "\\" }[script];
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (c === escape && !(quote && (quote === "'" || !script || (script === "sh" && !/[$`"\\]/.test(line[i + 1]))))) word += /[\r\n]/.test(line[i + 1] ?? "\n") ? "" : line[++i];
    else if (c === quote || (!quote && (c === '"' || (script && c === "'")))) {
      [quote, word, empty] = [quote ? "" : c, script ? word : word + c, Boolean(script)]; // `''` is a word, too
    } else if (script && /[({`]/.test(c) && (!quote || (quote === '"' && (c === "`" || line[i - 1] === "$"))) && !(c === "{" && script === "sh" && /\S/.test(line[i + 1])) && lost < 20) {
      // What stands in brackets is a command of its own: `echo (type x)`, `"$(cat x)"`, `% { del x }`. What comes of it, nobody knows.
      const end = closes(line, i, escape);
      if (end < 0) [word, lost] = [word + c, lost + 1];
      else {
        // What a method is given, as in `$x.Replace("a", "b")`, is no command.
        inner.push([line.slice(i + 1, end), script === "ps" && c === "(" && /(\.|::)\w+$/.test(word)]);
        [word, i] = [`${word}$()`, end];
      }
    } else if (quote) word += c;
    else if (c === "<" || c === ">") {
      if (/^\d$/.test(word)) word = ""; // `2>`
      wordEnds();
      to = c;
    } else if (c === "&" && to && !word) to = "&"; // `>&1`
    else if (/[&|\r\n]/.test(c) || (c === ";" && script)) commandEnds(/[&|]/.test(c) && line[i + 1] === c ? c + line[++i] : c);
    else if (c === "(" && !script && (!words.length || /^@?(if|for|else|do)$/i.test(words[0]))) {
      commandEnds(c);
      open++;
    } else if (c === ")" && open) {
      commandEnds(c);
      open--;
    } else if (/\s/.test(c)) wordEnds();
    else word += c;
  }
  commandEnds("");
  return found.map((c) => ({ reads: [], writes: [], script, ...c }));
}

/** Where the bracket at `from` is closed, or -1. */
function closes(line, from, escape) {
  if (line[from] === "`") return line.indexOf("`", from + 1);
  let [deep, quote] = [0, ""];
  for (let i = from; i < line.length; i++) {
    const c = line[i];
    if (c === escape && quote !== "'") i++;
    else if (quote) quote = c === quote ? "" : quote;
    else if (/["']/.test(c)) quote = c;
    else if (/[({]/.test(c)) deep++;
    else if (/[)}]/.test(c) && --deep === 0) return i;
  }
  return -1;
}

const NOTHING = { program: "", word: "", args: [] };

/** Look through `call`, `if exist x …`, `cmd /c "…"` and the like at what really runs. */
function unwrap(words, depth, script, here) {
  if (!words.length) return [NOTHING];
  if (depth > 8) throw new CannotTell("one program starts another in it too often");
  let [first, ...rest] = words;
  // `$x = git push` and `X=1 git push` run what comes after it.
  if (script && /^\$?[\w:.]+=|^\$/.test(first)) {
    const value = first.includes("=") ? (first.startsWith("$") ? [first.replace(/^[^=]*=/, ""), ...rest] : rest) : /^[-+]?=$/.test(rest[0]) ? rest.slice(1) : null;
    if (value) return unwrap(value.filter(Boolean), depth + 1, script, here);
  }
  // `type,x` and `type.x` are `type x` to cmd.exe.
  const glued = script ? null : (GLUED.exec(first) ?? /^((?:"[^"]*"|[^",;=])+)[,;=](.*)$/s.exec(first) ?? /^(@*[a-z]+)(\.(?!exe$).*)$/i.exec(first));
  if (glued && (/[,;=\\/]/.test(first) || KNOWN.has(programOf(glued[1])))) [first, rest] = [glued[1], [glued[2], ...rest]];
  const program = programOf(first);
  const from = (n) => unwrap(rest.slice(n), depth + 1, script, here);
  /** What may not happen, or happens elsewhere: "perhaps" or "aside". */
  const only = (when, list) => list.map((c) => ({ when, ...c }));
  const firstWord = (skip) => Math.max(rest.findIndex((w) => !skip.test(w)), 0);
  if (program === "if" && !script) {
    let i = 0;
    while (/^(\/i|not)$/i.test(rest[i] ?? "")) i++;
    return only("perhaps", from(i + (/^(exist|errorlevel|defined)$/i.test(rest[i] ?? "") ? 2 : (rest[i] ?? "").includes("==") ? 1 : 3)));
  }
  if (program === "start" && rest.length > 1 && rest[0].startsWith('"')) rest = rest.slice(1); // the title
  if ({ "": PREFIX, sh: SH_PREFIX }[script]?.has(program)) return only(/^(start|!)$/.test(program) ? "aside" : "perhaps", from(program === "start" ? firstWord(/^\//) : 0));
  if (script === "ps" && /^(start-process|saps|start)$/.test(program)) {
    // `Start-Process cmd -ArgumentList '/c', 'del x' -WindowStyle Hidden`: all but its own options is the command.
    const said = rest.filter((w, i) => !/^-(file|arg|nonew|wait|pass|window|verb|working|redirect)/i.test(w) && !/^-(window|verb|working|redirect)/i.test(rest[i - 1] ?? ""));
    const found = commands(said.join(" ").replaceAll(",", " "), depth + 1, script, here, true);
    return found.length ? found : [NOTHING];
  }
  // To a real program `\"` is a quote like any other. What belongs to cmd.exe takes the `\` for a part of the name.
  const told = rest.flatMap((w) => {
    if (!KNOWN.has(program)) return plain(w.replaceAll('\\"', "'"));
    return !script && /^(\/\w([:-]\w+)?){2,}$/.test(w) ? w.match(/\/[^/]+/g) : plain(w); // `/s/q` are two options
  });
  const args = /^(git|gh)$/.test(program) ? unspoken(told) : told;
  // `npm --prefix web test` is `npm test`, only elsewhere.
  const moved = RUNNER.has(program) ? args.findIndex((a) => /^(--(prefix|cwd|dir)|-C)$/.test(a)) : -1;
  const [, at] = moved < 0 ? [] : args.splice(moved, 2);
  if (/^(npm|pnpm|yarn|bun)$/.test(program) && /^(i|add)$/.test(args[0])) args[0] = "install"; // the same word to them
  // `xargs rm` is `rm $x`, and `xargs -I{} cp {} docs` is `cp $x docs`. By itself it only says what it gets.
  if (program === "xargs") {
    const start = rest.findIndex((w) => !/^(-.*|\d+|\{\})$/.test(w));
    const more = start < 0 ? ["echo"] : rest.slice(start);
    return unwrap(more.some((w) => w.includes("{}")) ? more.map((w) => w.replaceAll("{}", "$x")) : [...more, "$x"], depth + 1, script, here);
  }
  // The new name belongs in the folder of the old one.
  const renamed = /^ren(ame(-item)?)?$|^rni$/.test(program) ? args.findLastIndex((a) => !/^[-/]/.test(a)) : -1;
  const [folder] = /^.*[\\/]/.exec(args.find((a, i) => i < renamed && /^[^-/].*[\\/]/.test(a)) ?? "") ?? [""];
  if (folder && !/[\\/]/.test(args[renamed])) args[renamed] = folder + args[renamed];
  const own = { program, word: plain(first), args, at };
  // `told`: what comes after it says better what is done.
  if (STARTER.has(program) && rest.length) return [{ ...own, told: true }, ...from(firstWord(/^-|^\w+=/))];
  const module = /^(py|python[\d.]*)$/.test(program) ? rest.indexOf("-m") : -1;
  if (module >= 0 && !rest.slice(0, module).some((w) => /\.pyw?$/i.test(w))) return [{ ...own, told: true }, ...from(module + 1)];
  if (!SHELL.has(program)) return [own];
  // What a shell is given is a command line again.
  const text = rest.join(" ");
  if (program === "cmd") {
    const said = /^(?:\s*\/[^ck/\s][^/\s]*)*\s*\/[ck](.*)$/is.exec(text)?.[1].trim().replace(/^"(.*)"$/s, "$1");
    return [{ ...own, told: true }, ...(said ? commands(said, depth + 1, "", here, true) : [])];
  }
  const kind = /^p/.test(program) ? "ps" : "sh";
  const option = rest.findIndex((w) => /^-(\w?c|com\w*)$/i.test(w));
  const said = filled(rest.slice(option >= 0 ? option + 1 : firstWord(/^-/)).join(" ").replace(/^"(.*)"$/s, "$1").replace(/(\\+)"/g, (_, b) => "\\".repeat(b.length >> 1) + '"'), kind);
  const found = commands(said, depth + 1, kind, here, true);
  const how = vague(found);
  // Where it goes to is not what it works on.
  const works = (a) => filled(a, kind).replace(/\b(cd|set-location|push-location|pushd)\s+(?:-path\s+)?("[^"]*"|'[^']*'|[^\s;&|]+)/gi, "$1");
  return [{ ...own, args: args.map(works), how, told: !how }, ...found];
}

/** What stands behind `-m` is something to say, and names nothing. */
const unspoken = (args) =>
  args.filter((a, i) => !/^(-\w*m|--(message|title|body|notes|grep))$/.test(args[i - 1] ?? "") && !/^--(message|title|body|notes|grep)=/.test(a));

// ---- what stands for something else ------------------------------------------------------------

const HOME = /\$\{?(?:env:)?HOME\b\}?/gi;
const HERE = /(\$\{?PWD\b\}?|\$?\((pwd|get-location|gl)\))(\.Path\b)?/gi;
/** Harewire gives these to the shell and to this plugin alike. */
const FOLDERS = "TEMP|TMP|APPDATA|LOCALAPPDATA|PROGRAMDATA|PROGRAMFILES|COMMONPROGRAMFILES|SYSTEMROOT|SYSTEMDRIVE|WINDIR|COMSPEC|USERPROFILE|HOMEDRIVE|HOMEPATH";
/** All that has a name in the environment, and what cmd.exe adds to it. */
const SET = { ERRORLEVEL: "0", RANDOM: "0", DATE: "0", TIME: "0", CD: "" };
for (const [name, value] of Object.entries(process.env)) SET[name.toUpperCase()] = value;
const NAMES = Object.keys(SET).map((n) => n.replace(/[()]/g, "\\$&")).join("|");
const STANDS = new RegExp(`%(${NAMES})%`, "gi");
/** `%CD:~0,2%` and the like are a part of it. */
const PART = new RegExp(`%(((${NAMES}):[^%]+)|=[a-z]:|__cd__|__appdir__|cmdcmdline)%`, "i");
/** What cmd.exe puts in for `%TEMP%` and the like before it does anything else. What it does not know stays as it is. */
export const spelledOut = (line, folder) => line.replace(STANDS, (_, name) => SET[name.toUpperCase()] || folder);
/** `find src -name "a*" -exec rm {} +` says the same as `echo (every a* in src) | xargs rm`. If it looks elsewhere, that counts, too. */
function foundBy(all, folder, how) {
  const [, told, run] = /^(.*?)\s-exec(?:dir)?\s+(.*)$/s.exec(how) ?? [null, how, ""];
  const names = [...told.matchAll(/(?<!(?:!|-not)\s+)-i?name\s+(["']?)([^\s"']+)\1/g)].map((m) => `${folder.replace(/\/+$/, "")}/**/${m[2]}`);
  if (!names.length) return all;
  const then = / -delete\b/.test(told) ? "rm" : run.replace(/\s*(\\|\+)?\s*$/, "");
  return `${/^(\.\.|[/~]|\w:)/.test(folder) ? `ls ${folder}; ` : ""}echo ${names.join(" ")}${then && ` | xargs -I{} ${then}`}`;
}
/** What PowerShell and bash put in for some words is known: `~` for the home folder, `.` for this one, and `%TEMP%` for what the environment says. */
export function filled(text, script) {
  text = text.replace(HOME, "~").replace(HERE, ".");
  if (script === "ps") {
    return text
      .replace(new RegExp(`\\$\\{?env:(${FOLDERS})\\b\\}?`, "gi"), "%$1%")
      .replace(/\bJoin-Path\s+(?:-Path\s+)?(['"]?)([^\s'"$()]+)\1\s+(?:-ChildPath\s+)?(['"]?)([^\s'"$()]+)\3/gi, "'$2/$4'")
      .replace(/(?<=\s)\(\s*('[^'()]*')\s*\)/g, "$1");
  }
  text = text.replace(/\bfind\s+([^\s|;&-]\S*)([^|;&]*)/g, foundBy);
  return text
    .replace(new RegExp(`\\$\\{?(${FOLDERS})\\b\\}?`, "g"), "%$1%")
    .replace(/(^|[\s"'=(])\/(?:mnt\/|cygdrive\/)?([a-z])(?=\/)/gi, "$1$2:") // `/c/Users`
    .replace(/(^|[\s"'=(])\/([a-z])(?=[\s"')]|$)/gi, "$1$2:/")
    .replace(/(^|[\s"'=(])\/(?=(?:etc|home|root|tmp|usr|var|opt|proc)\b)/g, "$1//bash/");
}

/** What in this line stands for something that only cmd.exe will know. */
export function hidden(line) {
  // Whatever it stands for, `echo %X%` only says it.
  const bare = line.replaceAll("^", "").replace(/(?<=^|[&|(])\s*@?(?:echo|title|rem|set)\b[^&|<>]*/gi, "");
  // `%i` in a loop does, and so does what was `set` before. Any other `%X%` that is still there is nothing to cmd.exe either.
  if (/\b(for|call)\b.*%/is.test(bare) || (/\bset\b/i.test(line) && /%[^%]+%/.test(bare)) || PART.test(bare)) return "`%` in it stands for something else";
  if (/!\w[^!]*!/.test(bare) && /\/v/i.test(bare)) return "`!` in it stands for something else";
  // -EncodedCommand may be cut short anywhere. What follows after -Command or -File is no option of PowerShell itself.
  for (const [, options] of bare.matchAll(/\b(?:powershell|pwsh)(?:\.exe)?"?((?:\s+["']?[-/\u2013\u2014]\w+["']?(?:\s+[^-/\s]\S*)?)*)/gi)) {
    for (const option of options.toLowerCase().match(/(?<=\s["']?[-/\u2013\u2014])\w+/g) ?? []) {
      if (option === "ec" || "encodedcommand".startsWith(option)) return "it holds a command in code";
      if (/^[cf]/.test(option)) break;
    }
  }
  return null;
}
