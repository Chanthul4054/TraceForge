const $ = t => document.querySelector(`[data-testid=${t}]`);
const out = t => { $('out').textContent = t; };
const ss = sessionStorage;
const api = (p, opt = {}) => fetch(p, { ...opt, headers: { 'content-type': 'application/json',
  ...(ss.tok ? { authorization: 'Bearer ' + ss.tok } : {}), ...(ss.csrf ? { 'x-csrf-token': ss.csrf } : {}) } });
const on = (t, f) => { const e = $(t); if (e) e.onclick = f; };

on('signin', async () => {
  const r = await api('/api/login?cause=signin', { method: 'POST', body: JSON.stringify({ username: username.value, password: password.value }) });
  if (!r.ok) return out('login failed ' + r.status);
  const j = await r.json(); ss.tok = j.token; ss.key = j.apiKey; ss.csrf = r.headers.get('x-csrf-token');
  out(`Signed in as ${j.user.name} · bucket ${Math.floor(Date.now() / 10000)}`);
});
const list = async cause => (await (await api(`/api/items?cause=${cause}&_=${Date.now()}`)).json()).items;
on('load', async () => { const it = await list('load'); out(`${it.length} items: ${it.map(i => i.name).join(', ')}`); });
on('add', async () => {
  const r = await api('/api/items?cause=add', { method: 'POST', body: JSON.stringify({ name: item.value, clientId: crypto.randomUUID(), ts: Date.now() }) });
  const j = await r.json();
  const d = await (await api(`/api/items/${j.id}?cause=add&api_key=${encodeURIComponent(ss.key)}`)).json();
  const it = await list('add');
  out(`Added ${d.name} #${j.id} at ${j.createdAt}; now ${it.length} items`);
});
on('slow', () => setTimeout(async () => { await api('/api/slow?cause=slow'); out('slow done'); }, 1200));
const sizes = [1000, 5000, 20000, 200000];
const blob = (i, cause) => api(`/api/blob?cause=${cause}&i=${i}&size=${window.__burstSize || sizes[i % 4]}`);
on('burst', async () => {
  window.__burstMs = undefined; const t = performance.now();
  await Promise.all(Array.from({ length: 40 }, (_, i) => blob(i, 'burst').then(r => r.text())));
  window.__burstMs = performance.now() - t; out('burst ok 40');
});
on('burstnav', () => { for (let i = 0; i < 20; i++) blob(i, 'burstnav'); location.href = '/page2.html'; });
on('misc', async () => {
  for (const p of ['redirect', 'nocontent', 'big', 'bin']) await (await api(`/api/${p}?cause=misc`)).arrayBuffer();
  out('misc ok');
});
on('echo', async () => { const j = await (await api('/api/echo?cause=echo')).json(); out('echo: ' + j.note); });
if ($('signin')) setInterval(() => fetch('/api/ping').catch(() => {}), 1000);
