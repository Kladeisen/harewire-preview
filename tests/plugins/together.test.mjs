import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readdirSync } from 'node:fs';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { setTimeout as pause } from 'node:timers/promises';
import { exe, ok, project, turn } from './lab.mjs';

const all = {
  habit:true, mask:true, rules:['never change final/'],
  allow:['file.*','shell'],
};

function start(p, request) {
  const child = spawn(exe,[request,'--trust'],{cwd:p.cwd, env:p.env, windowsHide:true, timeout:30000});
  let text = '';
  for (const stream of [child.stdout,child.stderr]) stream.on('data', b => text += b);
  return {child, done:once(child,'close').then(([code]) => ({code,text}))};
}

test('stack learns on real text, checks replay, respects policy and comes out again', () => {
  const p = project('Seminar');
  const path = 'møte øst.txt';
  p.put(path,'Møte\r\n');
  p.put('check.mjs',"import fs from 'node:fs'; if(!fs.readFileSync('møte øst.txt','utf8').startsWith('Møte'))process.exit(1)");
  const checks = ['node check.mjs'];
  let expected = p.get(path);
  const add = name => 'register attendee '+name+'@example.test';
  for (const [i,name] of ['ida','edith','øystein'].entries()) {
    const content = i === 0 ? 'Møte\r\nEMAIL_1\r\n' : 'Møte\r\nEMAIL_2\r\nEMAIL_1\r\n';
    p.setup({...all, checks, pi:i === 2 ? [{say:'Fallback'}] : [
      turn('file_read',{path}), turn('file_write',{path,content}), {say:'registered EMAIL_1'},
    ]});
    const r = ok(p.hw(add(name)));
    assert.match(r.err,/checks passed/);
    expected += name+'@example.test\r\n';
    assert.equal(p.get(path),expected);
    if (i === 1) {
      assert.doesNotMatch(r.err,/habit yes/); // the checks come after the loop, so the offer waits for the next run
      assert.match(ok(p.hw('habit list')).out,/habit yes 1/);
      assert.match(ok(p.hw('habit yes 1')).out,/needs no model/);
    }
    if (i === 2) assert.match(r.out,/Done without a model/);
  }
  assert.equal(p.events().filter(e => e.kind === 'said' && e.data.used).length,6);
  // The policy also sees habit's edit on a new, matching request.
  // pi counts the turn reconstructed from habit's prior calls when indexing its faux script.
  p.setup({...all, rules:['never change "møte øst.txt"'], pi:[{say:'Unused'}, {say:'Fallback'}]});
  const denied = ok(p.hw(add('kari')));
  assert.match(denied.err,/denied: .*house rule/);
  assert.equal(p.get(path),expected);
  assert.match(denied.out,/Fallback/);
  ok(p.hw('habit forget all'));
  p.setup({});
  ok(p.hw('Return to stock parts'));
  assert.deepEqual(readdirSync(p.file('.harewire')).sort(), ['log.db','snap.db']);
  assert.deepEqual(readdirSync(p.profile,{recursive:true}).filter(f => f.endsWith('.json')), []);
  assert.equal(p.get(path),expected);
});

test('an interrupted command resumes without a duplicate call and keeps the mask map', async () => {
  const p = project('Badges');
  const addr = 'elin@example.test\r\n';
  p.put('guest.txt',addr);
  p.put('slow.mjs',"import fs from 'node:fs'; fs.writeFileSync('in progress',''); await new Promise(r=>setTimeout(r,15000));");
  p.setup({...all, rules:['after changing badge.txt, never change copy.txt'], pi:[
    turn('file_read',{path:'guest.txt'}),
    turn('file_write',{path:'badge.txt',content:'EMAIL_1\r\n'}),
    turn('shell',{command:'node slow.mjs'}),
    turn('file_write',{path:'copy.txt',content:'EMAIL_1\r\n'}), {say:'Confirmed EMAIL_1'},
  ]});
  const {child,done} = start(p,'Prepare badge and copy');
  const busy = () => existsSync(p.file('in progress'));
  try {
    for (let i=0; i<500 && child.exitCode === null && !busy(); i++) await pause(20);
    assert.ok(busy());
  } finally {
    if (child.exitCode === null) child.kill(); // only this Harewire PID, which owns its Windows job
    await done;
  }
  ok(p.hw('resume','last'));
  const log = p.events();
  assert.deepEqual(log.filter(e=>e.kind==='tool.unknown').map(e=>e.data.tool), ['shell']);
  assert.equal(log.filter(e=>e.kind==='tool.intent' && e.data.tool==='shell').length,1);
  assert.equal(p.get('badge.txt'),addr);
  assert.equal(p.get('copy.txt'),addr); // documented reset of "after" on resume
});

test('two real runs at once take turns in one folder and finish with separate goals and logs', async () => {
  const p = project('Pair');
  // Each command stays for a moment and looks whether another one is at work. Undo could not tell their changes apart.
  p.put('check.mjs',[
    "import fs from 'node:fs';",
    "const me='.harewire/here-'+process.pid;",
    "fs.writeFileSync(me,'');",
    "await new Promise(r=>setTimeout(r,1500));",
    "const here=fs.readdirSync('.harewire').filter(f=>f.startsWith('here-'));",
    "fs.rmSync(me);",
    "process.exit(here.length===1?0:1)",
  ].join('\n'));
  p.setup({...all, pi:[turn('shell',{command:'node check.mjs'}), {say:'Ready for EMAIL_1'}]});
  ok(p.hw('doctor'));
  const runs = ['eva','nora'].map(n=>start(p,'Check class for '+n+'@example.test'));
  const results = await Promise.all(runs.map(r=>r.done));
  results.forEach(({code,text},i)=>{
    assert.equal(code,0,text);
    assert.ok(text.includes('Ready for '+['eva','nora'][i]+'@example.test'),text);
  });
  assert.ok(results.some(({text})=>text.includes('Waiting for another session')),results.map(r=>r.text).join('\n'));
  const calls = p.events().filter(e=>e.kind==='tool.outcome' && e.data.tool==='shell');
  assert.equal(new Set(calls.map(e=>e.run)).size,2);
  for (const call of calls) assert.equal(call.data.is_error,false,call.data.output);
});
