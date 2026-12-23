import test from 'node:test';
import assert from 'node:assert/strict';
import { chmodSync, existsSync } from 'node:fs';
import { project, ok, turn, locked } from './lab.mjs';
import { Vault, settings } from '../../plugins/mask/vault.mjs';

test('mask round trips 11 marked values through pi, file.write and undo', () => {
  const p=project('Workshop');
  const values=['Åsa Bakken','Bjørn Dahl','asa@example.test','bjorn@example.test','+47 912 34 567',
    '91 45 63 29','4111 1111 1111 1111','1234.56.78903','123-45-6789','K-634701','apple123banana456'];
  const text=values.slice(0,-1).join('\r\n')+'\r\nAPI_KEY='+values.at(-1)+'\r\n';
  p.put('påmelding 1.txt',text);
  p.put('names.txt','Åsa Bakken\r\nBjørn Dahl\r\n');
  p.put('copy.txt','');
  const read = turn('file_read',{path:'påmelding 1.txt'});
  const mask={words_file:'names.txt',patterns:{CUSTOMER:'K-\\d{6}'}};
  // What a provider is really sent is checked in plugins/mask/mask.test.mjs.
  const vault=new Vault(settings({words:values.slice(0,2),patterns:mask.patterns}));
  vault.mask(p.cwd); // the model hears the folder first, and the Windows account in it takes the first number
  const masked=vault.mask(text);
  for(const value of values) assert.ok(!masked.includes(value),value);
  assert.equal(masked.match(/[A-Z]+_\d+/g).length,11);
  p.setup({mask, pi:[read, turn('file_write',{path:'copy.txt',content:masked}),
    turn('file_write',{path:'unresolved.txt',content:'EMAIL_99'}), {say:'Sent to EMAIL_1, stored SECRET_1'}]});
  const r=ok(p.hw('Copy the roster'));
  assert.match(r.out,/asa@example.test, stored SECRET_1/);
  assert.match(r.err,/stands for nothing/);
  assert.equal(existsSync(p.file('unresolved.txt')),false);
  assert.equal(p.get('copy.txt'),text);
  ok(p.hw('undo','last'));
  assert.equal(p.get('copy.txt'),'');
});

test('mask respects keep/off, known spelling variants and late name reporting', () => {
  const v = new Vault(settings({words:['Åsa Bakken'],keep:['@desk.test'],off:['PHONE']}));
  const text='Åsa Bakken; Bakken, Åsa; åsa_bakken.pdf; Åsa Bakken; red@desk.test; +47 999 11 222';
  const masked=v.mask(text);
  assert.match(masked,/^NAME_1; NAME_1B; NAME_1C\.pdf; NAME_1; red@desk\.test; \+47/);
  assert.equal(v.unmask(masked),text);
  const p=project('Late');
  p.put('booking.txt','Live Aasen <live@example.test>');
  p.setup({mask:true,pi:[turn('file_read',{path:'booking.txt'}),{say:'Ready'}]});
  assert.match(ok(p.hw('Look for Live Aasen')).err,/this was sent before .*Live Aasen/);
});

test('habit defers duplicates and an undone file edit to pi, then forgets', () => {
  const p = project('Census');
  const path = 'field notes.txt';
  p.put(path,'Observations\r\n');
  for (const name of ['oriole','egret']) {
    p.setup({habit:true, pi:[turn('file_read',{path}),
      turn('file_write',{path,content:p.get(path)+name+'\r\n'}),{say:'Saved by pi'}]});
    assert.match(ok(p.hw('record sighting of '+name)).out,/Saved by pi/);
  }
  assert.match(ok(p.hw('habit list')).out,/waits for your yes/);
  ok(p.hw('habit yes 1'));
  const before=p.get(path);
  p.setup({habit:true,pi:[{say:'Saved by pi'},{say:'Saved by pi'}]});
  assert.match(ok(p.hw('record sighting of oriole')).out,/Saved by pi/);
  assert.equal(p.get(path),before);
  assert.match(ok(p.hw('record sighting of dove')).out,/Done without a model/);
  assert.equal(p.get(path),before+'dove\r\n');
  ok(p.hw('undo','last'));
  assert.equal(p.get(path),before);
  assert.match(ok(p.hw('record sighting of dove')).out,/Saved by pi/);
  ok(p.hw('habit forget 1'));
  assert.match(ok(p.hw('habit list')).out,/No habits/);
});

test('rules explain typos, distinguish read, change and scope, and reset per run', () => {
  const p = project('Brochure');
  const path='trykk klar/år.txt';
  p.put(path,'Mai\r\n');
  p.put('kladd/år.txt','Mai\r\n');
  p.setup({rules:['never change trykk klar/']});
  const problem = p.hw('doctor');
  assert.notEqual(problem.code,0);
  assert.match(problem.out,/Put quotes/);
  const read={tool:'file.read',args:{path}};
  const edit=path=>({tool:'file.edit',args:{path,old:'Mai',new:'Juni'}});
  p.setup({rules:['never change "trykk klar/"','read anything at most once','only change kladd/'],
    steps:[read,read,edit(path),edit('kladd/år.txt')]});
  ok(p.hw('doctor'));
  ok(p.hw('Change the issue month'));
  assert.equal(p.get(path),'Mai\r\n');
  assert.equal(p.get('kladd/år.txt'),'Juni\r\n');
  assert.deepEqual(p.events().filter(e=>e.kind==='tool.denied').map(e=>e.data.tool),['file.read','file.edit']);
  p.setup({rules:['after reading "trykk klar/", never change kladd/'],steps:[
    read,{tool:'file.write',args:{path:'kladd/år.txt',content:'Juli'}}]});
  assert.match(ok(p.hw('Prepare the next draft')).err,/denied/);
  p.setup({steps:[edit(path)]});
  ok(p.hw('Change the month'));
  assert.equal(p.get(path),'Juni\r\n');
});

test('read-only, empty, large and open files through both loops, policy and file tools', async () => {
  const p=project('Field report');
  const path='åpen fil.txt';
  p.put(path,'eva@example.test\r\n');
  p.put('empty.txt','');
  p.put('big.txt','plain line\r\n'.repeat(6000));
  p.put('fixed.txt','Før\r\n');
  chmodSync(p.file('fixed.txt'),0o444);
  p.setup({habit:true,mask:true,rules:['never change final/'],pi:[
    ...[path,'empty.txt','big.txt','fixed.txt'].map(path=>turn('file_read',{path})),
    turn('file_edit',{path:'fixed.txt',old:'Før',new:'Etter'}),{say:'Finished'},
  ]});
  try {
    await locked(p,path,async()=>ok(p.hw('Collect the field notes')));
    const replies=p.events().filter(e=>e.kind==='tool.outcome').map(e=>e.data);
    assert.equal(replies[0].is_error,true);
    assert.equal(replies[1].output,'[0 lines, 0 words]');
    assert.match(replies[2].output,/Go on with start=/);
    assert.equal(replies[3].output,'Før\r\n[1 line, 1 word]');
    assert.equal(replies.at(-1).is_error,true);
    assert.equal(p.get('fixed.txt'),'Før\r\n');
    assert.equal(p.get(path),'eva@example.test\r\n');
  } finally { chmodSync(p.file('fixed.txt'),0o666); }
});
