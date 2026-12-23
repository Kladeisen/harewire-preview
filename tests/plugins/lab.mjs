import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import assert from 'node:assert/strict';

export function ok(r) {
  assert.equal(r.code, 0, r.err + r.out);
  return r;
}
export const turn = (tool,args) => ({calls:[{tool,args}]});

export const root = resolve(import.meta.dirname, '../..');
const work = join(root, 'tests', 'plugins', 'work');
mkdirSync(work, {recursive: true});
export const exe = ['bin/harewire.exe', 'target/release/harewire.exe'].map(f => join(root, f)).find(f => existsSync(f));
// A second Windows process holds the file until the test releases its stdin.
export async function locked(p, name, body) {
  const child = spawn('powershell.exe', ['-NoProfile','-NonInteractive','-Command',
    "$f=[IO.File]::Open($env:HELD_FILE,'Open','Read','None');" +
    "try{[Console]::WriteLine('held');[Console]::ReadLine()}finally{$f.Dispose()}"],
    {cwd:p.cwd, env:{...p.env, HELD_FILE:p.file(name)}, windowsHide:true, timeout:30000});
  const closed = once(child,'close');
  try {
    const ready = await Promise.race([once(child.stdout,'data'), closed]);
    if (String(ready[0]).trim() !== 'held') throw Error('could not hold '+name);
    return await body();
  } finally {
    child.stdin.end('\r\n');
    await closed;
  }
}
const posix = file => file.replaceAll('\\', '/');
export const plugin = name => posix(join(root, 'plugins', name, name + '.mjs'));
const bridge = posix(join(root, 'adapters', 'pi'));
const node = process.execPath;
const toml = x => Array.isArray(x) ? '[' + x.map(toml).join(',') + ']' :
  typeof x === 'object' ? '{' + Object.entries(x).map(([k,v]) => k+' = '+toml(v)).join(',') + '}' : JSON.stringify(x);

function config({steps = [{say:'Ready'}], pi, habit, mask, rules, checks = [],
                 allow = ['file.*']} = {}) {
  let command = ['node','--permission','--allow-fs-read='+bridge,bridge+'/loop-pi.mjs'];
  for (const [name,on] of [['mask',mask],['habit',habit]]) if (on) {
    command = ['node','--permission','--allow-child-process','--allow-fs-read=*',
      ...(name === 'habit' ? ['--allow-fs-write=*'] : []),plugin(name),'--', ...command];
  }
  const external = pi || habit || mask;
  const loop = habit ? 'habit' : mask ? 'mask' : external ? 'pi' : 'scripted';
  const rc = external ? {provider:'faux', script:pi || [{say:'Ready'}]} : {steps};
  if (mask && mask !== true) rc.mask = mask;
  return [
    'tools = ["file.read","file.write","file.edit","file.search","file.list","shell"]',
    'allow = '+toml(allow), 'checks = '+toml(checks),
    '[loop]', 'use = "loop.'+loop+'"', external && 'command = '+toml(command), 'config = '+toml(rc),
    '[policy]', rules ? 'use = "policy.house-rules"' : 'use = "policy.ask"',
    rules && 'command = '+toml(['node','--permission','--allow-fs-read=*',plugin('house-rules')]),
    rules && 'config = '+toml({rules}),
    '[store]', 'use = "store.sqlite"', 'config = {path = ".harewire/log.db"}',
    '[snapshot]', 'use = "snapshot.local"', 'config = {path = ".harewire/snap.db"}',
  ].filter(Boolean).join('\r\n')+'\r\n';
}

export function project(label, compact = false) {
  const base = mkdtempSync(join(work, label+(compact ? '-' : ' ')));
  const cwd = join(base, compact ? 'Books' : 'Bøker æøå');
  const profile = join(base,'profile');
  for (const dir of [cwd, profile]) mkdirSync(dir);
  // Harewire forwards LOCALAPPDATA to habit, but filters out HAREWIRE_HOME.
  const env = { ...process.env, HAREWIRE_HOME:join(root,'.home'), LOCALAPPDATA:profile,
    PATH:dirname(node)+';'+process.env.PATH };
  const file = name => join(cwd, name);
  function put(name, data) {
    mkdirSync(dirname(file(name)), {recursive:true});
    writeFileSync(file(name),data);
  }
  function run(bin, ...args) {
    const start = performance.now();
    const r = spawnSync(bin,args,{cwd,env,encoding:'utf8',timeout:60000,windowsHide:true,maxBuffer:16*1024*1024});
    if (r.error) throw r.error;
    return {code:r.status, ms:Math.round(performance.now()-start), out:r.stdout, err:r.stderr};
  }
  function events() {
    const db = new DatabaseSync(file('.harewire/log.db'), {readOnly:true});
    try {
      return db.prepare("select run,kind,data from events where run != 'project' order by ts,run,seq").all()
        .map(e=>({...e,data:JSON.parse(e.data)}));
    } finally { db.close(); }
  }
  return {cwd,env,profile,file,put,run,events, get:name=>readFileSync(file(name),'utf8'),
    setup:opts=>put('harewire.toml',config(opts)), hw:(...args)=>run(exe,...args,'--trust'),
    cli:(name,...args)=>run(node,plugin(name),...args)};
}
