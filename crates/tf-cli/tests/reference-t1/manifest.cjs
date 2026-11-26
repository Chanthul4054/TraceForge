// node manifest.cjs <file-or-directory>: the SHA-256 of a file, or {name: sha256} for every entry of a directory.
const fs = require('fs'), path = require('path'), crypto = require('crypto');
const target = process.argv[2];
const sha = f => crypto.createHash('sha256').update(fs.readFileSync(f)).digest('hex');
if (!fs.statSync(target).isDirectory()) console.log(sha(target));
else console.log(JSON.stringify(Object.fromEntries(fs.readdirSync(target).sort().map(n => {
  const p = path.join(target, n);
  return [n, fs.statSync(p).isDirectory() ? 'directory' : sha(p)];
}))));
