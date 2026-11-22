// A plain file server for someone else's frontend build, as a user would supply one for replay.
// Usage: node static.js <dir> <port>. Unknown paths asked for as a page get index.html (single-page apps).
// It has no API. Everything that is not a GET for a file or a page is counted as unexpected and remembered:
// GET /__hits -> { files, pages, unexpected, last }.
const http = require('http'), fs = require('fs'), path = require('path');
const root = path.resolve(process.argv[2]), port = +process.argv[3];
const types = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png', '.ico': 'image/x-icon', '.map': 'application/json', '.txt': 'text/plain' };
let files = 0, pages = 0, unexpected = 0;
const last = [];
const handler = (req, res) => {
  const p = decodeURIComponent(new URL(req.url, 'http://x').pathname);
  if (p === '/__hits') { res.writeHead(200, { 'content-type': 'application/json' }); return res.end(JSON.stringify({ files, pages, unexpected, last })); }
  const f = path.join(root, p);
  const isFile = f.startsWith(root) && fs.existsSync(f) && fs.statSync(f).isFile();
  const isPage = req.method === 'GET' && (req.headers['sec-fetch-mode'] === 'navigate' || (req.headers.accept || '').startsWith('text/html'));
  if (req.method === 'GET' && isFile) { files++; res.writeHead(200, { 'content-type': types[path.extname(f)] || 'application/octet-stream', 'cache-control': 'no-store' }); return fs.createReadStream(f).pipe(res); }
  if (isPage) { pages++; res.writeHead(200, { 'content-type': types['.html'], 'cache-control': 'no-store' }); return fs.createReadStream(path.join(root, 'index.html')).pipe(res); }
  unexpected++;
  last.push(`${req.method} ${p} mode=${req.headers['sec-fetch-mode'] || '-'} dest=${req.headers['sec-fetch-dest'] || '-'} origin=${req.headers.origin || '-'}`);
  if (last.length > 20) last.shift();
  res.writeHead(404); res.end('not found');
};
for (const host of ['127.0.0.1', '::1']) http.createServer(handler).on('error', () => {}).listen(port, host);
