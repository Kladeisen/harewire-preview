// node --test --test-timeout=60000 plugins/mask/
//
// Keys and passwords only: what a key looks like in each usual place, and how many made-up ones stay hidden.

import assert from "node:assert/strict";
import { test } from "node:test";
import { Vault } from "./vault.mjs";

function there(cases) {
  for (const [text, want] of cases) {
    const vault = new Vault();
    assert.equal(vault.mask(text), want, JSON.stringify(text));
    assert.equal(vault.unmask(want), text);
  }
}

test("keys and passwords", () => {
  const line = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7VJTUt9Us8cKj";
  there([
    [`server.key:3: ${line}`, "server.key:3: SECRET_1"], [`"${line}\\n${line.slice(1)}xy"`, `"SECRET_1\\n${line.slice(1)}xy"`],
    ["https://x.no/a?api_key=abc123def456&b=1", "https://x.no/a?api_key=SECRET_1&b=1"], ["https://x.no/a?b=1&access_token=abc123def456#x", "https://x.no/a?b=1&access_token=SECRET_1#x"], ["?sig=Ab3%2Fxyz123456789", "?sig=SECRET_1"], ["//registry.npmjs.org/:_authToken=0f3b2c4d-aaaa-bbbb", "//registry.npmjs.org/:_authToken=SECRET_1"],
    ["my password is hunter2.", "my password is SECRET_1."], ["Passordet er hemmelig123!", "Passordet er SECRET_1!"], ["The sampler password is now Heron-GC-4471.", "The sampler password is now SECRET_1."], ["Passord til mappa: Vårsang-2026", "Passord til mappa: SECRET_1"], ["the password to server01 has been changed to blue42moon", "the password to server01 has been changed to SECRET_1"], ["password: hunter2, user: bob", "password: SECRET_1, user: bob"], ['curl -H "X-Api-Key: abc123def456"', 'curl -H "X-Api-Key: SECRET_1"'], ["curl -u bob:hunter2 https://x", "curl -u bob:SECRET_1 https://x"],
    ["$env:API_TOKEN = 'abc123def'", "$env:API_TOKEN = 'SECRET_1'"], ["client_secret: abcd-1234-efgh", "client_secret: SECRET_1"], ["PGPASSWORD=hunter2 psql", "PGPASSWORD=SECRET_1 psql"],
    ["-----BEGIN RSA PRIVATE KEY-----\nMIIabc\n-----END RSA PRIVATE KEY-----", "SECRET_1"], ['"-----BEGIN PRIVATE KEY-----\\nMIIabc\\n-----END PRIVATE KEY-----\\n"', '"SECRET_1\\n"'], ["-----BEGIN PRIVATE KEY-----\nMIIabc", "SECRET_1"],
    ["sk-proj-abcdefghij1234567890", "SECRET_1"], ["ghp_abcdefghijklmnopqrstuvwxyz0123456789", "SECRET_1"], ["AKIAIOSFODNN7EXAMPLE", "SECRET_1"], ["xoxb-123456789012-abcdef", "SECRET_1"], ["eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.abc-_def", "SECRET_1"],
    ["Authorization: Bearer abc.def-123456", "Authorization: Bearer SECRET_1"], ["Authorization: Basic dXNlcjpwYXNz1234", "Authorization: Basic SECRET_1"], ["postgres://bob:hunter2@db:5432/x", "postgres://bob:SECRET_1@db:5432/x"], ["redis://:pw12345@h", "redis://:SECRET_1@h"],
    ["DB_PASSWORD=hunter2", "DB_PASSWORD=SECRET_1"], ['DB_PASSWORD="hunter2"', 'DB_PASSWORD="SECRET_1"'], ["DB_PASSWORD=root", "DB_PASSWORD=SECRET_1"], ["MYSQL_PWD=hunter2", "MYSQL_PWD=SECRET_1"], ["API_KEY=abc123def # mine", "API_KEY=SECRET_1 # mine"], ["MY_KEY_2=abc123def", "MY_KEY_2=SECRET_1"],
    ["POSTGRES_PASSWORD: example1", "POSTGRES_PASSWORD: SECRET_1"], ["  - password: hunter2", "  - password: SECRET_1"], ["db.password = hunter2", "db.password = SECRET_1"], ["spring.datasource.password=hunter2\r\nx=1", "spring.datasource.password=SECRET_1\r\nx=1"],
    ["aws_secret_access_key = wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", "aws_secret_access_key = SECRET_1"], ['{"password":"hunter2"}', '{"password":"SECRET_1"}'], ["{ apiKey: 'abc123def456' }", "{ apiKey: 'SECRET_1' }"], ["const secret = `abcd-efgh`;", "const secret = `SECRET_1`;"],
    ['"Server=x;User Id=sa;Password=hunter2;"', '"Server=x;User Id=sa;Password=SECRET_1;"'], ["login --password hunter2 now", "login --password SECRET_1 now"], ["--token=abcd1234", "--token=SECRET_1"], ["A=1\\nAPI_KEY=abc123def\\nB=2", "A=1\\nAPI_KEY=SECRET_1\\nB=2"], ["foo(API_KEY=abc123def, b)", "foo(API_KEY=SECRET_1, b)"],
    ['passord: "hemmelig"', 'passord: "SECRET_1"'], ["SECRET_KEY='django-insecure-x9$k'", "SECRET_KEY='SECRET_1'"], ["a: 1\npassword: correct-horse-battery\n", "a: 1\npassword: SECRET_1\n"],
    // A quote in it, a bracket at its end, something behind it, and one that is very long.
    ['{"password": "ab\\"cd12"}', '{"password": "SECRET_1"}'], ["DB_PASSWORD=ab1c)", "DB_PASSWORD=SECRET_1"], ["<b>password: hunter2</b>", "<b>password: SECRET_1</b>"], ["f(password=hunter2,user=bob)", "f(password=SECRET_1,user=bob)"], [`client-key-data: ${"Ab3+/x".repeat(90)}==`, "client-key-data: SECRET_1"],
    ["my password is password is hunter22", "my password is password is SECRET_1"],
    ["https://hooks.slack.com/services/T0AB/B0CD/abcdefGHIJ1234567890", "https://hooks.slack.com/services/SECRET_1"], ["-H 'cookie: theme=dark; session=abc'", "-H 'cookie: SECRET_1'"],
    ["the letters NAME_1, EMAIL_12B and NAME\\_1", "the letters TEXT_1, TEXT_2 and TEXT_1B"],
    // In letters drawn by lot there are pieces of words too, and in a password brackets, a <, an & or a =.
    ['{"apiKey":"eRjhIDuEfxMebnELOm"}', '{"apiKey":"SECRET_1"}'], ["API_KEY=SmqImLnStblIeCtP", "API_KEY=SECRET_1"], ["X-API-Key: 4hRlIZUneB7_-o", "X-API-Key: SECRET_1"], ['"password": "E3Z05UL_MUDP"', '"password": "SECRET_1"'], ['api_key: "X7uCmzpZVcifUN"', 'api_key: "SECRET_1"'],
    ["x --api-key fk&nb=5qYS4cs y", "x --api-key SECRET_1 y"], ['curl -H "X-Api-Key: fk&&nb=5qYS4cs!j" x', 'curl -H "X-Api-Key: SECRET_1" x'], ["AccountName=x;AccountKey=ZhLq!k*QNK&6dj=;EndpointSuffix=y", "AccountName=x;AccountKey=SECRET_1;EndpointSuffix=y"],
    ['{"apiKey":"blue(moon)120"}', '{"apiKey":"SECRET_1"}'], ["<ApiKey>l(3)e6M|=9pG</ApiKey>", "<ApiKey>SECRET_1</ApiKey>"], ["secret_key_base: </uMo3-j5xbnv&[}[TSGx", "secret_key_base: SECRET_1"], ["api_key = '6KqL0xm!(*fd_Ub<Kr'", "api_key = 'SECRET_1'"], ["TOKEN=/r!%8kC/J@R@4fAiNs", "TOKEN=SECRET_1"],
    // As people think them up.
    ['{"apiKey":"Vinter_837"}', '{"apiKey":"SECRET_1"}'], ["--token Purple51- now", "--token SECRET_1 now"], ["Hi,\nPassord: fotball\nKari", "Hi,\nPassord: SECRET_1\nKari"], ["The password is 123456.", "The password is SECRET_1."],
    // Known from one place, it is hidden in all others, before and after.
    ["use abc123def456, that is API_KEY=abc123def456", "use SECRET_1, that is API_KEY=SECRET_1"],
  ]);
});

test("what stands behind such a name in real code, and is no key", () => {
  for (const text of [
    // empty places, and templates
    'PASSWORD=******** password: "xxxxxxxx"', "const auth = `${username}:${password}`;", "const TOKEN_URL = `${AUTH_HOST}/oidc/v2/token/`;", "password: string | undefined;\npassword = user\n", "PASSWORD=os.environ['PASSWORD']", 'API_KEY="$OTHER_KEY_2"',
    'token = "$(cat key.txt)" secret="$(<key)"', 'f"{user}:{password}" secret: {password}', "password: SecretStr\nsecret: yes\n", "<p>password: <b>required</b></p>",
    // names of other things
    "currentApiKey = nextApiKey;", "this.token = readUInt32LE;", "token = document.getElementById", "auth: X509WorkloadIdentityAuth,", 'apiKey: "aes-256-gcm-siv"', 'authToken: "x509-cert-chain"', "API_KEY=K8S_TOKEN_V2",
    "clientSecret = opts.get('client_secret');", '["password", "email"]', 'type="password" id="p1"', '<label for="password">Kennwort eingeben</label><label for="secret">Geheimnis</label>', "token: CachedX509Token): string {", "auth: OAuth2Client;", "token: Http2Stream;", "const token = followSymlinks;", 'const f = (token) => "abc123";',
    '"sort_key": "a1b2c3d4e5"', 'bypass: "abc123"', "tokenHash('sha256'), secretHash('ed25519')", "GOOGLE_API_KEY_HEADER = 'x-goog-api-key'", 'apiKey: "projects/shop2/config"', "https://docs.aws.amazon.com/AWSJavaScriptSDK/v3/latest/client/sts/command/AssumeRoleCommand/",
    // numbers
    "TOKEN_ACCESS_MASK = 131072;", "CREDENTIAL_TIMEOUT = 60_000;", 'const TOKEN_DATE = "2026-12-23";',
    // programs
    "const clientSecret = this.#clientAuthentication.clientSecret || '';", "token: windows_sys::core::HRESULT2;", "password = user?.password2;", "token: this->value2;", "lt_token: Token![<](span1),", "brace_token: braced!(content1 in input),", "const SAFE_TOKEN = /^[A-Za-z0-9._~+/-]+=*$/u;",
    "token = sha1(a, b)", "token = md5(x + y)", "secret = hmac256(key1, value)", "password: Option<Vec<u8>>,", "password: [u8; 32],", "secret = parts[2].slice(1, 9);", "token = a1.b2(c3).d4;", '"token": "foo(bar1)"',
  ]) assert.equal(new Vault().mask(text), text);
});

/** The same numbers on every run. */
function dice(seed) {
  return (n) => (seed = (seed * 48271) % 2147483647) % n;
}
const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz", DIGITS = "0123456789";

/** What keys are made of. `roll(n)` gives a number below n. */
function maker(roll) {
  const pick = (from, n) => Array.from({ length: n }, () => from[roll(from.length)]).join("");
  const word = () => "fotball sommer vinter kaffe hemmelig solskinn bamse skole hytte sykkel dragon monkey football sunshine princess coffee letmein welcome shadow master flower tiger purple orange banana cheese kari ingrid emily oliver".split(" ")[roll(30)];
  const big = () => word().replace(/^./, (c) => c.toUpperCase()), two = () => pick(DIGITS, 2), year = () => 1950 + roll(77);
  return {
    signs: () => pick(`${LETTERS}${DIGITS}!#$%&()*+,-./:;<=>?@[]^_{|}~`, 12 + roll(13)),
    usual: () => pick(`${LETTERS}${DIGITS}!@#$%&*-_+=?`, 10 + roll(7)),
    plain: () => pick(LETTERS + DIGITS, 20 + roll(21)),
    hex: () => pick("0123456789abcdef", [32, 40, 64][roll(3)]),
    base64: () => Buffer.from(pick(LETTERS, 18 + roll(30))).toString("base64"),
    letters: () => pick(LETTERS, 16 + roll(9)),
    byHand: () => ["Sommer", "hunter", "Vinter_", "Tr0ub4dor&", "letmein", "Fotball", "Kaffe-", "blue(moon)", "Pa$$word"][roll(9)] + (1 + roll(2050)) + ["", "!", "", "?", "#"][roll(5)],
    wordAndNumber: () => [`${word()}${two()}`, `${big()}${year()}`, `${big()}${two()}${"!?#$%&*.@+-"[roll(11)]}`, `${big()}${big()}${roll(10)}`, `${word()}_${year()}!`, `${word().toUpperCase()}${year()}`, word().replace(/[aeio]/g, (c) => ({ a: 4, e: 3, i: 1, o: 0 })[c])][roll(7)],
    onlyWords: () => [word(), big(), `${word()}-${word()}`, `${word()}_${word()}`, `${big()}${big()}`, `${word()}-${word()}-${word()}-${word()}`, pick(DIGITS, 6)][roll(7)],
  };
}

/** Usual places. The key goes where the § is. The second one is how it is written there. */
const inUrl = encodeURIComponent, inXml = (s) => s.replaceAll("&", "&amp;").replaceAll("<", "&lt;"), noSemicolon = (s) => s.replaceAll(";", "");
const PLACES = [
  // settings
  ["DB_PASSWORD=§"], ["X=1\nexport API_KEY=§\nY=2"], ['SECRET_KEY="§"\n'], ["STRIPE_SECRET='§'\n"], ["JWT_SECRET=§ # for the shop"], ["set GITHUB_TOKEN=§\r\n"], ['$env:API_KEY = "§"'], ["SMTP_PASS=§"], ["ENCRYPTION_KEY=§"],
  ['{"password": "§"}'], ['{"apiKey":"§"}'], ['{ "client_secret": "§" }'], ['"auth_token": "§",'], ['{"auths":{"x":{"auth":"§"}}}'], ['{"key": "password", "value": "§"}'],
  ["db:\n  password: §\n"], ['  api_key: "§"\n'], ["- token: '§'"], ["secret_key_base: §"], ["    client-key-data: §\n"], ["passord: §"], ["- name: DB_PASSWORD\n  value: §\n"],
  ['password = "§"'], ["aws_secret_access_key = §"], ["password=§"], ["//registry.npmjs.org/:_authToken=§"], ["spring.datasource.password=§"], ["db.password = §\n"], ["pwd = §"], ["machine x login y password §"],
  ["<password>§</password>", inXml], ['<add key="ApiKey" value="§" />', inXml], ['<entry key="password">§</entry>', inXml], ['<user name="x" password="§"/>', inXml], ["<ApiKey>§</ApiKey>", inXml],
  // addresses
  ["postgres://app:§@db.example.com/shop", inUrl], ["redis://:§@host:6379", inUrl], ["https://x.example.com/a?api_key=§&b=1", inUrl], ["https://x.example.com/a?access_token=§", inUrl], ["https://x.blob.core.windows.net/a?sv=1&sig=§", inUrl],
  ["Server=x;User Id=sa;Password=§;Encrypt=true", noSemicolon], ['"Host=x;Username=y;Password=§"', noSemicolon], ["AccountName=x;AccountKey=§;EndpointSuffix=y", noSemicolon], ["Endpoint=sb://x/;SharedAccessKeyName=y;SharedAccessKey=§", noSemicolon],
  // programs
  ['const password = "§";'], ["api_key = '§'"], ['String apiKey = "§";'], ["$password = '§';"], ["define('DB_PASSWORD', '§');"], [':secret_key => "§"'], ['password := "§"'], ['var token string = "§"'], ['os.environ["API_KEY"] = "§"'], ['client.setPassword("§")'],
  ['{ auth: { user: "x", pass: "§" } }'], ['login("x", password="§")'], ["SECRET_KEY = '§'"], ["'PASSWORD': '§',"], ["const API_TOKEN: string = `§`"], ['const password = process.env.PASSWORD || "§";'], ['secret = Buffer.from("§")'],
  // a command line and a request
  ["mysql -u root -p§ shop"], ["curl -u admin:§ https://x.example.com"], ["x login --password=§ y"], ["x login --password §"], ['x --token "§" y'], ['curl -H "X-Api-Key: §" x'], ["PGPASSWORD=§ psql shop"], ["docker login -u x -p §"], ["x --api-key § y"],
  ["X-API-Key: §"], ["Cookie: session=§; a=b", noSemicolon], ["Authorization: Bearer §\r\n", undefined, "bearer"], ["Authorization: Basic §", undefined, "bearer"], ['curl -H "Authorization: Bearer §" x', undefined, "bearer"],
  // a letter, and a text in a text
  ["The password is §"], ["Passordet er §."], ["the new password for the wifi is now §"], ["Passord til mappa: §"], ["Hi,\nuser: kari\npassword: §\n\nKari"], ["Passord: §"], ["the new password (§) works"], ['{\\"password\\": \\"§\\"}'], ['"a=1\\nPASSWORD=§\\nb=2"'], ['"  password: §\\n"'],
];

test("made-up keys in all the usual places stay hidden", (t) => {
  const make = maker(dice(11));
  const [hidden, tried] = [{}, {}];
  const missed = [];
  for (const [place, write = (s) => s, bearer] of PLACES) {
    for (const kind of bearer ? ["plain", "hex", "base64"] : Object.keys(make)) {
      let ok = 0;
      for (let n = 0; n < 200; n++) {
        const key = write(make[kind]());
        const masked = new Vault().mask(place.replace("§", () => key));
        // Not even five letters of it in a row may be left.
        const left = Array.from({ length: Math.max(1, key.length - 4) }, (_, at) => key.slice(at, at + 5)).some((piece) => masked.includes(piece));
        if (/SECRET_\d/.test(masked) && !left) ok++;
        else missed.push([place, key]);
      }
      hidden[kind] = (hidden[kind] ?? 0) + ok;
      tried[kind] = (tried[kind] ?? 0) + 200;
      assert.ok(ok >= ({ onlyWords: 0, wordAndNumber: 160 }[kind] ?? 184), `only ${ok} of 200 (${kind}) in ${JSON.stringify(place)}, not ${JSON.stringify(missed.slice(-3).map(([, key]) => key))}`);
    }
  }
  // Not in per cent: 99.98 % would be printed as 100, and be wrong.
  const gone = Object.fromEntries(Object.keys(hidden).map((kind) => [kind, tried[kind] - hidden[kind]]));
  t.diagnostic(`not hidden: ${Object.keys(tried).map((kind) => `${kind} ${gone[kind]} of ${tried[kind]}`).join(", ")}`);
  for (const [kind, most] of Object.entries({ plain: 0, hex: 0, base64: 0, letters: 12, usual: 12, byHand: 12, signs: 60, wordAndNumber: 40, onlyWords: 7200 })) assert.ok(gone[kind] <= most, `${kind}: ${gone[kind]}`);
});
