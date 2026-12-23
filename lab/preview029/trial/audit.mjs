import { statSync } from 'node:fs';
import { isAbsolute } from 'node:path';
import { DatabaseSync } from 'node:sqlite';

function requireValid(ok, reason = 'Inconsistent issue data') {
  if (!ok) throw new Error(reason);
}

const validId = value => Number.isSafeInteger(value) && value > 0;
const validFlag = value => value === 0 || value === 1;

function audit(file, owner, repo) {
  // Open the live SQLite file normally. An immutable URI or a copy of just
  // the main file could miss committed rows still in the WAL.
  const db = new DatabaseSync(file, { readOnly: true, timeout: 3000 });
  try {
    db.enableDefensive(true);
    db.exec('PRAGMA query_only = ON; PRAGMA trusted_schema = OFF; BEGIN');
    requireValid(db.prepare('PRAGMA query_only').get().query_only === 1, 'Read-only check failed');
    const matches = db.prepare(`
      SELECT r.id AS repoId, u.name AS owner, r.name AS repo
      FROM "repository" r JOIN "user" u ON u.id = r.owner_id
      WHERE u.name = ? COLLATE NOCASE AND r.name = ? COLLATE NOCASE
      LIMIT 2
    `).all(owner, repo);
    requireValid(matches.length === 1 && validId(matches[0].repoId),
      'Repository not found or ambiguous');
    const target = matches[0];
    const columns = db.prepare('PRAGMA table_info("issue")').all().map(c => c.name);
    const index = ['index', 'issue_index'].filter(name => columns.includes(name));
    requireValid(index.length === 1, 'Unsupported issue index schema');
    const title = ['name', 'title'].filter(name => columns.includes(name));
    requireValid(title.length === 1, 'Unsupported issue title schema');
    // Keep orphaned rows visible. Both interpolated column names are allowlisted.
    const rows = db.prepare(`
      SELECT i.id, i."${index[0]}" AS "index", i."${title[0]}" AS title, i.content AS body,
             p.name AS poster, i.is_closed AS closed, i.is_pull AS isPull, i.repo_id AS repoId
      FROM "issue" i LEFT JOIN "user" p ON p.id = i.poster_id
      WHERE i.repo_id = ?
      ORDER BY i."${index[0]}", i.id
    `).all(target.repoId);
    const ids = new Set();
    const indices = new Set();
    const issues = rows.map(row => {
      requireValid(row.repoId === target.repoId && validId(row.id) && validId(row.index) &&
        !ids.has(row.id) && !indices.has(row.index) &&
        typeof row.title === 'string' && typeof row.body === 'string' &&
        typeof row.poster === 'string' && row.poster.length > 0 &&
        validFlag(row.closed) && validFlag(row.isPull));
      ids.add(row.id);
      indices.add(row.index);
      return { ...row, closed: Boolean(row.closed), isPull: Boolean(row.isPull) };
    });
    db.exec('ROLLBACK');
    return { owner: target.owner, repo: target.repo, repoId: target.repoId, issues, readOnly: true };
  } finally {
    db.close();
  }
}

try {
  const [file, owner, repo] = process.argv.slice(2);
  requireValid(process.argv.length === 5 && isAbsolute(file) && !/^[\\/]{2}/.test(file) &&
    owner.trim() && repo.trim() && statSync(file).isFile(),
    'Usage: node audit.mjs <absolute-local-db-file> <owner> <repo>');
  process.stdout.write(JSON.stringify(audit(file, owner, repo)) + '\n');
} catch (error) {
  // Do not forward SQLite diagnostics containing paths or arbitrary DB text.
  console.error(error.code ? 'Unable to read SQLite snapshot' : error.message);
  process.exitCode = 1;
}
