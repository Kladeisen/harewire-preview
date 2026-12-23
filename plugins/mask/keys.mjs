// Finds keys and passwords, as places `[from, to]`. Some have a shape of their own, such as ghp_…. The others are given away by
// the name in front of them: DB_PASSWORD=…, "apiKey": "…", <password>…</password>, --token …, setPassword("…").

// ---- does it look like a key? ------------------------------------------------------------------

/** What stands where a key could be, but is none: `<your key>`, `${TOKEN}`, `$(cat key)`, `[redacted]`, `****`, `changeme`, `string`, `12`. */
const EMPTY = new RegExp(`^(?:${[
  "(.)\\1*", "-?[\\d.]{1,5}", "<\\/?[\\w .:/-]*>?", "\\[[\\w .-]*\\]?", "\\$\\{[\\w.:?-]*\\}?", "\\{[\\w.:?-]*\\}", "\\$?\\{\\{.*", "\\$\\([a-z<][\\w .\\/-]*\\)?", "%\\w+%", "%[a-z]", "%\\(\\w+\\)s",
  "your\\W.*", "(?:my|the|new|old|user)?\\W?(?:passw(?:or)?d|passord|passwort|kennwort|pass|pwd|secret|token|key|credentials?)(?:str(?:ing)?)?", "change_?me",
  "(?:string|str|text|bool|boolean|number|int|any|bytes|none|null|nil|undefined|true|false|yes|optional|required|unset|empty|hidden|redacted|example)\\W*",
].join("|")})$`, "i");
/** The name of a variable, an address with nothing secret in it, or a template: `AWS_ACCESS_KEY`, `/v1/oauth/token`, `${user}:${password}`. */
const POINTER = /^(?:\$?[A-Z]+\d*[A-Z]*(?:_(?:[A-Z]+\d*[A-Z]*|\d+))+|\$[A-Z\d_]+|\$[a-z_]\w{0,4}|(?:[a-z]+:\/)?\/[a-z\d._~\/:-]*)$|\$\{[^{}]*\}/;
const literal = (text) => text.length > 2 && !EMPTY.test(text) && !POINTER.test(text) && !(/^(?:\$\w+$|[a-z]+:\/\/|(?:[A-Za-z]:)?[\\\/][\w.~\\\/:$@%{}-]*$)/.test(text) && wordy(text));

/** The pairs of letters that most names are made of, counted in real packages. In a text drawn by lot they are rare. */
const PAIRS = new Set(("on re er es te ti en nt at se et st in io de co ar ra ed ta ns ea le am or ge tr al ro pa to ec me ve it li an ag ma po fi ts ch ct sp da ss ri pr ol na ut ng em is be si ce pe " +
  "he lo nd ad ac id rs rt el th ep so nc om ca il ke ev ou pt un ck bl ex ms ic ur ll tp op as sa cr ne ig tt ty sc ef lt oo ni oc mi au ul di od rr ab tc nf im vi mp ue yp rc ie ai qu ap su us ia pu ha rm pl la eb").split(" "));
/** How many of its pairs of letters are of that kind, from 0 to 1. The first hundred characters are enough to tell. */
function common(text) {
  const pairs = (text.slice(0, 100).toLowerCase().match(/[a-z]{2,}/g) ?? []).flatMap((run) => Array.from({ length: run.length - 1 }, (_, i) => run.slice(i, i + 2)));
  return pairs.filter((p) => PAIRS.has(p)).length / pairs.length || 0;
}
/** Made of words, as names, paths and addresses are: `createdAt`, `x-request-id`, `projects/shop/secrets/db`. In letters drawn by lot
 *  the case changes all the time, so what lies between two changes is short: `VEBcoOOMuyTUTrWhf`. */
function wordy(text) {
  const digits = text.replace(/\D/g, "").length;
  if (digits * 3 >= text.length || (text.match(/[A-Za-z]\d+(?=[A-Za-z])/g) ?? []).length > 1) return false; // abc12345, a1b2c3
  const pieces = text.match(/[A-Z]+(?![a-z])|[A-Z]?[a-z]+/g) ?? [];
  if (/[a-z][A-Z]|[A-Z]{2}[a-z]/.test(text) && common(pieces.join(" ")) * pieces.join("").length < 2 * pieces.length) return false;
  return common(text) >= 0.5;
}

/** A piece of a program: `user.password`, `Type::NAME`, `getToken()`, `parts[2].trim();`, `fetch(url,`, `Option<String>`, `&[u8;`, `vec![1]`, `/^\w+$/`. */
const code = (text, goesOn) => program(text, goesOn) && (common(text) >= 0.3 || text.replace(/[^A-Za-z]/g, "").length < 7); // and not in such words as Uk({B-_qBS(
function program(text, goesOn = false) {
  if (/^[&*!]*[A-Za-z_$][\w$]*(?:(?:\??\.#?|::|->)[A-Za-z_$][\w$]*)+[;,)\]}!]*$/.test(text) || /^[&*]*[\w:]*[a-z_]![(\[{]|\\[sdwbSDWB]|\[\^[^\]]*\]|^\/.*\/[dgimsuvy]*[;,)]*$/.test(text)) return true;
  if (/[#%@^~]|[)\]}][A-Za-z\d]|[^=-]>[A-Za-z\d]/.test(text) || !/^[&*!]*(?:[A-Za-z_$][\w$.:?]*)?[(\[<]/.test(text)) return false;
  // Its brackets are closed in the right order, or it goes on. In xK9(mQ2 a bracket just stands there.
  const open = [];
  for (const c of text.replace(/[=-]>/g, "").replace(/[;,]+$/, "")) {
    if ("([{<".includes(c)) open.push(")]}>"["([{<".indexOf(c)]);
    else if (")]}>".includes(c) && open.pop() !== c) return false;
  }
  return !open.length || goesOn || /[(\[{<,;]$/.test(text);
}

/** `x-goog-api-key`, `sha256`, `ed25519`, `2026-12-23`, `131072`: the name of something, or a number. */
const THING = /^(?:[\w-]*[_-](?:key|token|secret|password|auth)|(?:sha|md|aes|rsa|hmac|hs|rs|es|ps|ed|x|utf|base|oauth)-?\d{1,5}(?:[a-z]{1,7})?(?:[-_][a-z]{1,7})*|-?v?[\d_]+(?:[-.:\/]\d+)*)$/i;
/** As if drawn by lot. A name such as SORT_KEY or `token` alone proves nothing, so what follows must look like a key. */
function random(text) {
  if (text.length < 4 || !literal(text) || THING.test(text)) return false;
  const signs = new Set(text.match(/[^\w.~:\/-]/g)).size;
  if (signs) return text.replace(/[^A-Za-z\d]/g, "").length > 4 && (/\d/.test(text) || signs > 1 || !wordy(text)) && !code(text);
  if (!/\d/.test(text)) return text.length > 9 && !wordy(text);
  return !/[-_.:\/]./.test(text) || !wordy(text) || /^[A-Z][a-z]+[-_.]\d+$/.test(text); // Sommer_2026
}
/** Good enough in the middle of anything. `password2` and `x1` are names. */
const odd = (text) =>
  text.length > 3 && literal(text) && !code(text) && (!THING.test(text) || /^\d{6,12}$/.test(text)) && !/^[\w$]*(?:pass|token|secret|key|credential)[a-z_$]*\d{0,2}$/i.test(text) &&
  (/\d/.test(text) || (text.length > 9 && /[!@#$%^*~]/.test(text)));

// ---- by the name in front of it ----------------------------------------------------------------

const BY = "api|access|private|secret|encryption|encrypt|auth|license|account|signing|master|client|consumer|app|service|shared|storage|webhook|deploy|session|subscription";
/** The first group is sure. The others are also words of parsers, tables and maps. (No `(?i:…)` here: this Node then overlooks AccountKey.) */
const NAMES = new RegExp(
  `(passw(?:or)?d|passord(?:et)?|passwort|kennwort|passphrase|passcode|secret|pass|pwd)|token|credentials?|authorization|auth|(?:${BY})[ _-]?(?:access[ _-]?)?key|(?<=[a-z\\d]_)key`, "gi");
/** What may still belong to the name: SECRET_KEY, PASSWORD_PROD, password2, secret_key_base, client-key-data. */
const MORE = /(?:[_-]?(?:\d{1,3}|[A-Z]{2,10}|[Kk]ey|[Bb]ase(?:64)?|[Dd]ata|[Vv]alue|[Ss]tring|[Hh]ash|[Cc]onfirm(?:ation)?|[Oo]ld|[Nn]ew|[Pp]rod|[Dd]ev|[Tt]est)){0,2}(?![A-Za-z\d])/y;
/** Not `bypass`, `compass`, `author`, and of all that ends in `_key` only SORT_KEY and the like. */
function named(text, m) {
  const [word, before] = [m[0], text[m.index - 1] ?? ""];
  if (/^key$/i.test(word)) return word === "KEY";
  if (!/^(?:pass|pwd|auth)$/i.test(word) || !/[A-Za-z]/.test(before)) return true;
  return /[a-z]/.test(before) ? /^[A-Z]/.test(word) : word === "PASS";
}

const QUOTE = "\\\\*[\"'`]"; // "…" and also \"…\" in a text in quotes
const QUOTED = `(?<quote>${QUOTE})(?<value>(?:(?!\\k<quote>)(?:\\\\.|[^\\s\\\\])){3,9000})\\k<quote>`;
const END = `(?:${QUOTE})?[\\])]{0,2}\\??`; // of the name: "password", env["PASSWORD"], password?
const SIGN = "[ \\t]*(?:=>|:=|={1,3}|:(?!:))[ \\t]*";
const way = (...parts) => new RegExp(parts.join(""), "y");
/** password = "…"   const TOKEN: string = `…`   password = env.PASSWORD || "…"   secret = Buffer.from("…"), but not (token) => … */
const SET = way("(?!\\)\\s*=>)", END, `(?:(?:[ \\t]*:)?[ \\t]*[A-Za-z][\\w<>.]{0,30}(?=[ \\t]*:?=))?${SIGN}`,
  `(?:[\\w.\\[\\]"']{1,60}[ \\t]*(?:\\|\\||\\?\\?|or)[ \\t]*)?(?:(?<call>(?:new )?[\\w.:]{1,30}\\()|[A-Za-z]{1,2})?`, QUOTED);
/** <add key="Password" value="…"/>   { "key": "password", "value": "…" } */
const PAIR = way(QUOTE, `\\s{0,99},?\\s{0,99}(?:${QUOTE})?[Vv]alue(?:${QUOTE})?\\s*[:=]\\s*`, QUOTED);
/** define('DB_PASSWORD', '…')   setPassword("…") */
const CALL = way(`(?:${QUOTE}\\s*,|\\()\\s*`, QUOTED);
/** <password>…</password>   <entry key="password">…</entry> */
const ELEMENT = way(`(?<quote>${QUOTE})?\\s*>\\s*(?<value>[^<\\s]{3,4000})\\s*<\\/`);
/** PASSWORD=…   password: …   ${PASSWORD:-…}   and in the settings of a container: - name: PASSWORD, on the next line value: … */
const PLAIN = way(END, `(?:${SIGN}|:-|[ \\t]*\\r?\\n[ \\t]*value:[ \\t]*)`);
/** Up to a blank, a quote, a written \n or a closing tag. In the middle of a line also not over `,user=` or `&page=`, among settings in one line
 *  only up to the next `;`, and in an address up to the next `&`. */
const MOST = 300; // is enough to see what it is
const upTo = (stop, not = "") => new RegExp(`(?:(?!\\\\[nrt]|<\\/[A-Za-z][\\w:.-]{0,60}>${stop})[^\\s"'\`${not}]){1,${MOST}}`, "y");
const [LINE, WORD, PART, QUERY] = [upTo(""), upTo("|[;&,][\\w .-]{1,40}="), upTo("", ";"), upTo("", "&#<>")];
/** A line of a settings file. There is no program in it, so anything can be a password. */
const SETTING = /(?:[\r\n]|\\n)[ \t]*(?:export[ \t]+|set[ \t]+|ENV[ \t]+|-[ \t]+)?[A-Z][A-Z\d_]*$/;

/** The key that belongs to the name between `start` and `end`, as `[from, to]`. */
function after(text, start, end, sure) {
  const at = (expression, from = end) => {
    expression.lastIndex = from;
    return expression.exec(text);
  };
  const guess = (value) => (sure && odd(value)) || random(value);
  const m = at(SET) ?? at(PAIR) ?? at(CALL) ?? at(ELEMENT);
  if (m) {
    const { value, call, quote } = m.groups;
    const from = m.index + m[0].lastIndexOf(value);
    const clear = sure && !call && (quote ? !/^\(|^\W*,|>/.test(m[0]) : true);
    return (clear ? literal : guess)(value) && [from, from + value.length];
  }

  const before = `${start > 80 ? "x" : "\n"}${text.slice(Math.max(0, start - 80), end)}`;
  // On a command line, and in a .netrc.
  const option = /--[\w-]*$/.test(before) || (sure && /\slogin\s+\S+\s+password$/.test(before));
  const sign = at(PLAIN) ?? (option ? at(/[ \t]+["']?/y) : undefined);
  if (!sign) return;
  const from = sign.index + sign[0].length;
  const line = at(LINE, from)?.[0];
  if (!line) return;
  const ends = (length) => /^[ \t]*(?:[\r\n]|$|\\[nr]|#)/.test(text.slice(from + length, from + length + 20));
  // Up to the end of the line it is one word. What is very long is one if it looks like base64, and then goes on to its end.
  const long = line.length === MOST;
  const one = long ? /^[\w+\/=-]+$/.test(line) : ends(line.length);
  const setting = sign[0] === "=" && SETTING.test(before) && !/["'`]/.test(text[from + line.length]);
  const query = /[?&][\w.-]*$/.test(before);
  const own = one && /(?:[\r\n]|\\n)[^\r\n=?&;(]{0,79}$/.test(before); // password: … on a line of its own
  const connection = /=[^;"'\r\n]*;[ \t]*\w*$/.test(before); // Server=…;Password=…;
  const header = /["'][\w-]+$/.test(before) && sign[0].includes(":"); // "X-Api-Key: …"
  const word = setting || own || option || header ? line : at(query ? QUERY : connection ? PART : WORD, from)?.[0];
  if (!word) return;
  // What closes something that was opened before it does not belong to it.
  let value = word;
  if (!setting) while (/[,;:]$/.test(value) || (/[)\]}]$/.test(value) && !/[(\[{]/.test(value))) value = value.slice(0, -1);
  const place = () => [from, from + (long ? at(/[^\s"'`]*/y, from)[0] : value).length];
  if (setting || option || query) return (sure ? literal : random)(value) && place();
  if (code(word, /^[ \t]+[^\s#]/.test(text.slice(from + word.length, from + word.length + 9)))) return;
  const next = text[from + word.length];
  const whole = (own && value === line) || (next !== undefined && next === /(["'`])[\w-]*$/.exec(before)?.[1]);
  if (sure && literal(value) && ((whole && (/[^A-Za-z_$]/.test(value) || /: /.test(sign[0]))) || connection)) return place();
  if (whole || connection) return random(value) && place();
  // In the middle of anything.
  if (/^[\w$.#?!]+$/.test(value) && wordy(value) && !sure) return;
  return ((odd(value) && (sure || random(value))) || (/^\w{12,}$/.test(value) && random(value) && common(value) < 0.3)) && place();
}

// ---- by its own shape, or by its place ---------------------------------------------------------

/** Where a word can begin. After the `\n` of a text in quotes one begins too. */
const START = "(?:(?<![A-Za-z\\d_.+-]|\\\\(?=[nrt]))|(?<=\\\\[nrt]))";
/** `[expression, test]`. If the expression has a group, only the group is hidden. */
const SHAPES = [
  [/-----BEGIN [A-Z ]*PRIVATE KEY-----(?:[\s\S]{0,20000}?-----END [A-Z ]*PRIVATE KEY-----|[\w+/=\s\\]{0,20000})/g],
  // One line of such a key, but not an alphabet.
  [new RegExp(`${START}(?=\\S{0,63}\\d)(?=\\S{0,63}[a-z])(?=\\S{0,63}[A-Z])[A-Za-z0-9+/]{64}(?![\\w+/=-])`, "g"), (text) => !/abcdefgh/i.test(text) && !wordy(text)],
  // Keys of well-known services, each with its own beginning.
  [new RegExp(`${START}(?:sk|pk|rk|whsec)[-_](?=[\\w-]*\\d)[\\w-]{16,}`, "g")],
  [/gh[pousr]_\w{20,}|github_pat_\w{20,}|glpat-[\w-]{15,}|gl(?:sa|dt|rt)[_-][\w-]{20,}|xox[abeoprs]-[\w-]{10,}|xapp-[\w-]{20,}|A[KS]IA[0-9A-Z]{16}|AIza[\w-]{30,}|ya29\.[\w-]{20,}|npm_\w{30,}|pypi-[\w-]{40,}|dckr_pat_[\w-]{20,}|hf_\w{20,}|shp(?:at|ca|pa|ss)_\w{20,}|dop_v1_\w{40,}|hvs\.[\w-]{20,}|SG\.[\w-]{16,99}\.[\w-]{16,}|AGE-SECRET-KEY-1\w{40,}/g],
  [/hooks\.slack\.com\/(?:services|workflows)\/([\w\/-]{20,})/g],
  [/discord(?:app)?\.com\/api\/webhooks\/(\d+\/[\w-]{30,})/g],
  [new RegExp(`${START}eyJ[\\w-]{10,}\\.[\\w-]{10,}(?:\\.[\\w-]*)?`, "g")],
  [/\b(?:Bearer|Basic|Token)\s+([\w.~+/-]{12,}=*)/gi, (text) => random(text) || (/\d/.test(text) && literal(text))],
  [/(?<![\w-])cookie["']?\s*:\s*["']?([^\r\n"']{8,8000})/gi, (text) => /=/.test(text)],
  // the password is …, the password (…), the new password for the wifi is now …, passord til mappa: …
  [/(?:passw(?:or)?d|passord|passphrase)(?:et)?(?:(?:\s+[^\s.:;,()]{1,20}){0,6}?\s+(?:is|er|(?:changed|set|endret|satt|byttet)\s+(?:to|til))(?:\s+now|\s+nå)?\s*:?\s+["'`]?|(?:\s+[^\s.:;,()]{1,20}){1,5}?\s*:\s+["'`]?|\s+\()((?!https?:)[^\s"'`]{3,64}[^\s"'`.,;:!?)])/gi, (text) => odd(text) || random(text)],
  // In an address, and on a command line.
  [/:\/\/[^\s:/@"']*:([^\s/"'`<>]{3,})@/g, literal],
  [/[?&](?:sig|signature|code)=([^&#\s"'`<>]{8,})/gi, random],
  [/\s(?:-u|--user)\s+["']?[^\s:"']{1,64}:([^\s"']{4,300})/g, literal],
  [/\b(?:sshpass\s+-p\s*|docker\s+login\b[^\r\n]{0,80}?\s-p\s*|mysql(?:dump|admin)?\b[^\r\n]{0,80}?\s-p)["']?([^\s"']{3,300})/g, literal],
];

/** Every key and password in a text. */
export function keys(text) {
  const found = [];
  for (const [expression, test] of SHAPES) {
    expression.lastIndex = 0;
    for (let m; (m = expression.exec(text)); ) {
      const part = m[1] ?? m[0];
      const from = m.index + m[0].lastIndexOf(part);
      if (!test || test(part)) found.push([from, from + part.length]);
      else expression.lastIndex = m.index + 1; // the right one can begin inside the wrong one
    }
  }
  NAMES.lastIndex = 0;
  for (let m; (m = NAMES.exec(text)); ) {
    if (!named(text, m)) continue;
    MORE.lastIndex = NAMES.lastIndex;
    const more = MORE.exec(text);
    const place = more && after(text, m.index, MORE.lastIndex, m[1] !== undefined);
    if (!place) continue;
    found.push(place);
    NAMES.lastIndex = place[1];
  }
  return found;
}

/** Worth looking for wherever it turns up, not only where its name gave it away. "postgres" is not. */
export const strong = (secret) => secret.length > 7 && /\d/.test(secret) && /\D/.test(secret);
