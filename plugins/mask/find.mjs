// Finds what a model does not need to see: mail addresses, phone numbers, numbers of cards, accounts and people, and the names on
// your list. Each find is a kind and a place, `[kind, from, to]`. Keys and passwords are in keys.mjs.

// ---- text inside other text ---------------------------------------------------------------------

/** One letter each: `\u00f8`, `\n` and `\"` in JSON, `%C3%B8` and `%40` in an address, `&#39;` and `&lt;` on a page. */
const ESCAPED = /\\u[\da-fA-F]{4}|\\[nrt"'\/\\]|(?:%[0-7]|%(?:[cC][2-9a-fA-F]|[dD][\da-fA-F]|[eE][1-9a-cA-C]%[89abAB][\da-fA-F])%[89abAB])[\da-fA-F]|&(?:#\d{2,5}|#[xX][\da-fA-F]{2,4}|lt|gt|amp|quot|apos|nbsp|[aA]ring|[oO]slash|aelig|AElig);/g;
const SAID = { n: "\n", r: "\r", t: "\t", lt: "<", gt: ">", amp: "&", quot: '"', apos: "'", nbsp: " ", aring: "å", oslash: "ø", aelig: "æ", Aring: "Å", Oslash: "Ø", AElig: "Æ" };
const meaning = (e) =>
  e[0] === "%" ? decodeURIComponent(e) : e[1] === "u" ? String.fromCharCode(`0x${e.slice(2)}`) : e[1] === "#" ? String.fromCharCode(`0${e.slice(2, -1)}`) : (SAID[e.replace(/\W/g, "")] ?? e[1]);

/** The text with `other` in place of each `[from, to, other]`, and a function that gives the place in the text as it was. */
export function swap(text, pieces) {
  const at = [];
  let out = "", done = 0;
  const upTo = (end) => { for (out += text.slice(done, end); done < end; ) at.push(done++); };
  for (const [from, to, other] of pieces) {
    upTo(from);
    out += other;
    for (let i = 0; i < other.length; i++) at.push(from);
    done = to;
  }
  upTo(text.length + 1);
  return [out, (i) => at[i]];
}

/** The text as it stands and, if that is something else, as it is meant. Each with a function that gives the place in the text. */
export function readings(text) {
  const escaped = [...text.matchAll(ESCAPED)].map(({ 0: e, index }) => [index, index + e.length, meaning(e)]);
  return [[text, (i) => i], ...(escaped.length ? [swap(text, escaped)] : [])];
}

// ---- numbers that prove themselves -------------------------------------------------------------

const digits = (text) => text.replace(/\D/g, "");
const luhn = (text) => [...digits(text)].reverse().reduce((sum, d, i) => sum + (i % 2 ? [0, 2, 4, 6, 8, 1, 3, 5, 7, 9][d] : Number(d)), 0) % 10 === 0;
/** Norwegian numbers: the last digit makes the weighted sum divisible by eleven. */
const eleven = (text, weights) => weights.reduce((sum, w, i) => sum + w * digits(text)[i], 0) % 11 === 0;
const account = (text) => eleven(text, [5, 4, 3, 2, 7, 6, 5, 4, 3, 2, 1]);
const person = (text) => eleven(text, [3, 7, 6, 1, 8, 9, 4, 5, 2, 1]) && account(text);
/** How long an IBAN is depends on its country. */
const IBAN = "NO15 BE16 DK18 FI18 NL18 SI19 AT20 EE20 LT20 LU20 CH21 HR21 LV21 BG22 DE22 GB22 IE22 CZ24 ES24 RO24 SE24 SK24 PT25 IS26 TR26 FR27 GR27 IT27 HU28 PL28"
  .split(" ").map((c) => `${c.slice(0, 2)}\\d{2}(?: ?[A-Z0-9]){${c.slice(2) - 4}}`).join("|");
const iban = (text) => {
  const plain = text.replace(/ /g, "");
  const number = [...(plain.slice(4) + plain.slice(0, 4))].map((c) => parseInt(c, 36)).join("");
  return [...number].reduce((rest, d) => (rest * 10 + Number(d)) % 97, 0) === 1;
};

// ---- everything with a shape -------------------------------------------------------------------

/** Not in the middle of a word or a number, but after a comma, as in a table. A number that cannot prove itself must not be one of a row either. */
const ALONE = "(?<![A-Za-z\\d]|\\d[.-])";
const SINGLE = "(?<![A-Za-z\\d]|\\d[ .-]|Buffer )";
/** Before the @. It begins with a letter, also right after the + or - of a diff. An ' or & in a word belongs to it (o'neil, r&d), but not the quote of N'kari@…' in SQL. */
const WHO = "(?<![\\p{L}\\p{N}%]|\\\\(?=[nrtu]))(?![NnUuBbRrFf]{1,2}'[^'\\s]{1,99}')[\\p{L}\\p{N}](?:[\\p{L}\\p{N}_.+-]|['’&]'?(?=[\\p{L}\\p{N}])){0,127}(?:#EXT#)?";

/** Digits without a blank can be anything. So they count if they fill a cell of a table, */
const cell = (number) => new RegExp(`(?:^|[,;\\t])"?(${number})(?="?(?:[,;\\t]|\\r?$))`, "gm");
/** or in a sentence or a list. But not behind one of these: */
const BEFORE = new RegExp(`(?:${[
  "(?<![\\p{L}\\d])(?:kr|nok|sek|dkk|eur|usd|gbp|size|length|offset|id|kid|case|return|(?:order|ordre|invoice|faktura|customer|kunde|saks?)(?:[ -]?(?:no|nr|number|nummer|id))?)[\\s.:]{0,4}", // an amount, a size, an order
  "[$€£#=<+&%^~@\\\\]\\s*[\"'`(]?", "(?<!^\\s*)[>*]\\s+", "(?<!\\d{8}|\\s)\\/", "[\"'`]\\s*:\\s*", "(?:(?:[\\p{L}\\d_\\])]|\\b(?:in|values) |\\), ?)\\(|[[{])(?:[^()[\\]{}\"'`\\n]*[\\s,:])?", // code: x = 4…, f(4…, "id": 4…, but not a > or * that begins a line
  "\\d[\\d.,:]{2,}\\d(?<!(?<!\\d)[49]\\d{7})[^\\S\\n]+", "\\b[AP]M +", // a row of numbers, a list of files
].join("|")})$`, "imu");
/** and not before these: a unit, the date or the name of a file. */
const BEHIND = /^(?:\s?(?:[kmgt]?i?b|bytes?|kr|kroner|nok|sek|dkk|eur|usd|gbp|[mnµ]s|kwh|rows?|rader)(?![\p{L}\d])|\s+(?:\p{L}{3}\.? +\d\d?|\d\d?\.? \p{L}{3}\.?|\d{4}-\d\d-\d\d) +\d[\d:]{3}|\s+[^\s@]+\.[a-z]\w{1,4}(?!\S))/iu;
const spoken = (number, { index, input }) => !BEFORE.test(input.slice(Math.max(0, index - 80), index)) && !BEHIND.test(input.slice(index + number.length, index + number.length + 80));

/** `[kind, expression, test]`. If the expression has groups, only the group is hidden. */
const SHAPES = [
  // Not git@github.com, not lodash@4.17.21, not logo@2x.png, not the password in an address. But kari(at)example.com.
  ["EMAIL", new RegExp(`${WHO}(?:@(?<!\\bgit@|:\\/\\/[^\\s\\/@]{0,99}@)| \\((?:at|a)\\) |[(\\[](?:at|a)[)\\]])(?!\\d+\\.\\d|\\dx\\.)[\\p{L}\\p{N}-]{1,63}(?:\\.[\\p{L}\\p{N}-]{1,63}){0,6}\\.\\p{L}{2,24}`, "gu")],
  ["ACCOUNT", new RegExp(`(?<![A-Za-z0-9])(?:${IBAN})(?![A-Za-z0-9])`, "g"), iban],
  ["ACCOUNT", new RegExp(`${ALONE}\\d{4}[. ]\\d{2}[. ]\\d{5}(?![A-Za-z\\d]|[.-]\\d)`, "g"), account],
  ["ACCOUNT", /(?:konto|account)\w{0,8}\W{1,5}(\d{11})(?!\d)/gi, account],
  ["CARD", new RegExp(`${ALONE}(?:[3-6]\\d{3}(?:\\d{12}|([ -])(?:\\d{4}\\1){2}\\d{1,7})|3\\d{3}[ -]?\\d{6}[ -]?\\d{5})(?![A-Za-z\\d-])`, "g"), luhn, 0],
  ["SSN", new RegExp(`${ALONE}[0-7]\\d[0189]\\d\\d\\d ?\\d{5}(?![A-Za-z\\d-])`, "g"), person],
  ["SSN", new RegExp(`${SINGLE}(?:\\d{3}-\\d{2}|(?:[0-3]\\d[01]\\d\\d\\d|\\d\\d[01]\\d[0-3]\\d))-\\d{4}(?![A-Za-z\\d-])`, "g")],
  // 91234567 and 07700900123, but not a round 45000000. And 15034123400, if its check digit is right.
  ["PHONE", cell("(?:47)?[49]\\d{7}|07\\d{9}")],
  ["PHONE", /(?<![\w.+$-]|\d,)(?:(?:47)?[49](?!\d\d0{5})\d{7}|07\d{9})(?![\w%]|[.:-]{1,2}\w|,\d)/g, spoken],
  ["ACCOUNT", cell("\\d{11}"), account],
  ["ACCOUNT", /(?<![\w.+$-]|\d,)\d{11}(?![\w%]|[.:-]{1,2}\w|,\d)/g, (text, m) => account(text) && spoken(text, m)],
  ["PHONE", /(?<![\w-]|\d\.)[2-9]\d\d\.\d{3}\.\d{4}(?![\w-]|\.\d)/g], // 555.123.4567
  ["PHONE", /(?<![\w+)\]])\+\d{1,3}(?:[ -]?\(?\d\)?){6,12}(?![\d-])/g],
  ["PHONE", /(?<![\w.+-]|\b\d{1,2},)00\d{2}(?:[ -]?\d){6,11}(?![\d-])/g],
  ["PHONE", new RegExp(`${SINGLE}(?:[2-9]\\d{2} \\d{2} \\d{3}|[2-9]\\d(?: \\d{2}){3}|\\(\\d{3}\\) ?\\d{3}-\\d{4}|\\d{3}-\\d{3}-\\d{4})(?![.-]?\\d| \\d)`, "g")],
  ["PHONE", new RegExp(`${SINGLE}(?<!\\b[\\da-f]{2} )(?!\\d\\d[ -]\\d\\d[ -]\\d{4})(?=(?:[ -]?\\d){9,12}(?![\\w-]| \\d))0[1-9]\\d{0,3}(?:[ -]\\d{2,8}){1,4}`, "g")], // 07700 900142, 020 7946 0958, 070-123 45 67, but no date and no row of bytes
  ["PHONE", /(?:tlf|telefon|phone|mobil|cell)\w{0,10}\W{1,5}(?:(?:nr|no|number|nummer)\W{1,4})?(\d[\d -]{6,13}\d)(?!\d)/gi],
  // The account in a Windows path is often somebody's name.
  ["NAME", /(?:[A-Za-z]:|\/[a-z])[\\/][Uu]sers[\\/](?!(?:Public|Default|All Users)\b)([^\\/:*?"'<>|\s]+(?: \p{Lu}[^\\/:*?"'<>|\s]*)*(?=[\\/"'])|[^\\/:*?"'<>|\s]+)/gu, (text) => /^[\p{L}\d]/u.test(text)], // not `...` and not `%USERNAME%`
];
export const KINDS = ["SECRET", ...new Set(SHAPES.map(([kind]) => kind))];

/** All that has a shape. `off` are kinds nobody wants, `own` are `[kind, expression]` from the settings. */
export function shapes(text, { off, own }) {
  const found = [];
  for (const [kind, expression, test, group] of [...own, ...SHAPES]) {
    if (off.includes(kind)) continue;
    expression.lastIndex = 0;
    for (let m; (m = expression.exec(text)); ) {
      const part = (group === 0 ? undefined : m.slice(1).find((g) => g !== undefined)) ?? m[0];
      if (part && (!test || test(part, m))) {
        const from = m.index + m[0].lastIndexOf(part);
        found.push([kind, from, from + part.length]);
      } else expression.lastIndex = m.index + (text.codePointAt(m.index) > 0xffff ? 2 : 1); // the right one can begin inside the wrong one
    }
  }
  return found;
}

// ---- names -------------------------------------------------------------------------------------

const SHORT = { ø: "o", æ: "a", œ: "o", ß: "ss", ł: "l", đ: "d", ð: "d", þ: "th" }, LONG = { ø: "oe", ö: "oe", å: "aa", ä: "ae", æ: "ae", ü: "ue" };
/** `Bjørn` as `bjorn`, which is how others write it and how it stands in an address. With `long` as `bjoern`. */
const plain = (word, long) =>
  /^[\x00-\x7F]*$/.test(word) ? word.toLowerCase() : word.normalize("NFC").toLowerCase().replace(/./gu, (c) => (long && LONG[c]) || SHORT[c] || c).normalize("NFD").replace(/\p{M}/gu, "");
const words = (text) =>
  [...text.matchAll(/[\p{L}\p{M}\p{N}]+/gu)].map((m) => ({ from: m.index, to: m.index + m[0].length, word: plain(m[0]), text: m[0], capital: /\p{Lu}/u.test(m[0]) }));

/** They belong to a name in small letters. */
const SMALL = "van|von|der|den|de|la|le|du|di|da|dos|del|af|bin|al|el|ten|ter|zu", IS_SMALL = new RegExp(`^(?:${SMALL})$`);
/** Behind a name one of these makes it the name of a firm or the like, in Norwegian also as the end of a word: Kajakklubb, Byggsenteret. */
const FIRM = "as asa ans da ab ltd limited inc llc plc gmbh corp co university universitet school college software group foundation project contributors club office drift primary shop hotel hospital hospice surgery clinic trust society street road avenue";
const ENDS = "(?:kommune|skole|barnehage|forening|klubb|kirke|lag|senter|kontor|sparebank|sameie|service)(?:e?[nt])?";
/** They have a capital letter and are nobody: greetings, labels, tasks, days. */
const NOBODY = new Set((`${FIRM} ` + "mr mrs ms miss dr prof phd jr sr rev cllr herr fru aunt uncle tante onkel dear hi hello hey hei hallo kjare kjaere regards sincerely thanks yours please contact call write send cc bcc from to fra til mvh med vennlig hilsen takk ring kontakt sporsmal questions " +
  "alle ingen none everyone everybody folks team there world sir madam folkens dere sammen kollega colleague am pm all rights reserved our we you your us me the this that and or of for in on at by og eller vi du din min mitt dette mail email epost post phone tlf telefon mobil mobile address adresse name navn web www http https info support service services customer customers kunde kunder kundeservice sales salg " +
  "help helpdesk admin team office kontor kontoret press presse media marketing security privacy legal jobs jobb booking order orders ordre billing accounts account faktura invoice regnskap konto kontonummer fodselsnummer personnummer nummer number nr news error warning debug fatal notice exception failed success start started starting finished slutt end lunch lunsj middag frokost breakfast dinner pause break velkommen welcome registration registrering avreise ankomst departure arrival oppmote buss bus tog train station class management verden norge norway oslo lufthavn airport stasjon sentrum year newsletter noreply reply no not do dev test user users example root system server bot ci actions build resepsjon reception verksted workshop butikk store kjokken kitchen drift " +
  "manager director head lead chief officer engineer leder daglig styreleder styret kasserer sekretar sekretaer radgiver " +
  "monday tuesday wednesday thursday friday saturday sunday mandag tirsdag onsdag torsdag fredag lordag sondag").split(" "));

const FIRM_END = new RegExp(`${ENDS}$`), nobody = (word) => NOBODY.has(word) || FIRM_END.test(word);

/** Between two words of a name: `Kari Nordmann`, `kari_nordmann`, and with `comma` also `Nordmann, Kari`. Not over the edge of a cell in a table. */
const BETWEEN = /^(?:[^\S\t]+|[^\p{L}\p{N},;:|\t"<>()[\]{}=@]{1,3})$/u, COMMA = /^, ?[ \r\n]{1,2}$/;

// What the bytes 128 to 255 are in a file from Windows (1252) and on its console: 437 in America, 850 in Western Europe. FIT is what
// PowerShell writes on such a console for the letters of 1252. One that the console does not have becomes the next best.
const FILE = new TextDecoder("windows-1252").decode(Uint8Array.from({ length: 128 }, (_, i) => i + 128));
const US = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\xA0";
const US_FIT = "??,ƒ,.+╪^%S<O?Z??`'\"\"\x07--~Ts>o?zY\xA0¡¢£\x0F¥▌\x15\"cª«¬-r_°±²3'µ\x14·,1º»¼½_¿AAAAÄÅÆÇEÉEEIIIIDÑOOOOÖxOUUUÜY_ßàáâaäåæçèéêëìíîïdñòóôoö÷oùúûüy_ÿ";
const EUROPE = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐└┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\xAD±‗¾¶§÷¸°¨·¹³²■\xA0";
const EUROPE_FIT = "??'ƒ\".┼╬^%S<O?Z??''\"\"\x07--~Ts>o?zY\xA0¡¢£¤¥¦§¨©ª«¬\xAD®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";
const bytes = (text, page) => Buffer.from([...text].map((c) => (c < "\x80" ? c.charCodeAt() : 128 + page.indexOf(c))));
const shown = (raw, page) => [...raw].map((b) => (b < 128 ? String.fromCharCode(b) : page[b - 128])).join("");
/** What becomes of a word: UTF-8 taken for something else, by PowerShell too, and a 1252 file on the console, or taken for UTF-8. */
const SPOIL = [
  ...[FILE, US, EUROPE, US_FIT, EUROPE_FIT].map((page) => (word) => shown(Buffer.from(word), page)),
  ...[US, EUROPE].map((page) => (word) => shown(bytes(word, FILE), page)),
  (word) => bytes(word, FILE).toString(), // `Bj\uFFFDrn`
  (word) => bytes(shown(Buffer.from(word), EUROPE_FIT), EUROPE).toString(), // what PowerShell wrote can be UTF-8 by chance: `HǾkon`
];
/** In such a word a letter is gone for good: another one would look the same. */
export const LOST = /\uFFFD|[AÃ]\?/;
/** All that can be a letter other than A to Z, or what became of it: `°`, `Ã~`, `A,`, and `Ac` in `AndrAc`. */
const ODD = "(?:Ã[!-/:-@[-`{-~]|[^\\x00-\\x7F]|A[^\\sA-Za-z0-9]|(?<=\\p{Ll})A[A-Za-z0-9])", ODD_RUN = new RegExp(`${ODD}+`, "gu");
const ODD_WORD = new RegExp(`(?<![\\p{L}\\p{M}\\p{N}])([A-Za-z0-9]*?${ODD})(?:${ODD}|[A-Za-z0-9]){0,60}`, "gu");
/** `Bjørn`, `Bj°rn` and `BJA~RN` are all `bj*rn`. */
const bones = (word) => word.replace(ODD_RUN, "*").toLowerCase();
/** What Windows makes of a word in these ways, however it is written → the word as it should be. */
function spoil(word, ways = SPOIL) {
  const small = word.toLowerCase(), forms = new Map();
  for (const it of [word, small, word.toUpperCase(), small[0].toUpperCase() + small.slice(1)]) {
    for (const form of ways.map((way) => way(it))) if (form !== it && !forms.has(form)) forms.set(form, it);
  }
  return forms;
}
/** An American console has an å but no Ø, and PowerShell writes O there: `Odegård`. */
const NEXT_BEST = [(word) => shown(bytes(word, FILE), US_FIT)];

/** A list of names. Each is looked up by its words, so it does not matter how long the list is. */
export class Names {
  known = new Map();
  by = new Map(); // a word → the names it is in
  odd = new Map(); // the bones of a word with other letters than A to Z → the words that have them
  forms = new Map(); // such a word → what Windows makes of it, once a text asks for it
  next = new Map(); // `Odegård` → `Ødegård`
  own = new Set(); // every word as it is on the list, in small letters

  /** `careful`: small letters alone are not enough. Set for `Per` and `Dag`, which are also everyday words. `person`: a part of it counts too. */
  add(name, careful, person) {
    const all = words(name), key = all.map((w) => w.word).join(" ");
    if (!all.length) return;
    const big = all.filter((w) => !IS_SMALL.test(w.text));
    person &&= big.length > 1 && all.filter((w) => !IS_SMALL.test(w.word)).length < 4 && !/[\d&]/.test(name) && big.every((w) => w.capital && !nobody(w.word)); // not a firm
    if (this.known.has(key)) return void (this.known.get(key).person ||= person);
    const entry = { key, size: all.length, careful, person };
    this.known.set(key, entry);
    const put = (word, e) => {
      new Set([plain(word), plain(word, true)]).forEach((w) => (this.by.get(w) ?? this.by.set(w, []).get(w)).push(e));
      const right = word.normalize("NFC");
      this.own.add(right.toLowerCase());
      if (/^[\x00-\x7F]*$/.test(right) || !/[a-z]/i.test(right)) return; // an Å alone is also a sign in a drawn table
      for (const b of [bones(right), bones(right.toLowerCase())]) this.odd.set(b, (this.odd.get(b) ?? new Set()).add(right));
      for (const [form, it] of spoil(right, NEXT_BEST)) this.next.set(form, it);
    };
    new Set(all.map((w) => w.text)).forEach((word) => put(word, entry));
    if (all.length > 1) put(all.map((w) => w.text).join(""), { ...entry, size: 1 });
  }

  /** The words with spoilt letters in a text, as `[from, to, word]` with the word as it should be. */
  spoiltIn(text) {
    const found = [];
    ODD_WORD.lastIndex = this.odd.size ? 0 : text.length;
    for (let m; (m = ODD_WORD.exec(text)); ) {
      const its = bones(m[0]);
      let longest = "", word;
      // Also with a sign behind it that was a quote, and with an s that does not belong to the name.
      for (const known of [its, its.replace(/\*$/, ""), its.replace(/s\*?$/, "")].flatMap((b) => [...(this.odd.get(b) ?? [])])) {
        if (!this.forms.has(known)) this.forms.set(known, spoil(known));
        for (const [form, right] of this.forms.get(known)) if (form.length > longest.length && text.startsWith(form, m.index)) [longest, word] = [form, right];
      }
      if (longest) found.push([m.index, m.index + longest.length, word]);
      ODD_WORD.lastIndex = m.index + (longest.length || m[1].length); // `7A,BjA,rn`: behind such a sign the next word can begin
    }
    return found;
  }

  /** `Oystein Odegård` as `Øystein Ødegård`. Without the å nobody knows: `Oystein` can be meant like that, as in the name of a file. */
  whole(name) {
    return /(?![\x00-\x7F])\p{L}/u.test(name) ? name.replace(/\p{L}+/gu, (w) => (!this.own.has(w.toLowerCase()) && this.next.get(w)) || w) : name;
  }

  /** Whose name this is, as a key. `Ingrid`, `SOLHEIM` and `Solheim, Ingrid` are one person, if only one is known. */
  whose(text) {
    const all = words(swap(text, this.spoiltIn(text))[0]).map((w) => w.word), lists = all.map((w) => this.by.get(w)?.filter((e) => e.person)).filter((l) => l?.length);
    const both = lists[0]?.filter((e) => lists.every((l) => l.includes(e))) ?? [];
    return (both.length === 1 ? both[0].key.split(" ") : all).sort().join("");
  }

  /** Every place of a name, as `[from, to]`. */
  find(text) {
    const found = [];
    if (!this.known.size) return found;
    const all = words(text), taken = new Set();
    // An s behind a name does not belong to it: Karis bil, Kari Nordmanns bil.
    const names = all.map(({ word }) => this.by.get(word) ?? (word.endsWith("s") ? this.by.get(word.slice(0, -1)) : undefined));
    const end = (i) => all[i].to - (this.by.has(all[i].word) ? 0 : 1);
    const gap = (i) => text.slice(all[i - 1].to, all[i].from);
    /** `Ola Nordmann` is somebody else than Kari Nordmann. */
    const other = (i, { key }) => !key.startsWith(all[i].word) && i > 0 && !taken.has(i - 1) && /^\p{Lu}\p{Ll}/u.test(all[i - 1].text) && gap(i) === " " && !nobody(all[i - 1].word);
    // "Ola Nordmann, Kari Nordmann" are two people. So a turned name only counts where no straight one is, and single words come last.
    for (const [most, between] of [[9, (g) => BETWEEN.test(g)], [9, (g) => BETWEEN.test(g) || COMMA.test(g)], [1]]) {
      for (let i = 0; i < all.length; i++) {
        let list = taken.has(i) ? undefined : names[i], last;
        const its = new Set();
        for (let k = i; list && k < Math.min(all.length, i + most) && !taken.has(k) && (k === i || between(gap(k))); k++) {
          const both = k === i ? list : names[k]?.filter((e) => list.includes(e)) ?? [];
          // Ingrid Marie Solheim, where only Ingrid Solheim is known
          if (!both.length && its.size && k - i < 4 && all[k].capital && list.some((e) => e.person)) continue;
          if (!both.length || its.has(all[k].word)) break;
          its.add(all[k].word);
          list = both;
          const to = end(k), piece = text.slice(all[i].from, to);
          const real = (most === 1 || its.size > 1) && list.some((e) => {
            if (its.size === 1 && e.size > 1) return e.person && /^\p{Lu}/u.test(piece) && !other(i, e);
            if (its.size !== e.size && !e.person) return false;
            // kari_nordmann.pdf, C:\work\kari
            return !e.careful || /\p{Lu}/u.test(piece) || /[_.-]/.test(piece) || /[\p{L}\p{N}][_.@\/\\-]$/u.test(text.slice(Math.max(0, all[i].from - 2), all[i].from)) || /^[_.@\/\\-][\p{L}\p{N}]/u.test(text.slice(to, to + 2));
          });
          if (real) last = k;
          if (end(k) < all[k].to) break;
        }
        if (last === undefined) continue;
        for (let k = i; k <= last; k++) taken.add(k);
        found.push([all[i].from, end(last) + (/^-\p{Lu}\p{Ll}+(?![-_.\p{L}\p{N}])/u.exec(text.slice(end(last), end(last) + 40))?.[0].length ?? 0)]); // Solheim-Berg
        i = last;
      }
    }
    return found;
  }
}

/** kari.nordmann@example.com tells the name too, but customer.service@… does not. */
export function nameIn(address) {
  const parts = /^(\p{L}{2,})[._-](\p{L}{2,})@/u.exec(address)?.slice(1) ?? [];
  return parts.some((p) => nobody(plain(p))) ? "" : parts.map((p) => p[0].toUpperCase() + p.slice(1)).join(" ");
}

// ---- names that give themselves away -----------------------------------------------------------

/** What stands over a column or before a name, and what stands over other things. */
const LABEL = /(?:name|navn|^[fcs]n|kontakt(?:person)?|contact|author|owner|eier|elev|student|barn|child|medlem|member|deltaker|participant|gjest|guest|ansatt|employee|pasient|patient|klient|client|foresatte?|parent|spiller|player|trener|coach|leder|person|^first|^last|^\W*(?:from|to|b?cc|fra|til|kopi))(?:e|s|er|mer)?\W*$/i;
const OTHER = /compan|firma|business|bedrift|avdeling|depart|fil|user|bruker|produ|vare|item|team|lag(?!led)|skole|school|street|gate|sted|city|place|host|domain|group|grupp|event|rol|pro[sj]|kurs|course/i;
const LAST = /(?:etter|last|sur|family)(?:[ _-]?na(?:me|vn)|\W*$)/i;
/** Where a cell ends, in any kind of line: a table, JSON, a page, a settings file, a letter. */
const EDGE = /[;,|\t<>"`()[\]{}=*]|(?<!\p{L})'|'(?!\p{L})|:|\s[-–—\/]\s|\s{2,}/gu;
/** `Dahl, Bjørn` between two edges, if one side of the comma is a single word, also with a `de` before it. "Kari Moe, Ola Lie" are two people. */
const ONE = new RegExp(`^\\s*(?:(?:${SMALL}) )*\\S+\\s*$`, "i");
const TURNED = /(?<=(?:^|["';:\t|>(])\s*)(\p{L}[\p{L}'’ -]{1,40}),(?= (\p{Lu}[\p{L}'’. -]{0,40})(?:["']|\s*(?:[;<()\[\t|]|$)))/gu;
/** Up to six words with a capital letter, and small ones between them: `Ludvig van der Berg`, `Kjell Chr. O'Brien`. The \x01 stands for the comma of `Dahl, Bjørn`. */
const WORD = "(?<![\\p{L}\\p{N}])(?:d['’])?[\\p{Lu}\\p{Lo}](?:[\\p{L}\\p{M}]|['’](?=\\p{L}))*(?![\\p{L}\\p{N}])";
const NAME = `${WORD}(?:(?:[ \\u00A0-]|(?<=(?<!\\p{L})(?:\\p{L}|Chr|Joh|St))\\. ?|\\x01 )(?:(?:${SMALL}) )*${WORD}){0,5}`, RUN = new RegExp(`(?:^(?:(?:${SMALL}) )+)?${NAME}`, "gu");
/** Each word also with a capital letter. */
const either = (list) => list.replace(/(?<=^|\||\(\?:)\p{Ll}/gu, (c) => `[${c}${c.toUpperCase()}]`);
const SIGNS = [
  // Dr Patel, rektor Solveig Aamodt, tannlege Haug, daglig leder Rune Skaar. But "hun leder Fjellheim" and "jeg eier Volvo" are verbs, and college is no lege
  `(?:(?:Mrs?|Ms|Rev|Cllr|[Dd]r|[Pp]rof)\\.?|Miss|Sir|teacher|vergen?|${either("professor|herr|fru|frøken|rektor|advokat|revisor|kasserer|coach|nurse|sjef(?:en)?")}|\\p{Ll}{0,20}mann(?:en)?|\\p{L}{0,20}(?<![Cc]ol|vi|al|ri|[Ss]e)${either("(?:lege|mester)")}(?:e?n)?|`
    + `(?:\\p{L}{2,20}|(?<!(?:(?<!\\p{L})(?:[Hh][ua]n|som|[Jj]eg|[Vv]i|[Dd]eu?|\\p{Lu}\\p{Ll}+)|en|et|ne|a) ))${either("(?:leder|trener|lærer|pleier|arbeider|eier)")}(?:en)?) (§)`,
  // datteren min Ida, broren, Øystein, · my wife Anna, Aunt Bridie
  `(?:${either("(?:sønn|datter|bror|søster|samboer|nabo|kollega|venninne|barnebarn)(?:en|a|et)?|mor(?:en|a|mor|far)?|far(?:en|mor|far)|mamma|pappa|tante|onkel|kjæresten?|barna|aunt|uncle")}|kon[ae]n?|(?:mum|mom|mother|dad|father|son|daughter|brother|sister|wife|husband|grandson|granddaughter|grandma|grandad|niece|nephew|cousin|neighbou?r|kid|children)s?)`
    + "(?: (?:min|mi|mine|vår|våre|din|hans|hennes))?(?:,(?= [^,.\\n]{1,40}[,.]))? (§)",
  // Fjellheim AS v/ Kari Moe, att: Kari Moe · Ella Winter wrote: · 7. des. skrev Kari Moe:
  "(?:(?<!\\S)v\\/ ?(?=\\S+ \\p{Lu})|c\\/o |[Aa]ttn?[.:] ?)(§)", "(?![AP]M )(§)(?= wrote:)", "skrev (§)(?=:| følgende)",
  // Hei Ella, · Hilsen Bjørn · Best,⏎Tom Baker
  "^[ \\t>*]*(?:Hei|Hi|Hello|Hallo|Hey|Dear|Kjære|God (?:morgen|dag|kveld)|Good (?:[Mm]orning|[Aa]fternoon|[Ee]vening)|Morning(?= [^\\n]{1,30}[,!]))(?: igjen| again)?,? (§)(?=[^\\p{L}\\p{N}\\n]*$|[.,!:–-]| og | and | & )",
  "^[ \\t>*]*(?:(?:\\p{L}+ ){0,3}(?:[Hh]ilsen|[Hh]ilsner|[Rr]egards|[Ww]ishes)|Mvh|MVH|[Vv]h|(?:Many )?[Tt]hanks|Thank you|Takk|Klem|(?:(?:All the )?[Bb]est|Love|Cheers|Yours(?: \\p{L}+)?|Sincerely)(?=[,.!]|\\s*\\n)|Take care|(?:See you|Talk|Speak) soon|Have a \\p{L}+ \\p{L}+|God helg|Ha en \\p{L}+ \\p{L}+|Vi sees|Snakkes)"
    + "(?: fra| from)?[,.!]?\\s{1,4}(§)(?=[^\\p{L}\\p{N}\\n]*$|,| og | and | & )",
  // [12/10/2026, 16:20] Abdi: · but not 10:12:33 Nginx: in a log
  "^\\W{0,3}(?:\\d{1,4}[-./]\\d{1,2}[-./]\\d{1,4},? )?\\d{1,2}[:.]\\d\\d(?::\\d\\d(?=[^\\]\\n]{0,3}\\]))?(?: ?[AaPp][Mm])?\\]?(?: -)? (§)(?=:)",
  // Til stede: Kari · Name: Harold Jennings · Fra: Beate Lindqvist
  "^[ \\t>*#-]*(?:Til ?stede|Tilstede|Delta[kg]ere|Forfall|Referent|Møteleder|Ordstyrer|Pasient|Elev|Navn|Present|Attendees|Participants|Apologies|Chair|Patient|Name|(?:From|To|Cc|Fra|Til|Kopi|Kontakt(?:person)?|Contact)(?=\\*{0,2}: [^\\s,;]+ ))"
    + "\\*{0,2}:\\*{0,2} (§)(?=[^\\p{L}\\p{N}\\n]*(?:$|[;(<])|, | og | and | & )",
].map((sign) => new RegExp(`(?<![\\p{L}\\d])${sign.replace("§", NAME)}`, "gmu"));
/** Who follows such a name: Hei Kari og Ola, · Til stede: Kari Moe (leder), Ella Winter */
const MORE = new RegExp(`(?: \\([^()\\n]{0,40}\\))?(?:,? (?:og|and|&)|[,;](?= \\S+ \\p{Lu})) (${NAME})`, "yu");

const IS_FIRM = new RegExp(`^ (?:${FIRM.replaceAll(" ", "|")}|\\p{L}*${ENDS})(?!\\p{L})`, "iu");

/** The text without the words that are nobody. */
const bare = (text) => text.replace(/[\p{L}\p{M}\p{N}]+/gu, (w) => (nobody(plain(w)) && !IS_SMALL.test(w) ? "\x03".repeat(w.length) : w));
/** What could be a name, but nothing says so: two words with a capital letter. */
export const perhaps = (text) => [...bare(text).matchAll(RUN)].map((m) => m[0]).filter((run) => words(run).length > 1);

/** Whether what stands before the @ is made of a name: kari, bdahl, dahl.b, kam, familien.lie, bjorn82, and kim for Kimberly. */
function madeOf(address, name) {
  const parts = plain(address).split(/[^a-z]+/), all = parts.join("");
  return [false, true].some((long) => {
    const its = words(name).map((w) => plain(w.text, long));
    const longer = (w) => (w.length > 3 && all.includes(w)) || (w.length > 2 && all.startsWith(w)) || (all.length > 2 && w.startsWith(all));
    return its.some((w) => w.length > 1 && parts.includes(w)) || (its.length > 1 && (its.some(longer) || all === its.map((w) => w[0]).join("")));
  });
}

/** Beside one of these stands whose it is. */
export const BESIDE = ["EMAIL", "PHONE", "SSN", "ACCOUNT", "CARD"];
/** The names behind such a sign and those beside these addresses and numbers, as `{ from, to, name, sure }`. Unsure is what has nothing
 *  but its capital letters to show. An address without any name gets an entry without `name`. */
export function people(text, mails = shapes(text, { off: [], own: [] }).filter(([kind]) => BESIDE.includes(kind)).map(([, ...place]) => place).sort((a, b) => a[0] - b[0])) {
  const names = new Map(), lines = [];
  const add = (it) => names.get(it.from)?.sure || (names.has(it.from) && !it.sure) || names.set(it.from, it);
  for (const sign of SIGNS) for (let { 0: all, 1: name, index } of text.matchAll(sign)) {
    for (let to = index + all.length; name && /\p{L}\p{Ll}/u.test(name) && bare(name) === name; to = MORE.lastIndex) {
      add({ from: to - name.length, to, name, sure: true });
      MORE.lastIndex = to;
      name = MORE.exec(text)?.[1];
    }
  }
  // A record of JSON without line breaks counts as a line, and so does a piece of a very long one.
  let next = 0;
  for (const { 0: raw, index: at } of mails.length ? text.matchAll(/[^\n}]{0,400}(?:[\n}]|[^\n},;]{0,400}[\n},;]?)/g) : []) {
    const line = { at, raw, mails: [] };
    while (mails[next]?.[0] < at + raw.length) {
      const [from, to] = mails[next++].map((place) => place - at), who = raw.slice(from, to).split(/[+@([ ]/)[0];
      line.mails.push({ from, to, who: /\p{L}/u.test(who) ? who : "" });
      line.raw = line.raw.slice(0, from) + "\0".repeat(to - from) + line.raw.slice(to);
    }
    line.text = bare(line.raw.replace(TURNED, (all, last, first) => (ONE.test(last) || ONE.test(first) ? `${last}\x01` : all))
      .replace(/(?<![\p{L}\p{N}])[NUEBRF]'(?=\p{L})/giu, (n) => `${n[0]}"`)); // in SQL a text begins with N'
    lines.push(line);
  }

  const isName = (label) => LABEL.test(label) && !OTHER.test(label);
  /** The cells of a line, or of one column in it. Each has its names, `alone` if there is nothing else in it, and a label: the head of the
   *  column, or the cell before it. A cell in small letters can be a name as a whole. */
  const cellsIn = (line, column = { from: 0, text: line.text }, head) => {
    let last;
    return cut(column.text, EDGE).filter((c) => /[^\0]/.test(c.text)).map(({ from, text }) => {
      from += column.from;
      const small = /^\p{Ll}[\p{Ll}\p{M}'’. -]*$/u.test(text);
      const runs = (small ? [{ 0: text, index: 0 }] : [...text.matchAll(RUN)]).filter((m) => /\p{L}\p{L}/u.test(m[0]))
        .map(({ 0: run, index }) => ({ from: from + index, to: from + index + run.length, text: run, two: words(run).length > 1, small }));
      const alone = runs.length > 0 && (small || !/\p{L}|\d(?![.)])/u.test(text.replace(RUN, "")));
      const tag = !/\s/.test(text) && /^["'*\s]*[:=]/.test(line.text.slice(from + text.length, from + text.length + 9)); // CN=, Kasserer:
      // To: Kari Moe; Ola Lie
      const goesOn = last?.alone && isName(last.label) && runs[0]?.two && /^["'\s]*[;,]["'\s]*$/.test(line.text.slice(last.to, from));
      return (last = { line, from, to: from + text.length, runs, alone, tag, label: head ?? (goesOn ? last.label : line.raw.slice(last?.from, last?.to ?? 0)) });
    });
  };
  const take = ({ line, label }, { from, to, two }, sure) => {
    if (!two && IS_FIRM.test(line.raw.slice(to, to + 40))) return; // Diocesan Office
    const name = line.raw.slice(from, to).replace(/^(.+), (.+)$/, "$2 $1").replace(/\s+/g, " ");
    add({ from: line.at + from, to: line.at + to, name, sure: sure && !IS_FIRM.test(line.raw.slice(to, to + 40)), label });
    line.full ||= two;
  };

  // A table: the lines with as many cells as this one. A column holds names if its head says so, or if an address vouches for one in it.
  for (let i = 0; i < lines.length; i++) {
    const [mail] = lines[i].mails;
    const by = mail && /[;,|\t]| {2,}/.exec(`${/^["'\s;,|]*/.exec(lines[i].text.slice(mail.to))}.${/(?<!["'\s;,|])["'\s;,|]*$/.exec(lines[i].text.slice(0, mail.from))}`)?.[0];
    if (!by || /(?<!mailto)[:=]["'\s]*$/.test(lines[i].text.slice(0, mail.from))) continue; // "email": "bjorn@…" has its label with it
    const row = (line) => (line.row ??= cut(line.text.replace(/"[^"]*"/g, (q) => q.replaceAll(by, "\x02")), by[0] === " " ? / {2,}/g : new RegExp(`\\${by}`, "g")));
    const size = row(lines[i]).length, rows = [lines[i]], at = row(lines[i]).findIndex((cell) => cell.text.includes("\0"));
    for (let a = i - 1; lines[a] && !lines[a].row && row(lines[a]).length === size; a--) rows.unshift(lines[a]);
    for (; lines[i + 1] && row(lines[i + 1]).length === size; i++) rows.push(lines[i + 1]);
    for (const line of rows) line.cells = [];
    const head = !rows[0].mails.length && /[\p{L}\x03]/u.test(rows[0].row[at].text) && !cellsIn(rows[0], rows[0].row[at]).some((cell) => cell.runs[0]?.two) ? rows.shift() : undefined;
    const table = rows.filter((line) => line.mails.length).length > 1; // and not two sentences with as many commas
    for (const line of rows) line.table = table;
    const columns = rows[0].row.map((_, c) => {
      const label = head ? head.raw.slice(head.row[c].from, head.row[c].to) : "";
      const all = OTHER.test(label) ? [] : rows.map((line) => cellsIn(line, line.row[c], label)).filter((cells) => cells.length);
      all.forEach((cells) => cells[0].line.cells.push(...cells));
      const names = all.flatMap((cells) => cells.find((cell) => cell.alone && !cell.tag) ?? []), capital = names.some((cell) => !cell.runs[0].small);
      const named = names.filter((cell) => !capital || !cell.runs[0].small); // Kari Moe, Ola Lie, (various)
      const vouched = named.slice(0, 200).some(({ line, runs }) => line.mails.some((m) => runs.some((r) => madeOf(m.who, r.text))));
      return { named, good: named.length * 2 > all.length && (isName(label) || vouched), single: named.length > 0 && !named.some(({ runs }) => runs.some((r) => r.two || r.small)) };
    });
    for (let c = 1; c < columns.length && !head; c++) {
      const [first, last] = [columns[c - 1], columns[c]]; // Bjørn,Dahl,bjorn@…
      if (first.single && last.single && !first.last && (first.good || last.good)) first.good = last.good = last.last = true;
    }
    for (const { named, good, last } of columns) for (const cell of good ? named : []) cell.runs.forEach((run) => take(last ? { ...cell, label: "last" } : cell, run, true));
  }

  for (const [i, line] of lines.entries()) for (const mail of line.mails) {
    const nobody = bare(mail.who).includes("\x03"), row = line.table && line.full; // then only what the address vouches for: Kari Moe (Kaja) kaja82@…
    let full = line.full;
    const has = (cell, run, sure) => (take(cell, run, sure), (full ||= run.two));
    for (const other of row ? [line] : [line, ...lines.slice(Math.max(0, i - 6), i).reverse(), ...lines.slice(i + 1, i + 4)]) {
      if (other !== line && other.mails.some((m) => m.who)) continue;
      for (const cell of (other.cells ??= cellsIn(other))) for (const run of cell.runs) {
        const vouched = (run.two || other === line || cell.alone) && (cell.alone ? cell.runs : [run]).some((r) => madeOf(mail.who, r.text));
        const labelled = cell.alone && isName(cell.label); // name: Kari Moe
        // Kari Moe <kari@…>, kari@… (Kari Moe), <a href="mailto:kari@…">Kari Moe</a>
        const shown = other === line && (cell.alone || (run.two && (run.to === cell.to || run.from === cell.from))) &&
          (cell.to <= mail.from ? /^["'*\s]*[<(\[\]]+(?:mailto:)?$/.test(line.text.slice(cell.to, mail.from)) : /^["'\s]*[(>]+\s*$/.test(line.text.slice(mail.to, cell.from)));
        if (run.small ? vouched && (labelled || shown) : vouched || (!row && !cell.tag && (labelled || shown) && (run.two || !nobody))) has(cell, run, vouched || (!nobody && (labelled || run.two)));
      }
    }
    if (row) continue;
    // Bjørn Dahl (bjorn@…), Ella Winter, and Kari Moe (Emma)
    for (const [k, cell] of line.cells.entries()) {
      const before = line.cells[k - 1], [run] = cell.runs;
      const job = run?.two && cell.to <= mail.from && before && madeOf(mail.who, before.runs[0]?.text ?? ""); // Louise Harper, Funeral Arranger – louise@…
      if (cell.alone && !job && run.to === cell.to && names.has(line.at + before?.runs[0]?.from) && (run.two ? /^[\s"'()<>\0]*[;,]["'\s]*$/ : /^ \($/).test(line.text.slice(before.to, cell.from))) has(cell, run, false);
    }
    // What has nothing but its capital letters, in this line or in one right above it.
    for (let k = i; k >= Math.max(0, i - (nobody ? 0 : mail.who ? 4 : 1)) && !full; k--) {
      if (k < i && (lines[k].mails.some((m) => m.who) || !lines[k].text.trim())) break;
      for (const cell of lines[k].cells) if (cell.alone) cell.runs.filter((r) => r.two && !r.small && (/\p{Ll}/u.test(r.text) || (k === i && / /.test(r.text)))).forEach((run) => has(cell, run, false));
    }
    if (!full && mail.who && !nobody) add({ from: line.at + mail.from, to: line.at + mail.to });
  }

  // First and last name in two cells are one name.
  const list = [...names.values()].sort((a, b) => a.from - b.from);
  for (let i = 0; i < list.length; i++) {
    const [one, two] = [list[i], list[i + 1]], last = LAST.test(one.label);
    if (one.name && two?.name && two.from - one.to < 40 && last !== LAST.test(two.label)) {
      one.name = two.name = last ? `${two.name} ${one.name}` : `${one.name} ${two.name}`;
      i++;
    } else if (last) one.sure = false; // that could be a firm
  }
  return list;
}

/** A text cut at every edge, without the blanks and quotes round each part. */
function cut(text, edge) {
  const cells = [];
  let from = 0;
  for (const m of [...text.matchAll(edge), { index: text.length, 0: "" }]) {
    const part = text.slice(from, m.index), inner = part.replace(/^["'\s]+|(?<!["'\s])["'\s]+$/g, ""), at = from + (inner ? part.indexOf(inner) : 0);
    cells.push({ from: at, to: at + inner.length, text: inner });
    from = m.index + m[0].length;
  }
  return cells;
}
