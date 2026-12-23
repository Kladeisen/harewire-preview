import test from 'node:test';
import assert from 'node:assert/strict';
import { learn } from './learn.mjs';
import { project, ok, turn } from '../../tests/plugins/lab.mjs';

test('H1 after undo of a command-only habit the next request goes to pi', () => {
  const p = project('Vouchers');
  p.put('book.txt', 'Items\r\n');
  p.put('note.mjs', "import fs from 'node:fs';fs.appendFileSync('book.txt',process.argv[2]+'\\r\\n')");
  function record(name) {
    const command = 'node note.mjs '+name;
    p.setup({habit:true, allow:['shell = '+command], pi:[turn('shell',{command}), {say:'Saved by pi'}]});
    return ok(p.hw('file voucher for '+name));
  }
  record('piano');
  assert.match(record('tuba').err, /habit yes 1/);
  ok(p.hw('habit yes 1'));
  const before = p.get('book.txt');
  assert.match(record('alto').out, /Done without a model/);
  assert.equal(p.get('book.txt'), before+'alto\r\n');
  ok(p.hw('undo','last'));
  assert.equal(p.get('book.txt'), before);
  assert.match(record('alto').out, /Saved by pi/);
});

test('H1 command repeats are allowed until undo, even if a different replay comes between', () => {
  const p = project('Stamps');
  p.put('stamp.mjs', "import fs from 'node:fs';fs.appendFileSync(process.argv[2]+'.txt','x')");
  function stamp(name, words = 'stamp card for '+name) {
    const command = 'node stamp.mjs '+name;
    p.setup({habit:true, allow:['shell = '+command], pi:[turn('shell',{command}), {say:'Stamped by pi'}]});
    return ok(p.hw(words));
  }
  stamp('anna');
  stamp('ben');
  ok(p.hw('habit yes 1'));
  for (let n = 0; n < 2; n++) assert.match(stamp('chris').out, /Done without a model/);
  assert.equal(p.get('chris.txt'), 'xx');
  ok(p.hw('undo','last'));
  assert.equal(p.get('chris.txt'), 'x');
  assert.match(stamp('donna').out, /Done without a model/);
  assert.match(stamp('chris', 'Please stamp card for chris.').out, /Stamped by pi/);
  assert.equal(p.get('chris.txt'), 'xx');
  assert.match(stamp('chris', 'Stamp card for “chris”').out, /Stamped by pi/);
  assert.equal(p.get('chris.txt'), 'xxx');
});

test('H2 a new-file offer shows the fixed text a person would agree to repeat', () => {
  const p = project('Classes');
  let offer;
  for (const name of ['willow','oak']) {
    p.setup({habit:true, pi:[
      turn('file_write',{path:name+'.md', content:'# '+name+'\r\nVenue: Room 3\r\n'}),
      {say:'Saved'},
    ]});
    offer = ok(p.hw('open class for '+name));
  }
  assert.match(offer.err, /habit yes 1/);
  const list = ok(p.hw('habit list')).out;
  assert.match(offer.err + list, /Room 3/);
  for (const text of [offer.err, list, ok(p.hw('habit yes 1')).out]) {
    assert.ok(text.includes('# […]\\r\\nVenue: Room 3\\r\\n'), text);
  }
  assert.match(ok(p.hw('open class for maple')).out, /Done without a model/);
  assert.equal(p.get('maple.md'), '# maple\r\nVenue: Room 3\r\n');
});

test('H3 two jobs that never passed checks do not become a standing offer', () => {
  const p = project('Scorecard');
  p.put('score.txt', 'Score\r\n');
  p.put('check.mjs', "import fs from 'node:fs';if(!fs.readFileSync('score.txt','utf8').includes(':'))process.exit(1)");
  for (const team of ['swan','fisher']) {
    const path = 'score.txt';
    p.setup({habit:true, checks:['node check.mjs'], pi:[
      turn('file_read',{path}), turn('file_write',{path,content:p.get(path)+team+'\r\n'}),
      {say:'Saved'}, {say:'Unchanged'}, {say:'Unchanged'},
    ]});
    const r = p.hw('add points for '+team);
    assert.equal(r.code, 1, r.err);
    assert.match(r.err, /still fails after 3 tries/);
    assert.doesNotMatch(r.err, /habit yes/);
  }
  p.setup({habit:true});
  assert.doesNotMatch(ok(p.hw('habit list')).out, /habit yes/);
  assert.match(ok(p.hw('habit yes 1')).out, /There is no habit/);
  const {seen, habits, pending} = JSON.parse(p.get('.harewire/habit/habits.json'));
  assert.deepEqual([seen, habits, pending], [[], [], []]);
});

test('H3 a failed check with no repair turn cannot seed a habit between two successes', () => {
  const p = project('Reports');
  p.put('check.mjs', "import fs from 'node:fs';if(fs.existsSync('bad'))process.exit(1)");
  function report(name) {
    p.put('task.toml', [
      'goal = "open report for '+name+'"', 'workspace = "."', 'max_steps = 8', 'max_seconds = 30',
      'grants = ["file.*"]', 'checks = ["node check.mjs"]', 'max_fixes = 0',
    ].join('\r\n'));
    p.setup({habit:true, pi:[turn('file_write',{path:name+'.txt',content:'Report '+name}),{say:'Saved'}]});
    return p.hw('run','task.toml');
  }
  ok(report('oslo'));
  p.put('bad','');
  const failure = report('paris');
  assert.equal(failure.code, 1, failure.err);
  assert.match(failure.out + failure.err, /still fails/);
  assert.doesNotMatch(failure.out + failure.err, /habit yes/);
  p.put('check.mjs','process.exit(0)');
  p.setup({habit:true});
  assert.doesNotMatch(ok(p.hw('habit list')).out, /habit yes/);
  const success = ok(report('milan'));
  assert.doesNotMatch(success.out + success.err, /habit yes/);
  const list = ok(p.hw('habit list'));
  assert.match(list.out, /habit yes 1/);
  const {habits} = JSON.parse(p.get('.harewire/habit/habits.json'));
  assert.deepEqual(habits[0].examples.map(e=>e.words), ['open report for oslo','open report for milan']);
  ok(p.hw('habit yes 1'));
  assert.match(ok(p.hw('open report for madrid')).out, /Done without a model/);
  assert.equal(p.get('madrid.txt'), 'Report madrid');
});

test('H4 the year in a learned ISO week date follows the week across New Year', () => {
  const example = (page,day,week) => ({
    words:'make page for '+page, day,
    steps:[{file:page+'.md', before:null, after:week+' x '+day+'\n'}],
  });
  const pattern = learn([example('north','2026-12-07','2026-W50'), example('east','2027-03-08','2027-W10')]);
  const work = pattern.begin('make page for west','2027-01-01');
  // Friday 1 January is still in the week starting Monday 28 December 2026.
  const [result] = work.todo(new Map([['west.md',null]]));
  assert.equal(result.after, '2026-W53 x 2027-01-01\n');
});
