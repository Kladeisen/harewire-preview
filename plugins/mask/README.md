# Mask

Mask is a plugin for Harewire that protects your privacy when the language model runs in the cloud. Before a text goes to the model, Mask
replaces the names on your list, mail addresses, phone and account numbers and passwords with stand-ins such as `NAME_1` and `SECRET_2`. In your
files, in commands and on your screen the real texts are put back. All of this happens on your PC.

Say you ask a model to answer a letter. The writer's name, phone number and bank account would go along, and so would the password in `.env`
if the model looks there. The model needs none of them to do the work.

**It does not hide everything.** Street addresses, birth dates, employers and illnesses go out, and so does the story that a letter tells.
[What it does not do](#what-it-does-not-do) has more.

**Make a list of names before you rely on it.** Mask knows a mail address, a card number or a key by its form, but a name has none. In our
test letters Mask missed seven of ten names without a list. With every full name on the list it still missed 29 of 149 in Norwegian and 40 of 131
in English: people who are only called by their first name, a nickname or their initials. It missed none when each of those was on the list, too
([the numbers](#how-many-names-it-misses)).

## Set it up

You need Node 26 and a loop that is a program of its own, such as pi. It comes with Harewire in `adapters/pi`; run `npm ci --ignore-scripts`
there once. In the lines below, put your own folder in place of `C:/path/to`. Run the commands in the folder of your project.

**1. Make the list of names** from text files that have names in them, such as a customer list or a letter:

```
node C:/path/to/plugins/mask/mask.mjs names customers.csv letter.txt --to names.txt
```

Mask writes `names.txt`, one name on each line. Where it is not sure, it shows you the line, and puts a full name in quotes. Excel and Word files
have to be saved as CSV or text first.

Now open `names.txt` in an editor. Delete what is no name, and add who is missing: your family, your colleagues, yourself. Write full names:
`Kari Nordmann` also covers `Kari`, `NORDMANN`, `Nordmann, Kari` and `kari_nordmann.pdf`. What else somebody is called needs its own line: a first
name whose full name you do not know, a nickname such as `Tobben`, initials such as `KN`. One letter alone cannot be on the list. A name in
quotes is only found as a whole.

To add more names later, run the same command with other files. Do not write the list with `>`, because Windows PowerShell can spoil letters
such as æ, ø and å. If that has happened, Harewire does not start, and Mask says why.

**2. Put Mask in front of the loop.** In `harewire.toml`, replace the `[loop]` part with this. Everything else stays, also your model and its key.

```toml
[loop]
use = "loop.mask"
command = ["node", "--permission", "--allow-child-process", "--allow-fs-read=*", "C:/path/to/plugins/mask/mask.mjs", "--",
  "node", "--permission", "--allow-net", "--allow-fs-read=C:/path/to/adapters/pi", "C:/path/to/adapters/pi/loop-pi.mjs"]

[loop.config.mask]
words_file = "names.txt"                  # your list. Or without a file: words = ["Kari Nordmann", "Fjellheim AS"]
# patterns = { CUSTOMER = 'K-\d{6}' }     # what else is private with you, as a regular expression
# keep = ["post@acme.no", "@acme.no"]     # what may go out as it is
# off = ["PHONE"]                         # kinds that Mask should leave alone
```

The part behind the `"--"` is your loop. If it had settings of its own, such as `env = […]` or `provider` in `[loop.config]`, keep them.

**3. See what a model would get.** Nothing is sent:

```
> node C:/path/to/plugins/mask/mask.mjs try letter.txt names.txt
From: NAME_1 <EMAIL_1>
I have moved and have a new number: PHONE_1. Please send the refund to account ACCOUNT_1, not to the old one.
```

Then work as before. The first time, Harewire asks if it may start these programs; in a script, add `--trust` once. You can stop a session and go
on with `harewire resume`: it keeps its stand-ins. `harewire undo` works as always.

## What it hides

| Stand-in | Text |
|---|---|
| `NAME` | Names **on your list**, also in other forms and with spoilt letters. A name beside a mail address, a phone number or an account. A name behind a greeting, a title or the like: `Hi Ella,` `Dr Patel` `my wife Anna`. Your Windows account in a path. |
| `EMAIL` | Mail addresses, also inside links, JSON and SQL. |
| `PHONE` | Phone numbers with a country code, and as people write them in Norway, Britain and North America: `912 34 567`, `91234567`, `07700 900123`, `555.123.4567`. |
| `ACCOUNT` `CARD` `SSN` | Norwegian bank accounts and IBANs, payment cards, and personal numbers from Norway, Sweden, Denmark and the US. If the number has check digits, they must be right. |
| `SECRET` | Keys and passwords: `DB_PASSWORD=…`, `"apiKey": "…"`, `<password>…`, `postgres://me:…@db`, `--token …`, private keys, `ghp_…` and the like. |

- The same text always gets the same stand-in. So the model can still see that the letter and line 12 of the list are about the same person.
- You see the real texts on the screen and in the questions Harewire asks. Your rules and undo work with the real call.
- If the model writes the stand-in of a name in small letters into the path of a file, `letter_name_1.txt`, the file still gets the real name.
  Anywhere else small letters stay as they are, because they could be the model's own, such as a variable `name_1`.
- **A key or password only goes back into files,** never into a command, an answer or another tool. The model is told why.
- A call is held back if a stand-in in it stands for nothing (`EMAIL_9`) or could do harm in a command (a name with `&` in it).
- At the end of a request one line says what was hidden.

**Spoilt letters.** Windows often shows a file with wrong letters: `type` makes `Bj°rn` of Bjørn, and `Get-Content` makes `BjA,rn` or `BjÃ¸rn`.
Mask finds the names on your list in these forms, too, and in your files the model writes them as they should be. Sometimes a letter is lost:
`Bj�rn`. Then the model cannot put the name into a file or a command. It is told to read the file itself, where the name is whole, and you see a
line about it.

**A name in your own request** goes out like everything else you type, unless Mask knows it. Mask looks for it on your list and in the files
that your request mentions: in "Ingrid Solheim wrote letter.txt" the name is hidden if the letter shows that it is one. Without a list,
Mask tells you what looks like a name before the request goes out ([example](evidence/6-a-name-that-goes-out.txt)). It cannot wait for your
answer, because Harewire gives a loop no way to ask. If Mask only finds out later that something was a name, it tells you that, too.

## What it does not do

- **It does not find every name.** "Ola called" goes out if Ola is not on your list, and so do `KN` and `Tobben` if only `Kari Nordmann` and
  `Torbjørn Lie` are.
- **It does not find every name with spoilt letters:** only those on your list, and `Bø` alone not if PowerShell makes `BA,` of it. Where
  PowerShell writes O for Ø, as on a PC with American settings, `Bjorn` is hidden but comes back as `Bjorn`.
- **It does not clean the log on your PC.** Harewire's log, `.harewire/runs.db` in your project, still has the real names, numbers and
  passwords that the session came across, and now also which stand-in is which. Who can read that file can read them. The same goes for `names.txt`:
  keep it out of Git.
- **It does not make a text anonymous.** Street addresses, birth dates, employers and illnesses go out, and the model reads the whole story.
- **It does not know every number.** Door codes, user names, customer numbers and British bank accounts go out. So does a Norwegian landline
  number without blanks, such as `22334455`, unless a word like `tlf` stands before it. If yours have a form of their own, describe it under
  `patterns`.
- **It hides some ordinary numbers,** such as an order number of 8 digits that begins with 4 or 9, like a mobile number. The model cannot
  calculate with those ([how many](#how-many-numbers-it-misses-and-how-many-it-hides-by-mistake)).
- **It does not find every password.** The weak ones are the hard ones, see [below](#how-many-keys-it-misses).
- It does not take anything back. A name you put on the list today is hidden from today on.
- It does not recognise a text in another form. If a command prints `.env` in base64, the model gets it.
- It does not stop a tool that sends something. A mail tool gets the real address. Your policy decides whether it may run.
- It does not work with `loop.native`, the loop that `harewire init` sets up, because that one is built into Harewire. [NOTES.md](NOTES.md) says
  what would have to change.

**Do not use it when the hidden text is the work itself:** translating a letter full of names, tidying up a phone list, finding out why a login
fails. The model cannot spell, sort or compare what it does not see, and may not notice. And be careful with trust: somebody who would never have
sent a health record may do so because Mask is there. Mask hides the name and leaves the diagnosis.

## How well it works

### How many names it misses

We counted with made-up texts, six folders in Norwegian and six in English: in each a list with mail addresses, and two letters, notes or minutes.
An AI agent wrote them without having seen Mask's code, and they were opened only when the rules were finished. A name counts as missed if two
letters of it in a row can still be read. "Too many" are texts that Mask took for a name and are none.

| | Norwegian | English |
|---|---|---|
| lists with mail addresses | 1 of 84 missed, 17 too many | 3 of 72 missed, 27 too many |
| letters, without a list of names | 103 of 149 missed, 4 too many | 95 of 131 missed, 4 too many |
| letters, with the list that `names` made of the first row | 56 of 149 missed, 9 too many | 49 of 131 missed, 12 too many |
| letters, with every full name on the list | 29 of 149 missed, 4 too many | 40 of 131 missed, 4 too many |
| letters, with every name on the list, also each first name and initials, such as `Emma` and `KM` | 0 of 149 missed, 4 too many | 0 of 131 missed, 4 too many |

The lists have 2,070 words and the letters 4,418. All 149 mail addresses in them were found. Of 97 phone, account and other long numbers 30 were
missed, 26 of them British phone numbers.

Afterwards we mended what these texts had shown. Now the first three rows are 0, 103 and 53 names missed in Norwegian and 2, 94 and 48 in
English, and 3 of the 97 numbers. A test fails if this gets worse. For your own texts, expect the numbers in the table.

### How many numbers it misses, and how many it hides by mistake

The 3 numbers that are missed in these texts are a bank account and a personal number with a wrong check digit, and the number of an insurance
policy. No ordinary number in them was hidden.

We also wrote [a page of code, tables and logs](texts/ordinary.txt) with 96 numbers that look like a mobile number or a bank account: 8 digits
that begin with 4 or 9, or 11 digits. Mask hid 26 of them, most of them order numbers in a table. In 50 MB of other people's source code the
only number it hid was the example of a phone number.

### How many keys it misses

A test puts 149,400 made-up keys and passwords into 85 usual places, such as `"apiKey": "…"`, and counts those of which five letters in a row can
still be read:

| made of | missed |
|---|---|
| letters and digits, hex, base64 | 0 of 51,000 |
| letters only | 12 of 16,400 |
| letters, digits and a few signs | 9 of 16,400 |
| full of signs and brackets | 50 of 16,400 |
| a word and a number: `Sommer_2026`, `kaffe33` | 26 of 32,800 |
| only words or only digits: `fotball`, `kaffe-kake`, `123456` | 7,164 of 16,400 |

The last kind is found behind the word *password*. Behind `apiKey` or `token` it looks like the name of something. A password with a blank in it is
not found. In 55 MB of other people's source code Mask took 15 different texts for a key: 12 were example keys, 3 were none.

### The same job with and without it

A letter, a customer list and a `.env` with 11 private texts in them: without Mask the provider got all 11, with it
[none](evidence/1-with-mask.what-was-sent.txt), and the files came out the same to the last byte ([summary](evidence/summary.txt)). A program
played the model there. How well real models work with stand-ins has not been measured.

## What it can touch

Mask reads your list and, up to 4 MB each, the files that your request mentions, only to find names in them. It starts the loop you name behind
`"--"`. Node's `--permission` keeps it from writing files and from the network. The loop behind it sends what it always sent, minus the above.
Only `names … --to` writes a file, and only when you start it yourself.

## What it costs

About 62 tokens per request, for the sentences that explain the stand-ins to the model. A short run took about 0.1 seconds longer. Mask looks through 300 KB
of source code in about 0.1 seconds, and through as much text full of names and addresses in about 0.3. One more Node process runs along.

## Take it out

Put your old `[loop]` part back. Mask leaves nothing behind ([checked](evidence/summary.txt)). `names.txt` stays because it is yours, and so does
Harewire's note that you once agreed to start these programs. A session that began with Mask can go on without it, but then everything is sent
again, with the real texts.

## Tests

```
node --test --test-timeout=60000 plugins/mask/
```

64 tests, about 10 seconds, offline. They also mix private texts, stand-ins and broken pieces at random and check that every letter comes back.
`node plugins/mask/demo.mjs` writes the [evidence](evidence/summary.txt) again. [NOTES.md](NOTES.md) lists what Harewire would have to change
for Mask to do more.
