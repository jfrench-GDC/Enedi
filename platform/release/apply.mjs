// node apply.mjs <store sql> <node_modules folder's package.json>   DATABASE_URL in the environment.
// Runs the store's SQL in one transaction, and undoes all of it if a submission would change.
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
const pg = createRequire(process.argv[3])('pg');
const db = new pg.Client({ connectionString: process.env.DATABASE_URL });
await db.connect();
const held = async () => (await db.query(
  `select count(*)::int as n, md5(coalesce(string_agg(id::text || status || title || version, ',' order by id), '')) as sum
     from public.shop_submissions`)).rows[0];
try {
  await db.query('begin');
  await db.query("set local lock_timeout = '10s'");
  const before = await held();
  await db.query(readFileSync(process.argv[2], 'utf8'));
  const after = await held();
  if (before.n !== after.n || before.sum !== after.sum) throw new Error('a submission changed');
  const made = (await db.query(
    `select to_regclass('public.shop_catalog') is not null and to_regclass('public.shop_edits') is not null
       and exists (select 1 from information_schema.columns where table_schema = 'public'
         and table_name = 'shop_listings' and column_name = 'picture_id') as ok`)).rows[0].ok;
  if (!made) throw new Error('the new tables are missing');
  await db.query('commit');
  console.log(`SQL applied; ${after.n} submissions unchanged`);
} catch (err) {
  await db.query('rollback').catch(() => {});
  console.error('SQL not applied: ' + err.message);
  process.exitCode = 1;
} finally { await db.end(); }
