import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile, access } from 'node:fs/promises';
import { databases, filterDatabases } from '../data.js';
const root = new URL('../', import.meta.url);
test('all 37 data sources have unique names and filter categories', () => {
  assert.equal(databases.length, 37);
  assert.equal(new Set(databases.map(item => item.name)).size, 37);
  assert.equal(filterDatabases('', 'sql').length + filterDatabases('', 'other').length, 37);
});
test('search supports whitespace, case, aliases and category intersections', () => {
  assert.deepEqual(filterDatabases('  POSTGRES  ').map(item => item.name), ['PostgreSQL']);
  assert.deepEqual(filterDatabases('dameng').map(item => item.name), ['达梦']);
  assert.equal(filterDatabases('redis', 'sql').length, 0);
  assert.equal(filterDatabases('<script>').length, 0);
  assert.deepEqual(filterDatabases('cache').map(item => item.name), ['Caché']);
});
test('local page resources and fragment destinations exist', async () => {
  const html = await readFile(new URL('index.html', root), 'utf8');
  const ids = [...html.matchAll(/\bid="([^"]+)"/g)].map(match => match[1]);
  assert.equal(new Set(ids).size, ids.length, 'duplicate HTML ids');
  for (const match of html.matchAll(/href="#([^"]+)"/g)) assert.ok(ids.includes(match[1]), `missing anchor ${match[1]}`);
  for (const match of html.matchAll(/(?:src|href)="(\.\/[^"#]+)"/g)) await access(new URL(match[1], root));
  for (const icon of ['mysql', 'postgres', 'redis', 'mongodb', 'sqlite', 'duckdb', 'clickhouse', 'elasticsearch']) await access(new URL(`assets/databases/db-${icon}.svg`, root));
});
