// node --test --test-timeout=60000 plugins/mask/

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { ASK, plugin, family, lab, model, node, PI, provider, remaining, sideBySide, slash, slot, SNAPSHOT, STORE, TOOLS, until } from "../test-lab/lab.mjs";
import { settings, Stream, Vault } from "./vault.mjs";

const { test, play } = sideBySide("mask");
const PROGRAM = slash(path.join(import.meta.dirname, "mask.mjs"));
/** With the least rights that do: it reads its list of names and starts the loop inside. No writing, no network. */
const COMMAND = ["node", "--permission", "--allow-child-process", "--allow-fs-read=*", PROGRAM];
/** The plugin in front of a loop, with its settings. */
const mask = (mine = {}, inner = PI, more = {}) => slot("loop", { use: "loop.mask", command: [...COMMAND, "--", ...inner], config: { mask: mine, ...more } });
const ME = process.env.USERNAME;

// ---- what is found -----------------------------------------------------------------------------

const LIST = settings({
  words: ["Kari Nordmann", "Kari", "Per", "Bærum Bygg AS", "Åse", "blåtind", "Fjord & Kraft", "O'Brien", "K-2024/7"],
  patterns: { CUSTOMER: "\\bC\\d{6}\\b" },
});

/** Each text goes there and back, and nothing else in it changes. */
function there(cases) {
  for (const [text, want] of cases) {
    const vault = new Vault(LIST);
    const got = vault.mask(text);
    assert.equal(got, want, JSON.stringify(text));
    assert.equal(vault.unmask(got), text);
  }
}

test("names from the list, however they are written", () => {
  there([
    ["Kari Nordmann", "NAME_1"], ["KARI NORDMANN.", "NAME_1."], ["kari nordmann", "NAME_1"], ["kari_nordmann.pdf", "NAME_1.pdf"], ["Nordmann, Kari", "NAME_1"], ["KariNordmann", "NAME_1"],
    ["Kari\n  Nordmann", "NAME_1"], ["Kari%20Nordmann", "NAME_1"], ["Karis bil", "NAME_1s bil"], ["KARIS BIL", "NAME_1 BIL"], ["Kari Nordmanns bil", "NAME_1s bil"], ["Hei Kari!", "Hei NAME_1!"],
    ["cv_kari.pdf", "cv_NAME_1.pdf"], ["C:/work/kari/x", "C:/work/NAME_1/x"], ["BÆRUM BYGG AS", "NAME_1"], ["B\\u00e6rum Bygg AS", "NAME_1"], ["B%C3%A6rum%20Bygg%20AS", "NAME_1"],
    ["Åse".normalize("NFD"), "NAME_1"], ["Åses", "NAME_1s"], ["\\u00c5se", "NAME_1"], ["Fjord & Kraft", "NAME_1"], ["Fjord Kraft", "NAME_1"], ["O'Brien O’Brien", "NAME_1 NAME_1B"], ["sak K-2024/7.", "sak NAME_1."],
    ["Ola Nordmann, Kari Nordmann, Nordmann, Kari", "Ola Nordmann, NAME_1, NAME_1B"], ["Blåtind BLÅTIND blåtind", "NAME_1 NAME_1B NAME_1C"], ['{"a":"Hei\\nKari Nordmann\\nHei"}', '{"a":"Hei\\nNAME_1\\nHei"}'], ["Hei\\nKari\\nNordmann", "Hei\\nNAME_1"],
    // Per is also a word. In small letters it counts only as part of something.
    ["5 kr per dag", "5 kr per dag"], ["Per sa", "NAME_1 sa"], ["PER", "NAME_1"], ["per.txt", "NAME_1.txt"],
  ]);
});

/** What becomes of Æ Ø Å æ ø å é ö. The first four were measured in Windows, those of Get-Content with PowerShell 5.1. */
const SPOILT = {
  "a 1252 file through `type`, code page 437": "╞ ╪ ┼ µ ° σ Θ ÷",
  "a 1252 file through `type`, code page 850": "ã Ï ┼ µ ° Õ Ú ÷",
  "a UTF-8 file through Get-Content, code page 437": "A+ A~ A. A▌ A, A¥ Ac A\x14",
  "a UTF-8 file through Get-Content, code page 850": "Ã┼ Ã~ Ã. Ã¦ Ã¸ Ã¥ Ã© Ã¶",
  "UTF-8 read as 1252": "Ã† Ã˜ Ã… Ã¦ Ã¸ Ã¥ Ã© Ã¶",
  "UTF-8 read as 437": "├å ├ÿ ├à ├ª ├╕ ├Ñ ├⌐ ├╢",
  "UTF-8 read as 850": "├å ├ÿ ├à ├ª ├© ├Ñ ├® ├Â",
};
const LOST = "\uFFFD ".repeat(8); // 1252 read as UTF-8: which letter it was cannot be told
const spoil = (text, letters) => text.replace(/[ÆØÅæøåéö]/g, (c) => letters.split(" ")["ÆØÅæøåéö".indexOf(c)]);
const NORWEGIAN = settings({ words: ["Øystein Ødegård", "Åse Østby", "Bjørn Sæther", "KÅRE ÆRLIG", "André Köhler", "Per Bø", "Blåbærtur AS", "Ola Nordmann"] });
const AGREEMENT = [
  "Avtale med Øystein Ødegård, Åse Østby og Bjørn Sæther.", "Ødegård, Øystein\tKÅRE ÆRLIG\tKåres bil\tBJØRN", "cv_bjørn_sæther.pdf", '{"a":"Hei\\nÅse","b":"Per Bø"}', "7A,Bjørn Sæther,André Köhler", "Hei Åse!", "Blåbærtur AS, 20 °C",
  "Ring Bjørn Sæther Nordmann.",
];

test("a name whose letters Windows spoilt is hidden, and comes back as it should be written", () => {
  for (const [how, letters] of Object.entries(SPOILT)) {
    for (const text of AGREEMENT) {
      const vault = new Vault(NORWEGIAN), spoilt = spoil(text, letters);
      const got = vault.mask(spoilt, false, true); // the output of a command
      assert.equal(got, new Vault(NORWEGIAN).mask(text), `${how}: ${spoilt}`);
      assert.equal(vault.unmask(got), text, how);
    }
  }
  // With code page 850 Get-Content makes UTF-8 again of a line in which å and é are the only such letters.
  const vault = new Vault(NORWEGIAN);
  assert.equal(vault.mask("KǾre og AndrǸ", false, true), "NAME_1 og NAME_2");
  assert.equal(vault.unmask("NAME_1 og NAME_2"), "Kåre og André");
  // An American console has no Ø, and PowerShell writes O. If another letter shows that the name is Norwegian, it is put right.
  const seen = (text, list = NORWEGIAN) => { const v = new Vault(list); return v.unmask(v.mask(text, false, true)); };
  assert.equal(seen("Oystein Odegård, ÅSE OSTBY, Bjorn Sæther"), "Øystein Ødegård, ÅSE ØSTBY, Bjørn Sæther");
  // `Oystein` alone can be meant like that, as in the name of a file. So can a word that somebody else on the list has.
  for (const text of ["Oystein, bjorn.pdf, Per Bo", "Kåre Bo"]) assert.equal(seen(text, settings({ words: ["Øystein Ødegård", "Bjørn Sæther", "Per Bø", "Kåre Bo"] })), text);
});

test("a name that stands in a file with spoilt letters is hidden too, and an edit finds it as it stands", () => {
  const hidden = (text) => text.replace(/NAME_\d+[A-Z]?/g, "NAME");
  for (const [how, letters] of Object.entries({ ...SPOILT, "1252 read as UTF-8": LOST })) {
    for (const text of AGREEMENT) {
      const vault = new Vault(NORWEGIAN), spoilt = spoil(text, letters);
      const got = vault.mask(spoilt);
      assert.equal(hidden(got), hidden(new Vault(NORWEGIAN).mask(text)), `${how}: ${spoilt}`);
      assert.equal(vault.unmask(got), spoilt, how);
    }
  }
  // It is the same person in another spelling, also for the process that goes on after this one.
  const vault = new Vault(NORWEGIAN), next = new Vault(NORWEGIAN);
  assert.equal(vault.mask("Bjørn Sæther\nBj├╕rn S├ªther"), "NAME_1\nNAME_1B");
  next.learn(vault.found);
  assert.equal(next.mask("Bj°rn Sµther\nBj├╕rn S├ªther"), "NAME_1C\nNAME_1B");
});

test("signs that only look like spoilt letters stay, also in the output of a command", () => {
  const list = settings({ words: ["Per Bø", "Kari Ås", "Åse", "Øyvind Rø", "Kåre Sæther", "Unni Østby Å. Lien"] });
  for (const text of ["BA, SAS and KLM", "Fjord Bygg A.S, Bergen", "x.s + 1, A.s, A.S", "20 °C, 120 m², 5 µs, ±3 %, N° 5 · § 3", "┌──┬──┐\n│ a│ b│\n├──┼──┤\n└──┴──┘", "├── src\n│   └── App.ts", "João, São Paulo, Ïle, Õun, Úna", "a ~ b, A~B, A+, C-A,", "the \uFFFDscore\uFFFD is 5\uFFFD"]) {
    assert.equal(new Vault(list).mask(text), text);
    assert.equal(new Vault(list).mask(text, false, true), text);
  }
});

test("names nobody listed: next to a mail address, in the address, and in a Windows path", () => {
  there([
    ["Ola Hansen <ola@x.no>", "NAME_1 <EMAIL_1>"], ["mail ola.hansen@x.no, Ola Hansen", "mail EMAIL_1, NAME_1"], ["ola.hansen@x.no is ola hansen or Hansen, Ola", "EMAIL_1 is ola hansen or NAME_1"],
    ["C:\\Users\\olah\\x", "C:\\Users\\NAME_1\\x"], ['"C:\\\\Users\\\\olah\\\\x"', '"C:\\\\Users\\\\NAME_1\\\\x"'], ["C:/Users/olah/x /c/Users/olah", "C:/Users/NAME_1/x /c/Users/NAME_1"], ["C:\\Users\\Public\\x", "C:\\Users\\Public\\x"],
    ["C:\\Users\\Ola Hansen\\Documents", "C:\\Users\\NAME_1\\Documents"], ['"C:\\\\Users\\\\Ola Hansen"', '"C:\\\\Users\\\\NAME_1"'], ["C:\\Users\\olah and src/x", "C:\\Users\\NAME_1 and src/x"], ["cd C:\\Users\\olah And more", "cd C:\\Users\\NAME_1 And more"],
  ]);
});

test("mail addresses, phone numbers, accounts, cards and personal numbers", () => {
  there([
    ["a@b.no", "EMAIL_1"], ["kåre@bærum.no", "EMAIL_1"], ["<x.y+z@mail.example.co.uk>", "<EMAIL_1>"], ["mailto:a@b.no?x", "mailto:EMAIL_1?x"], ["q=a%40b.no&", "q=EMAIL_1&"], ["\\nola@x.no", "\\nEMAIL_1"], ["A@B.NO a@b.no", "EMAIL_1 EMAIL_1B"],
    ["+47 912 34 567", "PHONE_1"], ["+4791234567", "PHONE_1"], ["004791234567", "PHONE_1"], ["912 34 567", "PHONE_1"], ["91 23 45 67", "PHONE_1"], ["(555) 123-4567", "PHONE_1"], ["555-123-4567", "PHONE_1"], ["+1 (555) 123-4567", "PHONE_1"], ["+44 20 7946 0958", "PHONE_1"],
    ["07700 900142", "PHONE_1"], ["1,01632 960233,2", "1,PHONE_1,2"], ["call 020 7946 0958.", "call PHONE_1."], ["070-123 45 67", "PHONE_1"], ["06 12 34 56 78", "PHONE_1"],
    ['"phone": "91234567"', '"phone": "PHONE_1"'], ["Tlf. nr. 91234567", "Tlf. nr. PHONE_1"], ["mobil: 91234567", "mobil: PHONE_1"], ["phoneNumber=91234567", "phoneNumber=PHONE_1"], ["a\\n+47 912 34 567", "a\\nPHONE_1"],
    ["8601.11.17947", "ACCOUNT_1"], ["8601 11 17947", "ACCOUNT_1"], ["kontonr 86011117947", "kontonr ACCOUNT_1"], ["NO9386011117947", "ACCOUNT_1"], ["NO93 8601 1117 947 AND", "ACCOUNT_1 AND"], ["DE89370400440532013000", "ACCOUNT_1"], ["GB82 WEST 1234 5698 7654 32", "ACCOUNT_1"],
    ["4111 1111 1111 1111", "CARD_1"], ["2 4111-1111-1111-1111", "2 CARD_1"], ["4012 4111 1111 1111 1111", "4012 CARD_1"], ["4111111111111111", "CARD_1"], ["378282246310005", "CARD_1"], ["3782 822463 10005", "CARD_1"],
    ["01010750160", "SSN_1"], ["010107 50160", "SSN_1"], ["123-45-6789", "SSN_1"], ["811218-9876", "SSN_1"], ["C123456", "CUSTOMER_1"],
    // In a table a number follows a comma, and the next one may too.
    ["204417,Ola,901 23 456,204418", "204417,Ola,PHONE_1,204418"], ["204418,+47 934 11 222", "204418,PHONE_1"], ["7;8601.11.17947;5", "7;ACCOUNT_1;5"], ["1,4111 1111 1111 1111,2", "1,CARD_1,2"], ["204417\t123-45-6789", "204417\tSSN_1"],
    ['id,phone\n1,90123456\r\n2,"4790123457"\n', 'id,phone\n1,PHONE_1\r\n2,"PHONE_2"\n'],
  ]);
});

test("numbers without blanks, in a sentence, a list or a table", () => {
  there([
    ["Ring meg på 91234567 i kveld", "Ring meg på PHONE_1 i kveld"], ["Nummeret mitt er 91234567.", "Nummeret mitt er PHONE_1."], ["91234567 er nummeret mitt", "PHONE_1 er nummeret mitt"], ["SMS til 91234567!", "SMS til PHONE_1!"], ["Er 45678901 riktig?", "Er PHONE_1 riktig?"],
    ["Ola Hansen, 91234567, Oslo", "NAME_1, PHONE_1, Oslo"], ["Styreleder (91234567)", "Styreleder (PHONE_1)"], ["Styreleder,91234567 etter 16", "Styreleder,PHONE_1 etter 16"], ["ring «91234567»", "ring «PHONE_1»"], ["**91234567**", "**PHONE_1**"], ["- 91234567\r\n- 45678901\r\n", "- PHONE_1\r\n- PHONE_2\r\n"], ["1. 91234567", "1. PHONE_1"], ["> 91234567 virker", "> PHONE_1 virker"],
    ["mob.: 91234567", "mob.: PHONE_1"], ["Jobb: 91234567", "Jobb: PHONE_1"], ["SMS:91234567", "SMS:PHONE_1"], ["91234567, 45678901 eller 92345678", "PHONE_1, PHONE_2 eller PHONE_3"], ["kveld 91234567/45678901", "kveld PHONE_1/PHONE_2"], ["47 91234567", "47 PHONE_1"], ["ring 4791234567 nå", "ring PHONE_1 nå"],
    ["Oslo   91234567   10-16", "Oslo   PHONE_1   10-16"], ["| Oslo | 91234567 |", "| Oslo | PHONE_1 |"], ['{"text":"Ring 91234567\\nHilsen","nr":"45678901"}', '{"text":"Ring PHONE_1\\nHilsen","nr":"PHONE_2"}'], ["<td>91234567</td>", "<td>PHONE_1</td>"],
    ["Kontonummeret er 15034123400.", "Kontonummeret er ACCOUNT_1."], ["Betal 500 kr til 15034123400 innen fredag", "Betal 500 kr til ACCOUNT_1 innen fredag"], ["navn;til;sum\nx;15034123400;500", "navn;til;sum\nx;ACCOUNT_1;500"], ["| 15034123400 | 500 |", "| ACCOUNT_1 | 500 |"], ['{"to":"15034123400"}', '{"to":"ACCOUNT_1"}'],
    ["Fødselsnummeret er 01010750160.", "Fødselsnummeret er SSN_1."], ["født 010107 50160, konto 15034123400", "født SSN_1, konto ACCOUNT_1"],
    ["Text 07700900123 when you are there", "Text PHONE_1 when you are there"], ["name,mobile\nx,07700900123,y", "name,mobile\nx,PHONE_1,y"], ["Call 555.123.4567.", "Call PHONE_1."], ["555.123.4567 or 1 555.123.4568", "PHONE_1 or 1 PHONE_2"], ["Tlf. 22334455", "Tlf. PHONE_1"],
  ]);
});

test("ordinary numbers without blanks stay", () => {
  for (const text of [
    // One digit is wrong, so it is no account and no person.
    "Kontonummeret er 15034123401.", "Fødselsnummeret er 01010750161.", "x;15034123401;500", "12345678901 12345678902",
    "kr 45000000", "45000000 kr", "Sum: NOK 95 000 000, NOK 95000000", "47185920 bytes", "47185920 B", "Size: 47185920", "Length : 47185920", '{"id": 48213377, "size":94371840}', "const MAX = 47185920;", "f(48213377)", "id = 48213377", "id=48213377&x=1", "#48213377", "/orders/48213377/lines", "/orders/48213377", "[40000000, 45000000, 50000000]",
    "-rw-r--r-- 1 shop shop 47185920 Dec 23 10:00 backup.zip", "-rw-r--r-- 1 shop shop 47185920 23. des. 10:00 backup.zip", "-a----  12/23/2026  10:00 AM  47185920 backup.zip", "-a----  23.12.2026  10:00  47185920 backup.zip", "48213377.pdf", "91234567.5", "sum 91234567,50", "3.91234567", "x91234567", "91234567x", "-91234567", "$91234567", "0x45678901",
    "7700900123", "107700900123", "0770090012", "1.555.123.4567", "555.123.4567.8", "555.123.456", "155.123.4567", "99.555.123.4567", "Ring 22334455",
  ]) assert.equal(new Vault(LIST).mask(text), text);
});

test("a page of ordinary code, tables and logs: how many numbers are taken for private ones", (t) => {
  // They all look like a mobile number or an account: 8 digits that begin with 4 or 9, or 11 digits.
  const page = readFileSync(path.join(import.meta.dirname, "texts", "ordinary.txt"), "utf8");
  const alike = page.match(/(?<!\d)(?:[49]\d{7}|\d{11})(?!\d)/g).length, found = new Vault().look(page);
  t.diagnostic(`${found.length} of ${alike} numbers: ${found.map((h) => page.slice(h.from, h.to)).join(" ")}`);
  assert.equal(alike, 96);
  assert.ok(found.length <= 26, `${found.length} taken for private`); // README.md gives this number
});

test("what was learned once stays known", () => {
  const vault = new Vault(LIST);
  assert.equal(vault.mask("API_KEY=abc123def456 ola.hansen@x.no"), "API_KEY=SECRET_1 EMAIL_1");
  assert.equal(vault.mask("abc123def456 Ola Hansen"), "SECRET_1 NAME_1");
  const next = new Vault(LIST);
  next.learn([["SECRET_4", "abc123def456"], ["EMAIL_3", "ola.hansen@x.no"]]);
  assert.equal(next.mask("abc123def456 Ola Hansen a@b.no API_KEY=other123"), "SECRET_4 NAME_1 EMAIL_4 API_KEY=SECRET_5");
  assert.equal(next.mask("customer.service@x.no: Customer Service"), "EMAIL_5: Customer Service");
});

test("one stand-in for finds that overlap, and it is a key if one of them is", () => {
  const vault = new Vault(settings({ patterns: { LINE: "key .*" } }));
  assert.equal(vault.mask("key x API_KEY=abc123def456 y"), "SECRET_1");
  assert.equal(vault.mask("key x a@b.no y"), "LINE_1");
});

test("a name in more spellings than there are letters", () => {
  const vault = new Vault(LIST);
  const spellings = Array.from({ length: 60 }, (_, n) => [..."kari"].map((c, i) => (n >> i) & 1 ? c.toUpperCase() : c).join("") + "_-. "[n >> 4] + "Nordmann");
  const text = spellings.join(" | ");
  assert.equal(new Set(vault.mask(text).split(" | ")).size, 60);
  assert.equal(vault.unmask(vault.mask(text)), text);
});

test("what had been given away before it was clear that it is private", () => {
  const vault = new Vault(settings({ keep: ["post@x.no"] }));
  assert.deepEqual([vault.mask("Ola Hansen has abc123def456. C:\\Users\\olah\\x post@x.no"), vault.late()], ["Ola Hansen has abc123def456. C:\\Users\\NAME_1\\x post@x.no", []]);
  vault.mask("ola.hansen@x.no, API_KEY=abc123def456");
  assert.deepEqual(vault.late(), [["NAME", "Ola Hansen"], ["SECRET", "abc123def456"]]);
});

test("ordinary text and code stay as they are", () => {
  for (const text of [
    "2026-12-23T10:15:30.123Z 192.168.10.120 10.0.0.1 v1.2.3 build 20261223", "lodash@4.17.21 react@19.0.0-rc.1 @types/node@22.1.0", "logo@2x.png icon@3x.webp", "git@github.com:acme/shop.git", "@media (max-width: 600px)", "commit 6e8de6049f1c2ab34cd56ef7890123456789abcd",
    "const token = getToken(); let password = user.password; secret = config.secret", "password: string;", "token: str = None", "interface A { password: string; token?: string }", "def login(user: str, password: str) -> bool:", "API_KEY = process.env.API_KEY", "API_KEY=os.environ['API_KEY']", "TOKEN=$TOKEN KEY=${KEY} X_KEY=%X_KEY%",
    "MAX_TOKENS=4000 max_tokens: 4096", "PASSWORD=<your password>", "password: your-password", "SORT_KEY=createdAt PRIMARY_KEY=id", "{ token: 'keyword' }", 'const KEY = "a"', "Bearer authentication is used. Basic understanding. Token based", "10 20 30 40 50 60 70", "rgb(20, 30, 40)", "1234567890", "12345678901", "1700000000000", "0x1234567890abcdef",
    "3.14159265358979", "ISBN 978-3-16-148410-0", "f47ac10b-58cc-4372-a567-0e02b2c3d479", "https://example.com/a?b=1#c", "https://user@host/x", "sum(1..10) a[0..9]", "npm run test:unit -- --watch", "per dag, even, odd", "sha512-abcdEFGH0123456789+/abcdEFGH0123456789==", "SELECT * FROM users WHERE id = 5", "x@y foo@bar a+b@c", "12 345 678,00 kr",
    "0123456789", "01-02-2026 10:15", "01 02 2026 10 15", "3f 01 00 00 00 50 32", "ISBN 0-306-40615-2", "0100 0203 0405 0607", "name_1 NAME_ NAME_X XNAME_1 KEY_1", "sha384-oqVuAfXRKap7fdgcCY5uykM6+R9GqQ8K/uxy9rx7HNQlGYl1kPzQho1wx4JwY8wC", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "docker run -u 1000:1000 x", "a?page=2&sort=name&key=id&token=next",
    // All of these were hidden once, in the source of real packages.
    "fn task_is_done_counted_and_priced() {", "--no-network-family-autoselection", 'const ENV_KEY = "AWS_ACCESS_KEY_ID";', 'const TOKEN_URL = "https://auth.example.com/oauth/token2";', 'const TOKEN_PATH = "/v1/oauth/token";', 'const X_TOKEN = "x-aws-ec2-metadata-token";', "credential: RegisteredX509Credential;",
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/", "<Buffer 30 31 32 33>", "12e5db694bb5335684733061b60c88e4e413d438", "this.lo+4294967296*this.hi", "9.99e+1000000000", '"PWD": "/home/x/shop"', "Authorization: Bearer [redacted]", "C:\\Users\\...", "C:\\Users\\%USERNAME%\\x", "This SDK (`@google/genai`)",
    "password is required", "the password is wrong", "x(); password = password2;", "token = parts[2].trim()", "secret = sha256(x)", 'password: "DB_PASSWORD_2"', "a rate of 3,001234567890",
  ]) assert.equal(new Vault(LIST).mask(text), text);
});

test("keep and off: what is fine to send", () => {
  const mask = (mine, text) => new Vault(settings(mine)).mask(text);
  assert.equal(mask({ keep: ["post@acme.no", "@our.org"] }, "post@acme.no, me@our.org, a@acme.no"), "post@acme.no, me@our.org, EMAIL_1");
  assert.equal(mask({ words: ["Ola Hansen", "Kari"], keep: ["ola.hansen@x.no", "kari"] }, "ola.hansen@x.no, Ola Hansen, Kari"), "ola.hansen@x.no, NAME_1, Kari");
  assert.equal(mask({ keep: ["ola.hansen@x.no"] }, "ola.hansen@x.no, Ola Hansen"), "ola.hansen@x.no, Ola Hansen");
  assert.equal(mask({ words: ["Kari"], off: ["PHONE", "NAME"] }, "Kari, 912 34 567, C:\\Users\\olah\\x, a@b.no"), "Kari, 912 34 567, C:\\Users\\olah\\x, EMAIL_1");
});

/** The same numbers on every run. */
function dice(seed) {
  return (n) => (seed = (seed * 48271) % 2147483647) % n;
}

test("any mixture comes back to the last byte, also in pieces, in another process and later", () => {
  const PIECES = ["Kari Nordmann", "Kari", "KARI", "kari", "Per", "Bærum Bygg AS", "\\u00c5se", "blåtind", "ola.hansen@x.no", "Ola Hansen", "a@b.no", "+47 912 34 567", "912 34 567", "8601.11.17947", "4111 1111 1111 1111", "NO9386011117947", "hunter2", "PASSWORD=", "API_KEY=abc123def4", "abc123def4",
    "password: ", '"', "'", "`", "\\n", "\\", "\n", "\r\n", " ", " ", " ", "_", "-", ".", ",", "=", ":", "/", "@", "(", "<", ">", "&", "%20", "%40", "s", "S", "B", "x", "1", "12", "NAME_1", "NAME_2B", "NAME\\_1", "EMAIL_1", "SECRET_1", "TEXT_1", "TEXT_", "NAME", "_1", "C123456", "C:\\Users\\olah\\",
    "sk-abcdefghijklmnop1234", "://u:pw12345@h", "\u2028", "e\u0301", "🙂", "Bearer ", "mary.o'neil@x.no", "\\u003c", "\\u0027", "%C3%B8", "%2", "\\u00", "&#39;", "&lt;", "+", "Bj\\u00f8rn",
    "B├ªrum Bygg AS", "┼se", "A.se", "Ã~", "A~", "blÃ¥tind", "blA¥tind", "\uFFFDse", "°", "91234567", "45678901", "15034123400", "07700900123", "555.123.4567", "kr "];
  const roll = dice(5);
  for (const end = Date.now() + 1500; Date.now() < end; ) {
    const vault = new Vault(LIST);
    const texts = Array.from({ length: 4 }, () => Array.from({ length: roll(16) }, () => PIECES[roll(PIECES.length)]).join("") + " Kari Nordmann ");
    const masked = texts.map((text) => vault.mask(text));
    const other = new Vault(LIST);
    other.learn(JSON.parse(JSON.stringify(vault.found)));
    for (const [n, text] of texts.entries()) {
      assert.match(masked[n], /[A-Z]+_\d+[A-Z]? $/, JSON.stringify(text));
      assert.equal(vault.unmask(masked[n]), text);
      assert.equal(other.unmask(masked[n]), text);
      const stream = new Stream(vault);
      let out = "";
      for (let at = 0; at < masked[n].length; ) out += stream.push(masked[n].slice(at, (at += 1 + roll(5))));
      assert.equal(out + stream.end(), vault.show(masked[n]));
    }
  }
});

test("a text made to be slow, and a list of 20,000 names, take no time", () => {
  const vault = new Vault(settings({ words: Array.from({ length: 20_000 }, (_, i) => `Person${i.toString(36)} Family${i}`) }));
  for (const piece of ["a", "A", "4", "4 ", " ", "\n", "\\", "\\n", "eyJ", "a@", "a.", "A.", "Ab ", "://a:", "password=", 'password: "', "_KEY", "--a", "--password ", "PASSWORD", "NAME_1", "%C3%A5", "-----BEGIN PRIVATE KEY-----", "Persona Family10 ",
    "secret>", "token:", "password=(", "password=<", "password=a(", 'password"\n', "secret ", "Cookie: ", "mysql ", "password=a||", "token=a1", "key[", "$", "a!", "91234567 ", "91234567/", "15034123400;", "f(x, 91234567"]) {
    const text = piece.repeat(200_000 / piece.length);
    const began = Date.now();
    assert.equal(vault.unmask(vault.mask(text)), text);
    assert.ok(Date.now() - began < 2000, `${Date.now() - began} ms for ${JSON.stringify(piece)}`);
  }
});

// ---- between harewire and a loop ---------------------------------------------------------------

/** A loop for tests: writes down what it gets, and sends what its config says. `[method, params, true]` waits for an answer. */
const INNER = `
import { appendFileSync } from "node:fs";
let rest = "", n = 0, config;
const waiting = new Map();
const send = (m) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...m }) + "\\n");
const ask = (method, params) => new Promise((done) => (waiting.set(++n, done), send({ id: n, method, params })));
async function got(m) {
  appendFileSync("heard.jsonl", JSON.stringify(m) + "\\n");
  if (!m.method) return waiting.get(m.id)(m.result ?? m.error);
  if (m.method === "hello") return (config = m.params.config), send({ id: m.id, result: { id: "loop.test", contract: "loop", version: "1.2", ...config.says } });
  if (m.method === "cancel") return process.exit(0);
  for (const [method, params, waits] of config.plan.shift() ?? []) waits ? await ask(method, params) : method === "print" ? process.stdout.write(params) : method === "exit" ? (console.error("Error: out of coffee"), process.exit(3)) : send({ method, params });
  send(config.fails ? { id: m.id, error: { message: config.fails } } : { id: m.id, result: { text: config.end ?? "done" } });
}
process.stdin.setEncoding("utf8").on("data", (d) => { const all = (rest + d).split("\\n"); rest = all.pop(); all.forEach((l) => got(JSON.parse(l))); }).on("end", () => process.exit(0));
`;
/** The plugin with that loop inside, and what it heard. `answer` is harewire's side. */
async function between(t, mine, config, answer) {
  const l = lab(t, "mask").write({ "inner.mjs": INNER });
  const b = plugin(t, ["node", PROGRAM, "--", "node", "inner.mjs"], { cwd: l.dir, answer });
  const said = await b.ask("hello", { contract: "loop", version: "1.2", config: { mask: mine, ...config } });
  const inside = () => l.read("heard.jsonl").trim().split("\n").map((x) => JSON.parse(x));
  return { l, b, said, inside, job: (more = {}) => b.ask("run", { goal: "Write to Kari", run: "r1", tools: TOOL, instructions: "Be brief.", message: null, story: [{ role: "person", text: "Write to Kari" }], resume: null, ...more }) };
}
const TOOL = [
  { id: "file.write", name: "file_write", description: "Write a file for Kari.", effect: "write", parameters: { type: "object", properties: { path: { type: "string" } } } },
  { id: "file.search", name: "file_search", description: "", effect: "read", parameters: {} },
  { id: "shell", name: "shell", description: "", effect: "exec", parameters: {} },
  { id: "post/send", name: "post_send", description: "", effect: "write", parameters: {} },
];
const KARI = { words: ["Kari", "Fjord & Kraft"] };

test("the loop inside gets everything it would get without the plugin, but no private text", async (t) => {
  const plan = [[["step", {}, true], ["said", { text: "NAME_1 has EMAIL_1", wants: 1, used: { input: 5 }, own: { thought: "EMAIL_1" } }], ["tool", { call: "1:a", tool: "file.write", args: { path: "NAME_1.txt", list: [{ NAME_1: "EMAIL_1" }], n: 5 } }, true], ["save", { role: "x", content: "EMAIL_1" }], ["note", { text: "about NAME_1" }]]];
  const { b, said, inside, job } = await between(t, KARI, { plan, end: "Done, NAME_1." }, (method) =>
    ({ step: { tokens_left: 9, tools: [...TOOL, { id: "x", name: "x", description: "From Kari", effect: "read", parameters: { default: "kari@x.no" } }] }, tool: { output: "Sent to Kari, 4111 1111 1111 1111", is_error: false, killed: false } })[method]);
  assert.deepEqual(said, { id: "loop.mask", contract: "loop", version: "1.2" });
  assert.deepEqual(await job({ goal: "Write to Kari <kari@x.no>", message: null, story: [{ role: "person", text: "Write to Kari <kari@x.no>" }] }), { text: "Done, Kari." });

  // What went in.
  const [hello, run, step, tool] = inside();
  assert.deepEqual(hello.params, { contract: "loop", version: "1.2", config: { plan, end: "Done, NAME_1." } });
  assert.equal(run.params.goal, "Write to NAME_1 <EMAIL_1>");
  assert.deepEqual([run.params.run, run.params.message, run.params.resume], ["r1", null, null]);
  assert.deepEqual(run.params.story, [{ role: "person", text: "Write to NAME_1 <EMAIL_1>" }]);
  assert.deepEqual(run.params.tools[0], { ...TOOL[0], description: "Write a file for NAME_1." });
  assert.match(run.params.instructions, /^Be brief\.\nPrivate texts are replaced/);
  assert.deepEqual([step.result.tokens_left, step.result.tools.at(-1)], [9, { id: "x", name: "x", description: "From NAME_1", effect: "read", parameters: { default: "EMAIL_1" } }]);
  assert.deepEqual(tool.result, { output: "Sent to NAME_1, CARD_1", is_error: false, killed: false });

  // What came out, in the same order.
  const pairs = [["NAME_1", "Kari"], ["EMAIL_1", "kari@x.no"]];
  assert.deepEqual(b.heard.map((m) => [m.method, m.params]), [
    ["step", {}],
    ["said", { text: "Kari has kari@x.no", wants: 1, used: { input: 5 }, own: { by: b.heard[1].params.own.by, entry: { thought: "EMAIL_1" }, mask: pairs } }],
    ["tool", { call: "1:a", tool: "file.write", args: { path: "Kari.txt", list: [{ Kari: "kari@x.no" }], n: 5 } }],
    ["save", { by: b.heard[1].params.own.by, entry: { role: "x", content: "EMAIL_1" }, mask: [...pairs, ["CARD_1", "4111 1111 1111 1111"]] }],
    ["note", { text: "about Kari" }],
    ["note", { text: "mask: the model got stand-ins for 1 name, 1 mail address, 1 card number" }],
  ]);
});

test("a name in small letters is put back in the path of a file, and nowhere else", async (t) => {
  const files = [["letters/letter_name_1.txt", "letters/letter_Kari.txt"], ["Letter-Name-1.txt", "Letter-Kari.txt"], ["name_1/a.txt", "Kari/a.txt"], ["name_2.txt", "name_2.txt"], ["my_surname_1.txt", "my_surname_1.txt"], ["name_12.txt", "name_12.txt"], ["secret_1.txt", "secret_1.txt"], ["email_1.html", "email_1.html"]];
  const write = (path) => ["tool", { call: "1", tool: "file.write", args: { path, content: "name_1 = 'NAME_1'" } }, true], run = (command) => ["tool", { call: "2", tool: "shell", args: { command } }, true];
  const plan = [[...files.map(([path]) => write(path)), run("type name_1.txt")]], answer = () => ({ output: "ok", is_error: false, killed: false });
  const { b, job } = await between(t, KARI, { plan, end: "It is in letter_name_1.txt" }, answer);
  assert.deepEqual(await job({ goal: "Write to Kari <kari@x.no>, password: hunter2hunter2", story: [] }), { text: "It is in letter_name_1.txt" });
  const args = b.heard.filter((m) => m.method === "tool").map((m) => m.params.args);
  assert.deepEqual(args, [...files.map(([, path]) => ({ path, content: "name_1 = 'Kari'" })), { command: "type name_1.txt" }]);

  // There is a file with this name, and the model has seen it.
  const other = await between(t, KARI, { plan: [[run("dir"), write("name_1.txt"), write("letter_name_1.txt")]] }, (_, { tool }) => ({ ...answer(), output: tool === "shell" ? "a.txt\nname_1.txt" : "ok" }));
  await other.job({ goal: "Write to Kari", story: [] });
  assert.deepEqual(other.b.heard.filter((m) => m.method === "tool" && m.params.tool === "file.write").map((m) => m.params.args.path), ["name_1.txt", "letter_name_1.txt"]);
});

test("an entry goes back to the loop that wrote it, unchanged, and to no other", async (t) => {
  const plan = [[["said", { text: "EMAIL_1", wants: 0, own: { a: 1 } }], ["save", { b: "EMAIL_1" }]], [], []];
  const first = await between(t, KARI, { plan });
  await first.job({ goal: "Mail kari@x.no", story: [] });
  const [own, entry] = [first.b.heard[0].params.own, first.b.heard[1].params];
  const later = { goal: "Mail kari@x.no", message: "and ola@x.no", resume: { saved: [entry], calls: [{ call: "1", tool: "shell", state: "done", output: "kari@x.no", is_error: false }] }, story: [{ role: "person", text: "Mail kari@x.no" }, { role: "model", text: "kari@x.no", wants: 0, own, calls: [] }, { role: "person", text: "and ola@x.no" }] };
  const heard = async (mine, config, job = later) => {
    const again = await between(t, mine, { plan: [], ...config });
    await again.job(job);
    return again.inside()[1].params;
  };
  // The numbers of before, also where today's order would give others.
  const before = (e) => JSON.parse(JSON.stringify(e).replaceAll("EMAIL_1", "EMAIL_7"));
  const old = await heard(KARI, {}, { ...later, resume: { ...later.resume, saved: [before(entry)] }, story: [] });
  assert.deepEqual([old.goal, old.message, old.resume.saved], ["Mail EMAIL_7", "and EMAIL_8", [{ b: "EMAIL_7" }]]);
  const same = await heard(KARI, {});
  assert.deepEqual(same.resume, { saved: [{ b: "EMAIL_1" }], calls: [{ call: "1", tool: "shell", state: "done", output: "EMAIL_1", is_error: false }] });
  assert.deepEqual([same.story[1], same.message], [{ role: "model", text: "EMAIL_1", wants: 0, own: { a: 1 }, calls: [] }, "and EMAIL_2"]);
  // Another loop, or other settings: what it kept may show what should now be hidden. There is the story instead.
  for (const other of [await heard({ words: ["Kari", "Ola"] }, {}), await heard(KARI, { says: { id: "loop.other" } })]) {
    assert.deepEqual([other.resume.saved, other.story[1].own, other.story[1].text], [[], undefined, "EMAIL_1"]);
  }
});

test("harewire keeps each stand-in once in each place, also over a restart", async (t) => {
  const twice = [["said", { text: "a", wants: 0, own: {} }], ["save", {}], ["said", { text: "b", wants: 0, own: {} }], ["save", {}]];
  const first = await between(t, KARI, { plan: [twice] });
  await first.job({ goal: "Kari", message: null, story: [] });
  const kept = (b) => b.heard.filter((m) => ["said", "save"].includes(m.method)).map((m) => (m.params.own ?? m.params).mask?.map(([label]) => label));
  assert.deepEqual(kept(first.b), [["NAME_1"], ["NAME_1"], undefined, undefined]);
  const again = await between(t, KARI, { plan: [twice] });
  const [own, entry] = [first.b.heard[0].params.own, first.b.heard[1].params];
  await again.job({ goal: "Kari", message: "a@b.no", resume: { saved: [entry], calls: [] }, story: [{ role: "model", text: "a", wants: 0, own, calls: [] }] });
  assert.deepEqual(kept(again.b), [["EMAIL_1"], ["EMAIL_1"], undefined, undefined]);
});

test("the name of a key means the key where the model or the person wrote it, and only letters in a file", async (t) => {
  const { inside, job } = await between(t, KARI, { plan: [[]] });
  await job({
    goal: "password: 'hunter2hunter2'",
    message: "Put SECRET_1 into x.txt",
    story: [
      { role: "person", text: "password: 'hunter2hunter2'" },
      { role: "model", text: "I have SECRET_1", wants: 1, own: null, calls: [{ call: "1", tool: "shell", args: { command: "echo SECRET_1" }, state: "denied", output: "SECRET_1 is a key", is_error: true }, { call: "2", tool: "file.read", args: { path: "a" }, state: "done", output: "SECRET_1", is_error: false }] },
      { role: "person", text: "a@b.no is not EMAIL_1" },
      { role: "person", text: "Put SECRET_1 into x.txt" },
    ],
  });
  const { message, story } = inside()[1].params;
  assert.equal(story[2].text, "EMAIL_1 is not TEXT_2"); // only a key is ever left standing in what a person reads
  assert.equal(message, "Put SECRET_1 into x.txt");
  assert.deepEqual([story[1].text, story[1].calls[0].args.command, story[1].calls[0].output, story[1].calls[1].output, story[3].text], ["I have SECRET_1", "echo SECRET_1", "SECRET_1 is a key", "TEXT_1", "Put SECRET_1 into x.txt"]);
});

test("a loop that wants an answer to all it sends gets it, also a no", async (t) => {
  const plan = [[["save", { a: 1 }, true], ["said", { text: "NAME_1", wants: 0 }, true], ["step", {}, true]]];
  const { b, inside, job } = await between(t, KARI, { plan }, (method) => (method === "step" ? new Error("no money left for Kari") : {}));
  await job();
  assert.deepEqual(b.heard.map((m) => [m.method, m.id !== undefined]).slice(0, 3), [["save", true], ["said", true], ["step", true]]);
  assert.deepEqual(inside().slice(2), [{ jsonrpc: "2.0", id: 1, result: {} }, { jsonrpc: "2.0", id: 2, result: {} }, { jsonrpc: "2.0", id: 3, error: { code: -32000, message: "no money left for Kari" } }]);
});

test("a call that cannot mean what the model thinks is held back, and it learns why", async (t) => {
  const calls = [
    ["shell", { command: "type NAME_1.txt" }, null, "type Kari.txt"],
    ["shell", { command: "echo NAME_2" }, /NAME_2 holds characters that mean something/],
    ["shell", { command: 'echo "NAME_2"' }, null, 'echo "Fjord & Kraft"'],
    ["shell", { command: "echo NAME_3" }, /NAME_3 holds a blank or the like\. Put it in double quotes/],
    ["shell", { command: 'echo "NAME_3"' }, null, 'echo "Ola Hansen"'],
    ["shell", { command: "login SECRET_1" }, /SECRET_1 is a key or password/],
    ["post/send", { to: "EMAIL_1", text: "SECRET_1" }, /SECRET_1 is a key or password/],
    ["post/send", { to: "EMAIL_1" }, null, "ola.hansen@x.no"],
    ["file.write", { path: "a", content: "K=SECRET_1" }, null, "K=hunter2hunter2"],
    ["file.search", { pattern: "PHONE_1|x" }, null, "\\+47 912 34 567|x"],
    ["file.write", { path: "EMAIL_7" }, /EMAIL_7 stands for nothing/],
    ["file.write", { path: "EMAIL_7" }, null, "EMAIL_7"],
    ["file.write", { path: "EMAIL_7" }, null, "EMAIL_7"],
  ];
  const plan = [calls.map(([tool, args], n) => ["tool", { call: `c${n}`, tool, args }, true])];
  const answer = (_, { call }) => ({ output: { c0: "ok NAME_1", c12: "ok EMAIL_7" }[call] ?? "ok", is_error: false, killed: false });
  const { b, inside, job } = await between(t, KARI, { plan }, answer);
  await job({ goal: "Kari, Fjord & Kraft, Ola Hansen <ola.hansen@x.no>, password: 'hunter2hunter2', +47 912 34 567" });
  const answers = inside().filter((m) => m.result?.output).map((m) => m.result);
  const [sent, notes] = [b.heard.filter((m) => m.method === "tool"), b.heard.filter((m) => m.params.rejected)];
  for (const [n, [tool, args, refused, real]] of calls.entries()) {
    const sentIt = sent.find((m) => m.params.call === `c${n}`)?.params;
    const note = notes.find((m) => m.params.rejected.call === `c${n}`)?.params;
    if (refused) {
      assert.match(answers[n].output, refused);
      assert.deepEqual([answers[n].is_error, sentIt, note.rejected.tool], [true, undefined, tool]);
      assert.equal(JSON.stringify(note).includes("hunter2hunter2"), false); // the log does not get a key either
    } else assert.ok(Object.values(sentIt.args).includes(real), JSON.stringify([args, sentIt.args]));
  }
  // What only looks like a stand-in gets one itself, but not if the model wrote those letters.
  assert.deepEqual([answers[0].output, answers.at(-1).output], ["ok TEXT_1", "ok EMAIL_7"]);
});

test("a name that lost letters on its way through a command is not put into anything, and why is said", async (t) => {
  const lost = "Avtale med \uFFFDystein \uFFFDdeg\uFFFDrd.", spoilt = "Avtale med ╪ystein ╪degσrd.", right = "Avtale med Øystein Ødegård.";
  const calls = [
    ["shell", { command: "node show.mjs" }, lost, "Avtale med NAME_1."],
    ["file.write", { path: "a.txt", content: "Hei NAME_1" }, null, /^NAME_1 lost letters .* file\.read/],
    ["shell", { command: 'echo "NAME_1"' }, null, /^NAME_1 lost letters/],
    ["file.read", { path: "avtale.txt" }, right, "Avtale med NAME_1B."],
    ["file.write", { path: "a.txt", content: "Hei NAME_1B" }, "ok", "ok", "Hei Øystein Ødegård"],
    ["shell", { command: "type avtale.txt" }, spoilt, "Avtale med NAME_1B."],
    // In this file the letters are spoilt themselves. An edit has to find them.
    ["file.read", { path: "old.txt" }, spoilt, "Avtale med NAME_1C."],
    ["file.edit", { path: "old.txt", old: "NAME_1C", new: "NAME_1B" }, "ok", "ok", "╪ystein ╪degσrd"],
  ];
  const plan = [calls.map(([tool, args], n) => ["tool", { call: `c${n}`, tool, args }, true]), []];
  const answer = (_, { call = "c0" }) => ({ output: calls[call.slice(1)][2], is_error: false, killed: false });
  const { b, inside, job } = await between(t, { words: ["Øystein Ødegård"] }, { plan, end: "Hei NAME_1." }, answer);
  assert.deepEqual(await job({ goal: "x" }), { text: "Hei \uFFFDystein \uFFFDdeg\uFFFDrd." }); // the person sees what came
  const answers = inside().filter((m) => m.result?.output).map((m) => m.result);
  for (const [n, [tool, , , want, real]] of calls.entries()) {
    const sent = b.heard.find((m) => m.method === "tool" && m.params.call === `c${n}`)?.params;
    if (want instanceof RegExp) {
      assert.match(answers[n].output, want);
      const { text, rejected } = b.heard.find((m) => m.params.rejected?.call === `c${n}`).params; // the person sees which name it is
      assert.deepEqual([answers[n].is_error, sent, text], [true, undefined, `mask held back ${tool}: ${rejected.output}`]);
      assert.equal(rejected.output, answers[n].output.replace("NAME_1", "\uFFFDystein \uFFFDdeg\uFFFDrd"));
    } else assert.equal(answers[n].output, want);
    if (real) assert.ok(Object.values(sent.args).includes(real), JSON.stringify(sent.args));
  }
  // The story of an earlier run is read in the same way.
  const story = [["shell", spoilt], ["file.read", spoilt], ["shell", right]].map(([tool, output], n) => ({ call: `s${n}`, tool, args: {}, state: "done", output, is_error: false }));
  await job({ goal: "x", run: "r2", story: [{ role: "model", text: "", wants: 3, own: null, calls: story }] });
  const again = inside().findLast((m) => m.method === "run").params.story[0].calls.map((c) => c.output);
  assert.deepEqual(again, ["Avtale med NAME_1.", "Avtale med NAME_1B.", "Avtale med NAME_1."]);
});

test("what the person watches is real as well, and what was streamed for nothing is forgotten", async (t) => {
  const live = (...parts) => parts.map((p) => ["live", p]);
  const plan = [[...live({ thinking: "Is it NA" }, { thinking: "ME_1?" }, { thinking: "" }, { text: "Hi NAM" }, { text: "E_1, key SECRET_1. EMAI" }, { retry: "broke at NAME_1" }, { text: "Hi NAME" }, { text: "_1" }), ["said", { text: "Hi NAME_1", wants: 0 }]]];
  const { b, job } = await between(t, KARI, { plan });
  await job({ goal: "Kari, password: 'hunter2hunter2'" });
  const heard = b.heard.filter((m) => m.method !== "note").map((m) => [m.method, m.params]);
  const of = (part, kind) => part.filter(([, p]) => p[kind]).map(([, p]) => p[kind]).join("");
  const at = heard.findIndex(([, p]) => p.retry);
  assert.deepEqual([of(heard.slice(0, at), "thinking"), of(heard.slice(0, at), "text")], ["Is it Kari?", "Hi Kari, key SECRET_1. "]);
  assert.equal(heard[at][1].retry, "broke at Kari");
  assert.deepEqual([of(heard.slice(at + 1, -1), "text"), heard.at(-1)], ["Hi Kari", ["said", { text: "Hi Kari", wants: 0 }]]);
  assert.ok(heard.some(([, p]) => p.thinking === "")); // still busy
});

test("a loop inside that is missing, broken, no loop, too old or too new", async (t) => {
  const l = lab(t, "mask").write({ "inner.mjs": INNER });
  const start = (...command) => plugin(t, ["node", PROGRAM, ...command], { cwd: l.dir });
  const hello = (b, config = {}) => b.ask("hello", { contract: "loop", version: "1.2", config: { plan: [], ...config } });
  const inner = ["--", "node", "inner.mjs"];
  await assert.rejects(hello(start()), /must go on with `--`/);
  await assert.rejects(hello(start("--", "no-such-program")), /could not be started: spawn no-such-program ENOENT/);
  await assert.rejects(hello(start("--", "node", "no-such-file.mjs")), /no-such-file[\s\S]*ended with exit code 1/);
  await assert.rejects(hello(start(...inner), { says: { contract: "tool", id: "x" } }), /is no loop but a tool \(x\)/);
  assert.equal((await hello(start(...inner), { says: { version: "1.0" } })).version, "1.0");
  assert.equal((await hello(start(...inner), { says: { version: "1.11" } })).version, "1.2");
  assert.deepEqual((await hello(start(...inner), { says: { needs: [{ contract: "tool", version: "1.0" }] } })).needs, [{ contract: "tool", version: "1.0" }]);
  for (const [plan, why] of [[[[["exit"]]], /out of coffee[\s\S]*ended with exit code 3/], [[[["print", "Hello, I am a loop\n"]]], /sent something that is no message: Hello, I am a loop/], [[[["print", "null\n"]]], /no message: null/]]) {
    const b = start(...inner);
    await hello(b, { plan });
    await assert.rejects(b.ask("run", { goal: "x", tools: [], run: "r" }), why);
  }
  const b = start(...inner);
  await hello(b, { mask: KARI, fails: "the provider does not know NAME_1" });
  await assert.rejects(b.ask("run", { goal: "Kari", tools: [], run: "r" }), /does not know Kari/);
  b.child.stdin.write("nonsense\n\n5\nnull\n[]\n");
  await assert.rejects(b.ask("dance"), /a loop does not have `dance`/);
  b.tell("cancel");
  assert.equal(await b.over, 1);
  assert.match(l.read("heard.jsonl"), /"method":"cancel"/);
});

test("bad settings: harewire does not start, and says why", async (t) => {
  const l = lab(t, "mask").write({ "inner.mjs": INNER, "a.txt": "Kari\n\n# not me\nX\n" });
  for (const [mine, why] of [
    [{ names: ["x"] }, /no setting `names`/], [{ words: "Kari" }, /`words` must be a list/], [{ words: [5] }, /`words` must be a list/], [{ words: ["K"] }, /"K" is too short/], [{ words: ["--"] }, /too short/],
    [{ words_file: "none.txt" }, /cannot read the names in none\.txt/], [{ words_file: 5 }, /`words_file` must be the path/], [{ words_file: "a.txt" }, /"X" is too short/],
    [{ patterns: { customer: "x" } }, /cannot be a kind/], [{ patterns: { TEXT: "x" } }, /cannot be a kind/], [{ patterns: { AB: "(" } }, /pattern for AB does not work/], [{ patterns: { AB: "x*" } }, /fits nothing at all/], [{ patterns: { AB: 5 } }, /must be a text/],
    [{ off: ["MAIL"] }, /no kind `MAIL` to switch off/], [{ keep: "x" }, /`keep` must be a list/],
  ]) {
    const b = plugin(t, ["node", PROGRAM, "--", "node", "inner.mjs"], { cwd: l.dir });
    await assert.rejects(b.ask("hello", { config: { mask: mine, plan: [] } }), why);
  }
  l.config(TOOLS, slot("loop", { use: "loop.mask", command: ["node", PROGRAM, "--", ...PI], config: { mask: { words: ["K"] }, provider: "faux", script: [] } }), ASK, STORE);
  const ran = await l.ask("say hello to me");
  assert.equal(ran.code, 2);
  assert.match(ran.err, /loop\.mask.*refused `hello`: "K" is too short/);
});

// ---- real runs ---------------------------------------------------------------------------------

const LETTER = "Hi Kari Nordmann,\nwe have kari.nordmann@example.com and 912 34 567.\nAPI_KEY=abc123def456\n";
const NAMES = { words: ["Kari Nordmann", "Kari"] };
const read = { calls: [["file_read", { path: "letter.txt" }]] };
const write = { calls: [["file_write", { path: "answer.txt", content: "Dear NAME_2 (EMAIL_1, PHONE_1), SECRET_1\n" }]] };
const FLAGS = ["--allow", "file.*", "--allow", "shell"];
/** The provider never got any of it, not even the name of the folder's owner. */
function nothingPrivate(p, from = 0) {
  const sent = p.seen.slice(from).map((s) => s.raw).join("\n");
  for (const text of ["Kari", "nordmann@", "912 34", "abc123def456", `Users\\\\${ME}`]) assert.equal(sent.includes(text), false, `${text} was sent`);
  assert.match(sent, /Users\\\\NAME_1/);
}
const project = (t) => lab(t, "mask").write({ "letter.txt": LETTER });
/** Everything a request had, as text, without the instructions. */
const talk = (seen) => seen.request.messages.filter((m) => m.role !== "system").map((m) => JSON.stringify(m));

test("a real run: the provider gets stand-ins, the files, the commands, the screen and the log the real text", async (t) => {
  const l = project(t);
  const p = await provider(t, [read, write, { calls: [["shell", { command: 'echo "NAME_2"> name.txt' }]] }, { text: "I wrote to NAME_2 with SECRET_1." }]);
  l.config(TOOLS, model(p.url), mask(NAMES), ASK, STORE, SNAPSHOT);
  const ran = await l.ask("answer Kari Nordmann for me", ...FLAGS);
  assert.equal(ran.code, 0, ran.err);
  assert.equal(p.seen.length, 4);
  nothingPrivate(p);
  assert.equal(l.read("answer.txt"), "Dear Kari Nordmann (kari.nordmann@example.com, 912 34 567), abc123def456\n");
  assert.match(l.read("name.txt"), /"Kari Nordmann"/);
  assert.equal(ran.out.trim(), "I wrote to Kari Nordmann with SECRET_1.");
  assert.match(ran.err, /mask: the model got stand-ins for 1 name, 1 mail address, 1 phone number, 1 key or password/);
  assert.equal(l.events().find((e) => e.kind === "tool.outcome").data.output, `${LETTER}[3 lines, 11 words]`);
  assert.equal(l.events().findLast((e) => e.kind === "said").data.text, "I wrote to Kari Nordmann with SECRET_1.");
  assert.equal((await l.harewire("undo", "last")).code, 0);
  assert.equal(l.read("answer.txt"), null);
});

test("a real run: `type`, Get-Content and a program that reads a file wrongly give no name away, and what is written is right", async (t) => {
  const text = "Avtale med Øystein Ødegård, Åse Østby og Bjørn Sæther.";
  const l = lab(t, "mask").write({ "ansi.txt": Buffer.from(`${text}\r\n`, "latin1"), "utf8.txt": `${text}\r\n`, "names.txt": "Øystein Ødegård\r\nÅse Østby\r\nBjørn Sæther\r\n" });
  const looks = ["type ansi.txt", 'powershell -NoProfile -Command "Get-Content utf8.txt"', 'powershell -NoProfile -Command "Get-Content ansi.txt"', `node -e "console.log(require('fs').readFileSync('ansi.txt', 'utf8'))"`];
  // The model writes down what it saw, word for word.
  const copy = ({ messages }) => messages.filter((m) => m.role === "tool").map((m, n) => ["file_write", { path: `${n}.txt`, content: /Avtale[^"\\\n]*\./.exec(JSON.stringify(m.content))[0] }]);
  const p = await provider(t, (request, n) => [{ calls: looks.map((command) => ["shell", { command }]) }, n === 1 && { calls: copy(request) }][n] || { text: "Done." });
  l.config(TOOLS, model(p.url), mask({ words_file: "names.txt" }), ASK, STORE);
  const ran = await l.ask("copy the agreement", ...FLAGS);
  assert.equal(ran.code, 0, ran.err);
  assert.doesNotMatch(p.seen.map((s) => s.raw).join("\n"), /ystein|deg.{1,6}rd|stby|Bj.{1,6}rn|ther\./);
  assert.deepEqual([l.read("0.txt"), l.read("1.txt"), l.read("2.txt")], [text, text, text]);
  assert.equal(l.read("3.txt"), null);
  assert.match(ran.err, /✗ file\.write 3\.txt +\uFFFDystein \uFFFDdeg\uFFFDrd lost letters on its way/);
});

test("a crash in the middle: the work goes on where it was, with the same stand-ins", async (t) => {
  const l = project(t);
  const wait = `node -e "require('fs').writeFileSync('sign','');setInterval(()=>require('fs').existsSync('go')&&process.exit(),20)"`;
  const p = await provider(t, [read, { calls: [["shell", { command: wait }]] }, write, { text: "Done, NAME_2." }]);
  l.config(TOOLS, model(p.url), mask(NAMES), ASK, STORE);
  const run = l.start(["answer Kari Nordmann for me", "--trust", ...FLAGS]);
  await until("the second call", () => l.read("sign") !== null);
  const all = await family(run.child.pid);
  process.kill(all.find((x) => x.line.includes("mask.mjs")).pid);
  l.write({ go: "" }); // harewire waits for the command before it sees that the loop is gone
  const { code, err } = await run.over;
  assert.equal(code, 1);
  assert.match(err, /plugin `loop\.mask` exited before the run was over/);
  assert.deepEqual(await remaining(all), []); // the loop inside went with it
  const again = await l.harewire("resume", "last");
  assert.equal(again.code, 0, again.err);
  assert.equal(again.out.trim(), "Done, Kari Nordmann.");
  assert.equal(l.read("answer.txt"), "Dear Kari Nordmann (kari.nordmann@example.com, 912 34 567), abc123def456\n");
  // The same words again, so a provider's cache still fits.
  assert.deepEqual(talk(p.seen[2]).slice(0, talk(p.seen[1]).length), talk(p.seen[1]));
  nothingPrivate(p);
});

test("cancelled while the model answers: over at once, and no program is left", async (t) => {
  const l = project(t);
  const p = await provider(t, [{ calls: [["shell", { command: "echo > sign" }]] }, { hang: true }]);
  const mark = slash(l.dir);
  l.config(TOOLS, model(p.url), slot("loop", { use: "loop.mask", command: [...COMMAND, mark, "--", ...PI, mark], config: { mask: NAMES } }), ASK, STORE);
  const { code, text, ms } = await l.interrupted("sign", "answer the letter", "--trust", ...FLAGS);
  assert.equal(code, 1, text);
  assert.match(text, /stopped/);
  assert.ok(ms < 3000, `it went on for ${ms} ms`);
  assert.deepEqual(await remaining(mark), []);
});

test("a check that fails: the model hears about it in stand-ins, in the same conversation", async (t) => {
  const l = project(t).write({ "check.mjs": `import fs from "node:fs"; if (!fs.existsSync("answer.txt")) { console.log("no answer to Kari Nordmann yet, call 912 34 567"); process.exit(1); }` });
  const p = await provider(t, [read, { text: "Done." }, write, { text: "Now it is there." }]);
  l.config(`checks = ["node check.mjs"]\n${TOOLS}`, model(p.url), mask(NAMES), ASK, STORE);
  const ran = await l.ask("answer the letter for me", ...FLAGS);
  assert.equal(ran.code, 0, ran.err);
  assert.match(talk(p.seen[2]).at(-1), /no answer to NAME_2 yet, call PHONE_1/);
  assert.deepEqual(talk(p.seen[2]).slice(0, talk(p.seen[1]).length), talk(p.seen[1]));
  nothingPrivate(p);
});

test("taken out in the middle of the work and put in again: the run goes on both times", async (t) => {
  const l = project(t);
  const stop = { status: 400, error: "not now" };
  const p = await provider(t, [read, stop, write, stop, { calls: [["file_read", { path: "answer.txt" }]] }, { text: "All good, EMAIL_1." }]);
  const plain = slot("loop", { use: "loop.pi", command: PI });
  l.config(TOOLS, model(p.url), mask(NAMES), ASK, STORE);
  assert.equal((await l.ask("answer the letter for me", ...FLAGS)).code, 1);
  l.config(TOOLS, model(p.url), plain, ASK, STORE);
  assert.equal((await l.harewire("resume", "last", "--trust")).code, 1);
  assert.match(p.seen[2].raw, /Kari Nordmann/); // without the plugin, everything is sent again
  assert.equal(l.read("answer.txt"), "Dear NAME_2 (EMAIL_1, PHONE_1), SECRET_1\n");
  l.config(TOOLS, model(p.url), mask(NAMES), ASK, STORE);
  const last = await l.harewire("resume", "last");
  assert.equal(last.code, 0, last.err);
  assert.equal(last.out.trim(), "All good, kari.nordmann@example.com.");
  nothingPrivate(p, 4);
});

test("a name put on the list in the middle of the work is hidden from then on", async (t) => {
  const l = lab(t, "mask").write({ "letter.txt": "To Fjordkraft\n", "names.txt": "" });
  const p = await provider(t, [read, { status: 400, error: "not now" }, { text: "Done, NAME_2." }]);
  l.config(TOOLS, model(p.url), mask({ words_file: "names.txt" }), ASK, STORE);
  assert.equal((await l.ask("answer the letter for me", ...FLAGS)).code, 1);
  assert.match(p.seen[1].raw, /Fjordkraft/);
  l.write({ "names.txt": "\uFEFF# firms\r\nFjordkraft\r\n" });
  const ran = await l.harewire("resume", "last");
  assert.equal(ran.code, 0, ran.err);
  assert.equal(ran.out.trim(), "Done, Fjordkraft.");
  assert.equal(p.seen[2].raw.includes("Fjordkraft"), false);
});

test("a file with the characters at which loop.pi would stop is no problem behind it", async (t) => {
  const l = lab(t, "mask").write({ "letter.txt": "one\u2028two\u2029Kari\n" });
  const p = await provider(t, [read, { text: "Read it." }]);
  l.config(TOOLS, model(p.url), mask(NAMES), ASK, STORE);
  const ran = await l.ask("read the letter for me", ...FLAGS);
  assert.deepEqual([ran.code, ran.out.trim()], [0, "Read it."], ran.err);
});

test("a name that only shows itself later has been sent by then, and the person is told once", async (t) => {
  const l = lab(t, "mask").write({ "letter.txt": "From: Ola Hansen <ola@x.no>\nAPI_KEY=abc123def456\n", "check.mjs": "process.exit(1)" });
  const p = await provider(t, [read, { text: "Done." }, { text: "Done." }, { text: "Done." }, { text: "Done." }]);
  l.config(`checks = ["node check.mjs"]\n${TOOLS}`, model(p.url), mask(), ASK, STORE);
  const { err } = await l.ask("answer Ola Hansen, not abc123def456", ...FLAGS);
  assert.ok(p.seen.length > 2);
  assert.equal(err.match(/this was sent before it was clear that it is private: Ola Hansen, a key or password\. Put such names on your list/g)?.length, 1, err);
  assert.equal(err.includes("abc123def456"), false);
  // Mask had said so before anything went out, and once: what a check says is not what the person said.
  const events = l.events(), early = events.filter((e) => /no list of names, so this goes out as it stands: Ola Hansen\./.test(e.data.text));
  assert.equal(early.length, 1, err);
  assert.ok(events.indexOf(early[0]) < events.findIndex((e) => e.kind === "step"), err);
});

test("a name in the request is known before anything is sent, if a file that the request names tells it", async (t) => {
  const l = lab(t, "mask").write({ "my letter.txt": "From: Ola Hansen <post@x.no>\n", "in/note.txt": "Eva Dahl, tlf. 912 34 567\n" });
  const p = await provider(t, [{ text: "Done, NAME_2 and NAME_3." }]); // NAME_1 is the Windows account in the path of the folder
  l.config(TOOLS, model(p.url), mask(), ASK, STORE);
  const { code, out, err } = await l.ask("answer Ola Hansen, who wrote my letter.txt, and Eva Dahl from in/note.txt. Not gone.txt, not .., not C:\\Windows.", ...FLAGS);
  assert.deepEqual([code, out.trim()], [0, "Done, Ola Hansen and Eva Dahl."], err);
  assert.doesNotMatch(p.seen[0].raw, /Ola|Hansen|Eva|Dahl/);
  assert.doesNotMatch(err, /no list|before it was clear/);
});

test("without a list the person hears what looks like a name before it is sent, not afterwards", async (t) => {
  // The words of a first request stand in `goal` alone, those of a later one in `message` too, and a resumed run has no new ones.
  const first = async (mine, goal, later) => {
    const { b, job } = await between(t, mine, { plan: [[["step", {}, true]]], end: "Done." }, () => ({}));
    await job({ goal, story: [{ role: "person", text: goal }], ...later });
    return b.heard.map((m) => m.params.text ?? m.method);
  };
  const resume = { saved: [], calls: [] };
  const [heard, again, resumed, single, listed] = await Promise.all([
    first({}, "Write to Ola Hansen and Eva Dahl"),
    first({}, "Write to Per Lie", { message: "And to Ola Hansen and Eva Dahl", resume }),
    first({}, "Write to Per Lie", { resume }),
    first({}, "Write a README for Harewire"),
    first(KARI, "Write to Ola Hansen"),
  ]);
  for (const [note, ...rest] of [heard, again]) {
    assert.match(note, /^mask: there is no list of names, so this goes out as it stands: Ola Hansen, Eva Dahl\. .* node mask\.mjs names letter\.txt --to names\.txt$/);
    assert.deepEqual(rest, ["step"]);
  }
  assert.deepEqual([resumed, single, listed], [["step"], ["step"], ["step", "mask: the model got stand-ins for 1 name"]]);
});

test("by hand: a list of the names in what you have", async (t) => {
  const l = lab(t, "mask").write({ "a.csv": "name,mail\nOla Hansen,ola.hansen@x.no\nOLA HANSEN,post@x.no\nEva Dahl,eva@x.no\n", "b.txt": "Per Lie <per@x.no>, C:\\Users\\olah\\x" });
  const { code, out } = await node([PROGRAM, "names", "a.csv", "b.txt"], { cwd: l.dir });
  // Until M3, Eva Dahl was missing here, and the test wanted it so.
  assert.deepEqual([code, out], [0, "Ola Hansen\nEva Dahl\nPer Lie\n"]);
  assert.equal((await node([PROGRAM, "names"], { cwd: l.dir })).code, 2);
});

test("by hand: what a model would get, and no key on the screen", async (t) => {
  const l = project(t).write({ "names.txt": "Kari Nordmann\n" });
  const { code, out } = await node([PROGRAM, "try", "letter.txt", "names.txt"], { cwd: l.dir });
  assert.equal(code, 0);
  assert.match(out, /^Hi NAME_1,\nwe have EMAIL_1 and PHONE_1\.\nAPI_KEY=SECRET_1\n/);
  assert.match(out, /1 name, 1 mail address, 1 phone number, 1 key or password[\s\S]*NAME_1 +Kari Nordmann\nEMAIL_1 +kari\.nordmann@example\.com/);
  assert.equal(out.includes("abc123def456"), false);
  assert.deepEqual([(await node([PROGRAM, "try"], { cwd: l.dir })).code, (await node([PROGRAM, "try", "none.txt"], { cwd: l.dir })).code], [2, 2]);
});
play();
