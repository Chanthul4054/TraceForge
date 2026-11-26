// T1 reset: node seed.mjs <db-file>. Run only while the app is stopped. Recreates the app's own table
// (src/persistence/sqlite.js) and inserts the two seeded rows with fixed ids, in order, as the app stores them (0/1).
import { DatabaseSync } from 'node:sqlite';
import fs from 'node:fs';
const db = process.argv[2];
if (!db) throw new Error('usage: node seed.mjs <db-file>');
for (const f of [db, `${db}-journal`, `${db}-wal`, `${db}-shm`]) fs.rmSync(f, { force: true });
const d = new DatabaseSync(db);
d.exec('CREATE TABLE IF NOT EXISTS todo_items (id varchar(36), name varchar(255), completed boolean)');
const add = d.prepare('INSERT INTO todo_items (id, name, completed) VALUES (?, ?, ?)');
add.run('00000000-0000-4000-8000-000000000001', 'Buy milk', 0);
add.run('00000000-0000-4000-8000-000000000002', 'Walk the dog', 0);
console.log(JSON.stringify(d.prepare('SELECT rowid, id, name, completed FROM todo_items ORDER BY rowid').all()));
d.close();
