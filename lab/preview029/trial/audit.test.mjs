import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, rmdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

test('audit isolates the repository and sees only committed WAL rows', t => {
  const dir = mkdtempSync(join(tmpdir(), 'agentos-audit-'));
  const file = join(dir, 'fixture.db');
  const db = new DatabaseSync(file);
  t.after(() => {
    db.close();
    for (const suffix of ['', '-wal', '-shm']) rmSync(file + suffix, { force: true });
    rmdirSync(dir);
  });
  db.exec(`
    PRAGMA journal_mode=WAL;
    PRAGMA wal_autocheckpoint=0;
    CREATE TABLE user(id INTEGER PRIMARY KEY, name TEXT, passwd TEXT);
    CREATE TABLE repository(id INTEGER PRIMARY KEY, owner_id INTEGER, name TEXT);
    CREATE TABLE issue(id INTEGER PRIMARY KEY, repo_id INTEGER, "index" INTEGER,
      poster_id INTEGER, title TEXT, content TEXT, is_closed INTEGER, is_pull INTEGER);
    INSERT INTO user VALUES(1, 'Team', 'never-emit'), (2, 'Author', 'never-emit');
    INSERT INTO repository VALUES(11,1,'Trial'), (12,2,'Trial'), (13,1,'Other');
    PRAGMA wal_checkpoint(TRUNCATE);
    INSERT INTO issue VALUES
      (101,11,1,2,'测试','op-012',0,0), (102,11,2,1,'Review','',1,1),
      (103,12,1,2,'never-emit','',0,0), (104,13,1,2,'never-emit','',0,0);
    BEGIN IMMEDIATE;
    INSERT INTO issue VALUES(105,11,3,2,'never-emit','',0,0);
  `);
  const run = (owner='Team', repo='Trial', success=true) => {
    const cli = fileURLToPath(new URL('./audit.mjs', import.meta.url));
    const { status, stdout, stderr } = spawnSync(process.execPath,
      ['--no-warnings', cli, file, owner, repo], { encoding: 'utf8' });
    assert.doesNotMatch(stdout + stderr, /never-emit/);
    assert.equal(status, success ? 0 : 1, stderr);
    if (!success) return assert.equal(stdout, '');
    return JSON.parse(stdout);
  };
  const snapshot = () => [readFileSync(file), readFileSync(file + '-wal')];
  const before = snapshot();
  assert.deepEqual(run('team', 'trial'), {
    owner:'Team', repo:'Trial', repoId:11, readOnly:true,
    issues:[
      { id:101, index:1, title:'测试', body:'op-012', poster:'Author', closed:false, isPull:false, repoId:11 },
      { id:102, index:2, title:'Review', body:'', poster:'Team', closed:true, isPull:true, repoId:11 },
    ],
  });
  run('Team', 'Missing', false);
  run("Team' OR 1=1 --", 'Trial', false);
  assert.deepEqual(snapshot(), before);
  db.exec('ROLLBACK; UPDATE issue SET poster_id=999 WHERE id=101');
  run('Team', 'Trial', false);
  db.exec('UPDATE issue SET poster_id=2, "index"=2 WHERE id=101');
  run('Team', 'Trial', false);
});
