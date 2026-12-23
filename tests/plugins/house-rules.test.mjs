import test from 'node:test';
import assert from 'node:assert/strict';
import { project, ok } from './lab.mjs';

// Compare the exact same search with the built-in policy. These queries have no protected results.
function compare(content, args) {
  const p = project('Copy desk');
  p.put('proof/final.txt', content);
  const steps = [{tool:'file.search', args}];
  p.setup({steps});
  const plain = ok(p.hw('Check the proof')).out;
  assert.match(plain, /^no match/);
  p.setup({steps, rules:['never read proof/']});
  const ruled = ok(p.hw('Check the proof')).out;
  assert.equal(ruled, plain);
}

test('R1 naming a folder in file.search does not make a nonmatch a match', () => {
  compare('OK\r\n', {path:'proof/', pattern:'TODO'});
});

test('R2 a final CRLF creates no extra blank line for file.search', () => {
  compare('OK\r\n', {files:'*.txt', pattern:'^$'});
});

test('R3 file.search skips files larger than four MiB', () => {
  compare(Buffer.alloc(4*1024*1024+1, 'x'), {files:'*.txt', pattern:'xxx'});
});

test('R4 a question mark takes exactly one character in a gitignore pattern', () => {
  const p = project('Issue numbers');
  p.put('issue1.txt','Numbered');
  p.put('issue.txt','Unnumbered');
  const judge = name => ok(p.cli('house-rules','try','never read issue?.txt','--','file.read',name)).out;
  assert.match(judge('issue1.txt'), /^refused/);
  assert.match(judge('issue.txt'), /^no rule against/);
});

test('R5 quoted workspace in the ordinary command list stays one path', () => {
  const p = project('Copy desk');
  p.put('src/a.txt','');
  // "try" only classifies this line from ordinary.txt. It never starts Docker.
  const command = 'docker run --rm -v "%cd%\\src:/app" node npm test';
  const reply = ok(p.cli('house-rules','try','never touch anything outside this folder','--','shell',command));
  assert.match(reply.out, /^no rule against/);
});
