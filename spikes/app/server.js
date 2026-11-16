// Spike test app: static frontend + JSON API with seeded secrets. `--static` disables the API (offline replay).
const http = require('http'), fs = require('fs'), path = require('path');
const port = +process.argv[2] || 4417, staticOnly = process.argv.includes('--static');
const S = require('./seeds.json');
let apiHits = 0, blobHits = 0, lastApi = ''; // lastApi: what the most recent API request was, for tests that expect none
const items = [{ id: 1, name: 'Alpha' }, { id: 2, name: 'Beta' }];
const pub = process.env.TF_PUBLIC || path.join(__dirname, 'public'); // TF_PUBLIC: another frontend, for replay tests
const types = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript' };
const json = (res, code, obj, h = {}) => { res.writeHead(code, { 'content-type': 'application/json', 'cache-control': 'no-store', ...h }); res.end(JSON.stringify(obj)); };

function api(req, res, u, p, body) {
  const q = u.searchParams;
  if (p === '/api/login' && req.method === 'POST') {
    let b = {}; try { b = JSON.parse(body); } catch {}
    if (b.password !== S.password) return json(res, 401, { error: 'bad credentials' });
    return json(res, 200, { token: S.token, refreshToken: S.refresh, apiKey: S.apikey, user: { name: b.username } },
      { 'set-cookie': [`sid=${S.sid}; HttpOnly; Path=/`, 'theme=dark; Path=/'], 'x-csrf-token': S.csrf });
  }
  if (p === '/api/items' && req.method === 'GET') {
    if (req.headers.authorization !== 'Bearer ' + S.token) return json(res, 401, { error: 'no token' });
    return json(res, 200, { items });
  }
  if (p === '/api/items' && req.method === 'POST') {
    let b = {}; try { b = JSON.parse(body); } catch {}
    const it = { id: 1000 + Math.floor(Math.random() * 9000), name: b.name };
    items.push(it);
    return json(res, 201, { ...it, createdAt: new Date().toISOString() });
  }
  const m = p.match(/^\/api\/items\/(\d+)$/);
  if (m) {
    if (q.get('api_key') !== S.apikey) return json(res, 403, { error: 'bad key' });
    const it = items.find(i => i.id === +m[1]);
    return it ? json(res, 200, { ...it, detail: 'detail for ' + it.name }) : json(res, 404, {});
  }
  if (p === '/api/slow') return setTimeout(() => json(res, 200, { ok: true }), 300);
  if (p === '/api/ping') return json(res, 200, { t: Date.now() });
  if (p === '/api/blob') { blobHits++; return json(res, 200, { i: +q.get('i'), pad: 'x'.repeat(+q.get('size') || 1000) }); }
  if (p === '/api/echo') return json(res, 200, { note: `session ${S.sid} active`, debug: Buffer.from(S.token).toString('base64'), ref: `/cb?access_token=${S.refresh}` });
  if (p === '/api/redirect') { res.writeHead(302, { location: '/api/echo?cause=misc&via=redirect' }); return res.end(); }
  if (p === '/api/nocontent') { res.writeHead(204); return res.end(); }
  if (p === '/api/big') return json(res, 200, { pad: 'y'.repeat(3 * 1024 * 1024) });
  if (p === '/api/bin') { res.writeHead(200, { 'content-type': 'application/octet-stream' }); return res.end(require('crypto').randomBytes(10240)); }
  // Added for the production test suite (increment 5).
  if (p === '/api/stall') { res.writeHead(200, { 'content-type': 'application/json' }); res.write('{"partial":'); if (q.get('ms')) setTimeout(() => res.end('1}'), +q.get('ms')); return; } // never ends unless ?ms= is given
  if (p === '/api/sse') {
    res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-store' });
    let n = 0;
    const send = () => { res.write(`data: {"n":${n},"sent":${Date.now()}}\n\n`); if (++n < 5) setTimeout(send, 100); else res.end(); };
    return send();
  }
  if (p === '/api/ndjson') {
    res.writeHead(200, { 'content-type': 'application/x-ndjson', 'cache-control': 'no-store' });
    let n = 0;
    const send = () => { res.write(`{"n":${n},"sent":${Date.now()}}\n`); if (++n < 5) setTimeout(send, 100); else res.end(); };
    return send();
  }
  if (p === '/api/download') { // a file download with a declared length, sent 1 MB at a time
    const mb = +q.get('mb') || 10, chunk = Buffer.alloc(1048576, 1);
    res.writeHead(200, { 'content-type': 'application/octet-stream', 'content-length': mb * 1048576, 'content-disposition': 'attachment; filename="big.bin"' });
    let i = 0;
    const send = () => { if (i++ >= mb) return res.end(); res.write(chunk); setTimeout(send, 5); };
    return send();
  }
  if (p === '/api/token') return json(res, 200, { id: require('crypto').randomUUID() }); // a fresh unlabelled random value per call
  if (p === '/api/reflect') return json(res, 200, { youSent: body });
  json(res, 404, { error: 'unknown' });
}

const handler = (req, res) => {
  const u = new URL(req.url, 'http://x'), p = u.pathname;
  if (p === '/__hits') return json(res, 200, { apiHits, blobHits, lastApi });
  if (p === '/__redirect') { res.writeHead(302, { location: u.searchParams.get('to') }); return res.end(); } // a frontend server that redirects, for replay tests
  if (p.startsWith('/api/')) {
    apiHits++;
    lastApi = `${req.method} ${p} from ${req.headers['user-agent'] || '?'} referer ${req.headers.referer || '-'}`;
    if (staticOnly) return json(res, 503, { error: 'api disabled' });
    let body = ''; req.on('data', c => body += c); req.on('end', () => api(req, res, u, p, body));
    return;
  }
  const f = path.join(pub, p === '/' ? 'index.html' : p);
  if (!f.startsWith(pub)) { res.writeHead(403); return res.end(); }
  fs.readFile(f, (e, d) => {
    if (e) { res.writeHead(404); return res.end('not found'); }
    res.writeHead(200, { 'content-type': types[path.extname(f)] || 'text/plain', 'cache-control': 'no-store' }); res.end(d);
  });
};
// Minimal WebSocket endpoint: completes the handshake and sends one text frame.
const upgrade = (req, socket) => {
  const accept = require('crypto').createHash('sha1').update(req.headers['sec-websocket-key'] + '258EAFA5-E914-47DA-95CA-C5AB0DC85B11').digest('base64');
  socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`);
  const msg = Buffer.from('hello from ws');
  socket.write(Buffer.concat([Buffer.from([0x81, msg.length]), msg]));
  socket.on('error', () => {});
};
for (const host of ['127.0.0.1', '::1']) http.createServer(handler).on('upgrade', upgrade).on('error', () => {}).listen(port, host);
