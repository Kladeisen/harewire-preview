// node --test --test-timeout=60000 plugins/mask/
//
// Names only: the ordinary ways in which one stands in a text, and how many are missed, or too many, in made-up letters and lists.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { lab, node } from "../test-lab/lab.mjs";
import { settings, Vault } from "./vault.mjs";

/** ⟦…⟧ is a name. All of them are hidden, and nothing else but the addresses and numbers. */
function marked(texts) {
  for (const text of texts) {
    const vault = new Vault(), plain = text.replace(/[⟦⟧]/g, ""), names = [...text.matchAll(/⟦([^⟧]*)⟧/g)].map((m) => m[1]);
    const masked = vault.mask(plain);
    assert.equal(vault.unmask(masked), plain);
    assert.deepEqual([...new Set(vault.found.filter(([label]) => label.startsWith("NAME")).map(([, name]) => name))].sort(), [...new Set(names)].sort(), JSON.stringify(plain));
    for (const name of names) assert.ok(!masked.includes(name), masked);
  }
}

test("M3 relatives: beside an address in a mail", () => {
  marked([
    "⟦Bjørn Dahl⟧ <bjorn@example.test>", '"⟦Bjørn Dahl⟧" <bjorn@example.test>', "'⟦Bjørn Dahl⟧' <bjorn@example.test>", "From: ⟦Bjørn⟧ <bjorn@example.test>", "Fra: ⟦Dahl, Bjørn⟧ <bjorn@example.test>", 'To: "⟦Dahl, Bjørn⟧" <bjorn@example.test>; "⟦Winter, Ella⟧" <ew@example.test>',
    "To: ⟦Bjørn Dahl⟧ <bjorn@example.test>, ⟦Ella Winter⟧ <ew@example.test>, post@example.test", "Til: ⟦bjørn dahl⟧ <bjorn@example.test>", "⟦Ludvig van der Berg⟧ <lvdb@example.test>", "⟦Maria de la Cruz⟧ <mcruz@example.test>", "Cc: Dr. ⟦Ella M. Winter⟧ <ella@example.test>", "To: ⟦Smith, John⟧ (Sales) <john.smith@example.test>",
    "⟦Bjørn Dahl⟧ [mailto:bjorn@example.test]", "⟦Bjørn Dahl⟧ (bjorn@example.test)", "bjorn@example.test (⟦Bjørn Dahl⟧)", "Den tir. 1. des. 2026 kl. 10:12 skrev ⟦Kari Moe⟧ <fotballmor82@example.test>:", "On Tue, Dec 1, 2026 at 10:12 AM ⟦Ella Winter⟧ <sunny77@example.test> wrote:", "Author: ⟦Bjørn Dahl⟧ <bjorn@example.test>",
    "Co-Authored-By: ⟦Bjørn⟧ <bjorn@example.test>", "Copyright (c) 2026 ⟦Kari Moe⟧ <fotballmor82@example.test>", "⟦KARI-ANNE MOE⟧ <kam@example.test>", "⟦王小明⟧ <wang@example.test>", "⟦Kari Moe⟧ (Fjellheim AS) <kari@example.test>", "⟦Bjørn Dahl⟧ &lt;bjorn@example.test&gt;", "From: ⟦Bjørn Dahl⟧\\n<bjorn@example.test>", "Innkalt av ⟦Kari Moe⟧ (fotballmor82@example.test)",
    "From: ⟦Bjørn Dahl⟧ <bjorn@example.test>\nSent: Tuesday, December 1, 2026 10:12\nTo: ⟦Ella Winter⟧; ⟦Per Lie⟧\nCc: ⟦Kari Moe⟧\nSubject: Tea on Friday", "Til stede: ⟦Bjørn Dahl⟧ (bjorn@example.test), ⟦Ella Winter⟧, ⟦Per Lie⟧\nForfall: ingen", "Deltakere: ⟦Kari Moe⟧, ⟦Ola Lie⟧. Avbud til post@example.test",
    "ORGANIZER;CN=\"⟦Bjørn Dahl⟧\":mailto:leder@example.test\nATTENDEE;CN=⟦Ella Winter⟧;RSVP=TRUE:mailto:ew@example.test", "ATTENDEE;ROLE=REQ-PARTICIPANT;CN=⟦Adaeze Obi⟧:mailto:a.obi@example.test\nATTENDEE;ROLE=NON-PARTICIPANT;CN=School Office:mailto:office@example.test",
    "Til: ⟦Birkeland, Hege⟧ <hegbir@example.test>;\n ⟦El Amrani, Fatima Zahra⟧ <fatela@example.test>", "commit 6e8de60\nAuthor: ⟦Bjørn Dahl⟧ <bjorn@example.test>\nDate:   Tue Dec 1 10:12:00 2026\n\n    Fix the door\n\n    Reviewed-by: ⟦Ella Winter⟧ <ew@example.test>",
  ]);
});

test("M3 relatives: beside an address in a table or a field", () => {
  marked([
    "name,email\n⟦Bjørn Dahl⟧,bjorn@example.test", "⟦Bjørn Dahl⟧;bjorn@example.test", "⟦Bjørn Dahl⟧\tbjorn@example.test", '"⟦Bjørn Dahl⟧","bjorn@example.test"', '"⟦Dahl, Bjørn⟧",bjorn@example.test', "⟦Dahl, Bjørn⟧;bjorn@example.test", "| ⟦Bjørn Dahl⟧ | bjorn@example.test |", "bjorn@example.test,⟦Bjørn Dahl⟧", "12;⟦Bjørn Dahl⟧;Storgata 1;0155 Oslo;bjorn@example.test",
    "Fornavn;Etternavn;E-post\n⟦Bjørn⟧;⟦Dahl⟧;bjorn@example.test", "First,Last,Email\n⟦Ella⟧,⟦Winter⟧,sunny77@example.test", "Etternavn;Fornavn;Klasse;E-post\n⟦Dahl⟧;⟦Bjørn⟧;4B;bd@example.test", "⟦Bjørn⟧,⟦Dahl⟧,bjorn@example.test", "kunder.csv:12: ⟦Bjørn⟧,⟦Dahl⟧,bjorn@example.test", "navn,epost\n⟦bjørn dahl⟧,bjorn@example.test", "NAVN;E-POST\n⟦BJØRN DAHL⟧;BJORN@EXAMPLE.TEST",
    "navn;by;e-post\n⟦Kari Moe⟧;Mo i Rana;fotballmor82@example.test", "medlem;kontingent;e-post\n⟦Per Lie⟧;400;familien.lie@example.test", "id,name,mail\n1,⟦Nguyen Van An⟧,an.n@example.test\n2,⟦Li Na⟧,lina88@example.test", "⟦Bjørn⟧ og ⟦Ella Dahl⟧;dahl@example.test", "⟦Bjørn Dahl⟧    Kasserer    bjorn@example.test", "PasNr\tPasient\tE-post\n7\t⟦de la Cruz, Marisol⟧\tx7@example.test",
    "Nr;Navn;Adresse;Postnr;Sted;Mobil;E-post\n1;⟦Bjørn Dahl⟧;Storgata 1;0155;Oslo;912 34 567;bjorn@example.test\n2;⟦Kari Moe⟧;Elveveien 3;2007;Kjeller;;\n3;⟦Per Lie⟧;Lia 4;1470;Lørenskog;934 11 222;pelle@example.test", "Barn;Foresatt;Mobil;E-post foresatt\n⟦Emma⟧;⟦Kari Moe⟧;912 34 567;kari.moe@example.test\n⟦Noah⟧;⟦Ola Lie⟧;934 11 222;olal@example.test",
    "Firma;Kontakt;E-post\nNordlys Regnskap;⟦Kari Moe⟧;kari@example.test\nFjellheim AS;⟦Ola Lie⟧;ola@example.test", "bjorn@example.test\t⟦Bjørn⟧\t⟦Dahl⟧\t4B\nella.winter@example.test\t⟦Ella⟧\t⟦Winter⟧\t4A\nx77@example.test\t⟦Per⟧\t⟦Lie⟧\t4B", "('⟦Bjørn⟧', '⟦Dahl⟧', 'bjorn@example.test'),\n('⟦Ella⟧', '⟦Winter⟧', 'ella.winter@example.test');", "INSERT INTO kunde VALUES (7, N'⟦Bjørn Dahl⟧', N'bjorn@example.test');",
    "<tr><td>⟦Bjørn Dahl⟧</td><td>bjorn@example.test</td></tr>", "<tr>\n  <td>⟦Kari Moe⟧</td>\n  <td>fotballmor82@example.test</td>\n</tr>", '<person fornavn="⟦Bjørn⟧" etternavn="⟦Dahl⟧" epost="bd82@example.test"/>', "| Navn | ⟦Bjørn Dahl⟧ |\n| E-post | bjorn@example.test |", "FN:⟦Bjørn Dahl⟧\nEMAIL:bjorn@example.test", "dn: uid=x7\ncn: ⟦Kari Moe⟧\nmail: fotballmor82@example.test",
    '{"firstName":"⟦Bjørn⟧","lastName":"⟦Dahl⟧","email":"bjorn@example.test"}', '{\n  "email": "bjorn@example.test",\n  "name": "⟦Bjørn Dahl⟧"\n}', '{"customer":{"name":"⟦Kari Moe⟧","contact":{"mail":"fotballmor82@example.test","phone":"91234567"}},"shop":"Oslo City"}', "- name: ⟦Bjørn Dahl⟧\n  email: bjorn@example.test\n- name: ⟦Ella Winter⟧\n  email: ella@example.test",
    "[user]\n\tname = ⟦Bjørn Dahl⟧\n\temail = bjorn@example.test", 'authors = [{ name = "⟦Bjørn Dahl⟧", email = "bjorn@example.test" }]', "Name: ⟦Ella Winter⟧\nAddress: 1 High Street\nEmail: ew@example.test",
    // each line a record with its own labels
    '[\n  {"nr": 12, "fornavn": "⟦Berit⟧", "etternavn": "⟦Hauge⟧", "epost": "strikkefar@example.test", "sted": "Molde"},\n  {"nr": 18, "fornavn": "⟦Jon-Olav⟧", "etternavn": "⟦Ramsdal⟧", "epost": "jo77@example.test", "sted": "Halden"},\n  {"nr": 23, "firma": "Garnhuset Voss SA", "kontakt": "⟦Gry Lien⟧", "epost": "innkjop@example.test", "sted": "Voss"}\n]',
    '{"id":1,"name":"⟦Kari Moe⟧","email":"x7@example.test","city":"Oslo"}\n{"id":2,"name":"⟦Ola Lie⟧","email":"y8@example.test","city":"Bergen"}', 'user="⟦Kari Moe⟧", mail=x7@example.test, plan=basic\nuser="⟦Ola Lie⟧", mail=y8@example.test, plan=pro',
    "Navn: ⟦Kari Moe⟧; E-post: x7@example.test; Mobil: 912 34 567\nNavn: ⟦Ola Lie⟧; E-post: y8@example.test; Mobil: 934 11 222", "⟦Kari Moe⟧,mailto:x7@example.test,Oslo\n⟦Ola Lie⟧,mailto:y8@example.test,Bergen",
    "Kasserar: ⟦Signe-Lise Kjos⟧   slkjos@example.test   (mobil 912 34 567)\nSkrivar: ⟦Torbjørn Ulvestad⟧ («⟦Tobben⟧») tobben52@example.test\nStyremedlem: ⟦Ragnhild Vik⟧ - post@vik.example", "| Funksjon | Navn | E-post |\n|---|---|---|\n| Regi | ⟦Vilde Kaasa⟧ | vk@example.test |\n| Lys | ⟦Leif Tveit⟧ | leift@example.test |\n| Billetter | (felles) | billett@example.test |",
    '"Elverum Sameie v/ ⟦Nils Petter Aune⟧","Parkvegen 2","styret@example.test"\n"⟦Farid Rahimi⟧","Skogbrynet 5B","f.rahimi@example.test"',
  ]);
});

test("M3 relatives: beside an address in a sentence, a link or a signature, and beside another number of a person", () => {
  marked([
    "⟦Bjørn Dahl⟧, bjorn@example.test", "⟦Bjørn Dahl⟧ – bjorn@example.test", "- ⟦Bjørn Dahl⟧ (kasserer): bjorn@example.test", "* bjorn@example.test ⟦Bjørn Dahl⟧", "⟦Bjørn⟧: bjorn@example.test", '<a href="mailto:bjorn@example.test">⟦Bjørn Dahl⟧</a>', "[⟦Kari Moe⟧](mailto:fotballmor82@example.test)", "**⟦Bjørn Dahl⟧**, styreleder, `bjorn@example.test`", "⟦Bjørn Dahl⟧ / ⟦Ella Winter⟧: bjorn@example.test / ella@example.test",
    "⟦Kari Moe⟧ (⟦Emma⟧), 4B – kari@example.test", "Kontakt ⟦Bjørn Dahl⟧ på bjorn@example.test.", "Spørsmål? Ring ⟦Bjørn⟧ eller send en e-post til bjorn@example.test", "Send the form to ⟦Ella Winter⟧, ew@example.test, by Friday.", "⟦Bjørn Dahl⟧\nbjorn@example.test\n⟦Ella Winter⟧\nella@example.test\n⟦Per Lie⟧\npl@example.test", "Kind regards,\n\n⟦Ella Winter⟧\nHead of Sales\nella@example.test | www.example.test",
    "Med vennlig hilsen\n⟦Kari Moe⟧\nDaglig leder\nFjellheim AS\npost@example.test", "⟦Kari Moe⟧\nStorgata 1\n0155 Oslo\nTlf. 912 34 567\nE-post: fotballmor82@example.test",
    "Navn;Mobil\n⟦Kari Moe⟧;912 34 567\n⟦Ola Lie⟧;934 11 222", "⟦Kari Moe⟧ 912 34 567", "⟦Kari Moe⟧, tlf. 912 34 567", "- ⟦Ella Winter⟧ – (541) 555-0142", "⟦Kari Moe⟧\nTlf. 912 34 567",
    "⟦Ray Thistle⟧ – no email. Landline 01632 960233", "Deceased: ⟦Kenneth Arthur Doyle⟧, 84, died 2 December.\nNext of kin: daughter ⟦Siân Doyle⟧, 07700 900314, sian.doyle@example.test; son ⟦Patrick⟧",
    "Navn;Fødselsnummer;Konto\n⟦Kari Moe⟧;010107 50160;8601.11.17947\n⟦Ola Lie⟧;010107 50160;8601.11.17947", "Fødselsnummer ⟦Oliver Moen⟧: 010107 50160", "Kontonummer: 8601.11.17947 (⟦Kari Moe⟧)",
    "⟦Louise Harper⟧, Funeral Arranger – louise@example.test\n⟦Adaeze Obi⟧, Funeral Arranger – a.obi@example.test", "⟦Rosalind Penn⟧, civil celebrant – rosalindpenn@example.test",
  ]);
});

test("M3 relatives: without an address, behind a greeting, a title, a word of the family or the time in a chat", () => {
  marked([
    "Hei ⟦Ella⟧!\nTakk for sist.\nHilsen ⟦Bjørn⟧\n", "Hi ⟦Ella⟧,\n\nthe room is booked.\n\nBest,\n⟦Tom⟧\n", "Dear Mr ⟦Whitaker⟧,\n\nthank you.\n\nYours sincerely,\r\n\r\n⟦Rachel Ngata⟧\r\n", "I asked Dr ⟦Patel⟧ and Mrs. ⟦Oyelaran⟧.", "rektor ⟦Solveig Aamodt⟧ og tannlege ⟦Haug⟧", "Kontaktlærer ⟦Ingunn Rognstad⟧ blir med.",
    "18:11 ⟦Abdi⟧: kommer\n18:12 ⟦Lene⟧: ok", "[12/10/2026, 16:20] ⟦Mafe⟧: running late", "Fra: ⟦Beate Lindqvist⟧\nTil: ⟦Siv Anita Moe⟧\nEmne: Kaker", "Med vennlig hilsen\n\n⟦Bjørn Dahl⟧", "Dr. ⟦Winter⟧ is in. ⟦Winter⟧ will call.",
    "Til stede: ⟦Kari Moe⟧ (leder), ⟦Ella Winter⟧ og ⟦Per Lie⟧\nForfall: ingen\nReferent: ⟦Ola⟧", "Hei ⟦Kari⟧ og ⟦Ola⟧!", "Hilsen ⟦Kari Moe⟧, daglig leder", "Name: ⟦Harold Jennings⟧", "To: ⟦Ella Winter⟧, ⟦Tom Baker⟧\nSubject: Tea",
    "takstmann ⟦Ness⟧, verge ⟦Siddiqui⟧ og avtroppende leder ⟦Liv Aas⟧", "Rev ⟦Aldous⟧ and Cllr ⟦Dennis Abbot⟧", "Kongsberg Sameie v/ ⟦Kari Moe⟧", "Fjellheim AS\nAtt: ⟦Kari Moe⟧\nStorgata 1", "c/o ⟦Ella Winter⟧, 1 High Street",
    "Genseren skal datteren min ⟦Ida⟧ ha.", "Vi låner av broren, ⟦Øystein⟧.", "Min mann ⟦Per⟧ kjører barna ⟦Emma⟧ og ⟦Noah⟧.", "Your mum, ⟦Rania⟧, called.", "His dad ⟦Rob⟧ and Aunt ⟦Bridie⟧ know.", "my wife ⟦Anna⟧ and I",
    "> On 7 December, ⟦Megan Oduya⟧ wrote:\n> Hi", "On Tue, Dec 1, 2026 at 10:12 AM ⟦Ella Winter⟧ wrote:", "Den tir. 1. des. 2026 kl. 10:12 skrev ⟦Kari Moe⟧ følgende:", "7. des. skrev ⟦Kari⟧:",
  ]);
});

test("M3 relatives: ordinary lines with capital letters in which nobody stands", () => {
  marked([
    "- name: Install Dependencies", "Hello World!", "Hei alle,\nvelkommen.\n\nHilsen styret\n", "Dear Customer,\n\nKind regards,\nThe Support Team", "Fra: Oslo\nTil: Bergen", "takes 500 ms. With more it is slower", "Best regards",
    "Best Practices", "* Best Western", "Love Island", "Morning Session:", "Evening Programme:", "Hallo Norge!", "10:00 Registration: hall", "09.00 Velkommen: kaffe", "12:30 Lunch: soup", "2026-12-01 10:12:33 Error: no route", "10:12:33 Nginx: started", "[10:12:33] Warning: disk full",
    "Fra: Oslo Lufthavn\nTil: Bodø Lufthavn", "Contact: Head Office", "Deltakere: Alle ansatte", "King's College London", "spring semester Maths", "the privilege Level", "Teacher Training", "the Richard Meier Museum", "https://host.example/v/Title", "Kafé v/ Torget", "Hilsen Oslo",
    "Hun leder Fjellheim, som eier Volvo.", "Barna lærer Scratch.", "Jeg fortsetter som trener. Oslo er fin.", "so far Python is fine", "friend Vector operator*(int);", "sister company, mother tongue, children under 12",
  ]);
});

test("M3 relatives: an address with no name beside it", () => {
  marked([
    "Questions? Email support@example.test", "Kundeservice: post@example.test", "Contact Us: info@example.test", "name,email\n,post@example.test", 'const from = "post@example.test";', "Send your CV to jobs@example.test by Friday", "This is free software. Write to Example Software, bugs@example.test", "Åpningstider: Mandag til fredag. Send en melding til post@example.test",
    "Server=x;User Id=app@example.test;Password=", "git clone git@github.com:acme/shop.git", "Our Terms Of Service\nlegal@example.test", "Oslo, 12. desember 2026\npost@example.test", '{\n  "name": "left-pad",\n  "version": "1.0.0",\n  "bugs": { "email": "bugs@example.test" }\n}', "name: Build\non: push\njobs:\n  build:\n    steps:\n      - name: Checkout\n      - run: git config user.email ci@example.test",
    "Product,Price,Supplier mail\nBlue Shirt,200,orders@example.test\nRed Shirt,210,orders@example.test", "Avdeling;Telefon;E-post\nResepsjon;22 33 44 55;resepsjon@example.test\nVerksted;22 33 44 66;verksted@example.test", "All Rights Reserved. Example Software Ltd, legal@example.test", "Åpent hver dag. Bestill bord: booking@example.test", "Kundeservice, tlf. 22 33 44 55", "Order 4711 shipped. Call (541) 555-0142.", "Cc: Diocesan Office <secretary@example.test>", "Trygg Drift AS; post@example.test", "Lindvika Kajakklubb, tlf. 912 34 567",
  ]);
  // These are no names, and mask cannot know. A missed name would be worse.
  marked(['{"name":"⟦Blue Shirt⟧","price":200,"contact":"shop@example.test"}', "Kind regards, ⟦Harbour House⟧", "Fra: ⟦London Heathrow⟧", "To: ⟦New York⟧"]);
});

test("M3 relatives: a part of a name on the list, and somebody else", () => {
  const vault = () => new Vault(settings({ words: ["Kari Nordmann", "Per Lie", "Ludvig van der Berg", "Fjellheim Regnskap AS", '"Blue Heron"'] }));
  for (const [text, want] of [
    ["Kari kom. Nordmann svarte, og NORDMANN skrev.", "NAME_1 kom. NAME_1B svarte, og NAME_1C skrev."], ["Karis bil og Lies hus", "NAME_1s bil og NAME_2s hus"], ["Kari Anne Nordmann-Berg", "NAME_1"], ["Hei Per, 20 kr per stk", "Hei NAME_1, 20 kr per stk"], ["Ola Nordmann og Kari Lie", "Ola Nordmann og NAME_1 NAME_2"],
    ["van der Berg, L. van der Berg", "NAME_1, L. NAME_1"], ["Fjellheim Regnskap AS tar regnskap. Regnskap er gøy.", "NAME_1 tar regnskap. Regnskap er gøy."], ["The Blue Heron is blue. Blue!", "The NAME_1 is blue. Blue!"],
  ]) {
    assert.equal(vault().mask(text), want, text);
  }
});

test("README.md says at its top what goes out all the same", () => {
  const top = readFileSync(path.join(import.meta.dirname, "README.md"), "utf8").replace(/\s+/g, " ").split(" ## ")[0], kari = settings({ words: ["Kari Nordmann"] });
  for (const [text, says] of [["Storgata 5, 0150 Oslo", /street addresses/i], ["12 High Street, Leeds LS1 4AP", /street addresses/i], ["født 14.03.1985", /birth dates/i], ["born on 14 March 1985", /birth dates/i], ["DOB 03/14/1985", /birth dates/i], ["KN and Tobben came.", /first name.*initials/i]]) {
    assert.equal(new Vault(kari).mask(text), text);
    assert.match(top, says);
  }
  // As counted below.
  for (const number of ["29 of 149", "40 of 131"]) assert.ok(top.includes(number), number);
});

// ---- how many are missed ------------------------------------------------------------------------

/** texts/ holds the folders of six made-up people in each language: a list with addresses, and two letters, notes, minutes or the like. They
 *  were written without knowing how mask finds a name, and not opened before its rules were done. ⟦…⟧ is a name, ⟪…⟫ is private too. */
function folders(language) {
  const made = new Map();
  for (const part of readFileSync(path.join(import.meta.dirname, "texts", `${language}.txt`), "utf8").replaceAll("\r", "").split(/^=== /m).slice(1)) {
    const [, folder, file, raw] = /^(.+)\/(.+)\n([^]*)$/.exec(part), marks = [];
    let text = "";
    for (const c of raw) {
      if (/[⟦⟪]/.test(c)) marks.push({ name: c === "⟦", from: text.length });
      else if (/[⟧⟫]/.test(c)) marks.at(-1).to = text.length;
      else text += c;
    }
    made.set(folder, [...(made.get(folder) ?? []), { file, text, marks }]);
  }
  return [...made.values()];
}

/** `[names, missed, too many]`. A name is missed if two letters of it in a row can still be read. */
const count = (vault, { text, marks }) => {
  const hits = vault.look(text);
  const open = text.split("").map((c, i) => (hits.some((h) => i >= h.from && i < h.to) ? " " : c)).join("");
  const names = marks.filter((m) => m.name), missed = names.filter(({ from, to }) => new RegExp(`\\p{L}{${Math.min(2, to - from)}}`, "u").test(open.slice(from, to)));
  return [names.length, missed.length, hits.filter((h) => h.kind === "NAME" && !marks.some((m) => h.from < m.to && h.to > m.from)).length];
};

test("made-up letters and lists: how many phone, account and other long numbers are missed, and how many ordinary ones are hidden", (t) => {
  const missed = [], many = [];
  let all = 0;
  for (const { text, marks } of ["norwegian", "english"].flatMap(folders).flat()) {
    const hits = new Vault().look(text), its = ({ from, to }) => text.slice(from, to);
    const numbers = marks.filter((m) => !m.name && !its(m).includes("@") && its(m).replace(/\D/g, "").length > 6);
    all += numbers.length;
    missed.push(...numbers.filter((m) => !hits.some((h) => h.from <= m.from && h.to >= m.to)).map(its));
    many.push(...hits.filter((h) => !["NAME", "SECRET"].includes(h.kind) && !marks.some((m) => h.from < m.to && h.to > m.from)).map(its));
  }
  t.diagnostic(`${missed.length} of ${all} numbers missed: ${missed.join(", ")}. ${many.length} too many`);
  assert.equal(all, 97);
  assert.ok(missed.length <= 3, missed.join(", "));
  assert.deepEqual(many, []);
});

test("made-up letters and lists: how many names are missed, and how many texts are none", async (t) => {
  // Not more than this. When the texts were opened for the first time, 1, 103, 56, 29 and 0 names were missed in the Norwegian ones and 3, 95,
  // 49, 40 and 0 in the English ones. README.md gives those, because what the texts showed was mended: the next text is one that mask has not seen.
  const most = {
    norwegian: { "a list with addresses": [84, 0, 11], "a letter, with no list": [149, 103, 4], "a letter, with a list from `names`": [149, 53, 9], "a letter, with every full name on the list": [149, 29, 4], "a letter, with every name on the list": [149, 0, 4] },
    english: { "a list with addresses": [72, 2, 16], "a letter, with no list": [131, 94, 5], "a letter, with a list from `names`": [131, 48, 13], "a letter, with every full name on the list": [131, 40, 5], "a letter, with every name on the list": [131, 0, 5] },
  };
  const l = lab(t, "mask"), sum = {};
  const add = (language, what, counts) => counts.forEach((n, i) => (((sum[language] ??= {})[what] ??= [0, 0, 0])[i] += n));
  for (const language in most) {
    for (const [list, ...letters] of folders(language)) {
      l.write({ [list.file]: list.text });
      const { out } = await node([path.join(import.meta.dirname, "mask.mjs"), "names", list.file], { cwd: l.dir });
      add(language, "a list with addresses", count(new Vault(), list));
      // As somebody would write it by hand: Emma Moe, and with every name also Emma, Tobben and KM, where they stand alone.
      const every = [list, ...letters].flatMap(({ text, marks }) => marks.filter((m) => m.name).map((m) => text.slice(m.from, m.to).replace(/\s+/g, " ")));
      for (const [which, words] of Object.entries({ "with no list": [], "with a list from `names`": out.split("\n").filter(Boolean), "with every full name on the list": every.filter((name) => name.includes(" ")), "with every name on the list": every })) {
        for (const letter of letters) add(language, `a letter, ${which}`, count(new Vault(settings({ words })), letter));
      }
    }
    for (const [what, [all, missed, many]] of Object.entries(sum[language])) {
      t.diagnostic(`${language}, ${what}: ${missed} of ${all} names missed, ${many} too many`);
      const [names, atMost, tooMany] = most[language][what];
      assert.equal(all, names);
      assert.ok(missed <= atMost && many <= tooMany, `${language}, ${what}: ${missed} missed, ${many} too many`);
    }
  }
});
