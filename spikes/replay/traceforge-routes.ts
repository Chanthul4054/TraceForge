// Serves fetch/XHR from recorded fixtures. Unmatched API calls are aborted and reported; nothing reaches a backend.
import type { Page } from '@playwright/test';
type Fx = { method: string; path: string; query: any; ignoreQuery: string[]; body: any; ignoreBody: string[]; status: number; contentType: string; resBody: string | null };
const stable = (v: any): string => v === null || typeof v !== 'object' ? JSON.stringify(v)
  : Array.isArray(v) ? '[' + v.map(stable).join(',') + ']'
  : '{' + Object.keys(v).sort().map(k => JSON.stringify(k) + ':' + stable(v[k])).join(',') + '}';
function mask(v: any, paths: string[]) {
  if (v === null || typeof v !== 'object') return v;
  const c = structuredClone(v);
  for (const p of paths) {
    const ks = p.split('.'); let o = c;
    for (let i = 0; i < ks.length - 1 && o; i++) o = o[ks[i]];
    const last = ks[ks.length - 1];
    if (o && typeof o === 'object' && last in o) o[last] = '<*>';
  }
  return c;
}
const parse = (s: string | null) => { if (s == null) return null; try { return JSON.parse(s); } catch { return s; } };

export async function install(page: Page, fixtures: Fx[], origin: string) {
  const unmatched: string[] = [], served: Record<string, number> = {};
  await page.route('**/*', async route => {
    const req = route.request(), u = new URL(req.url()), type = req.resourceType();
    if (type !== 'fetch' && type !== 'xhr') return u.origin === origin ? route.continue() : route.abort('blockedbyclient');
    const query = Object.fromEntries(u.searchParams), body = parse(req.postData());
    const hits = fixtures.filter(f => f.method === req.method() && f.path === u.pathname
      && stable(mask(query, f.ignoreQuery)) === stable(f.query)
      && stable(mask(body, f.ignoreBody)) === stable(f.body));
    if (!hits.length) { unmatched.push(`${req.method()} ${u.pathname}${u.search} ${req.postData() ?? ''}`); return route.abort('failed'); }
    const key = `${req.method()} ${u.pathname} ${stable(hits[0].query)} ${stable(hits[0].body)}`;
    const f = hits[Math.min(served[key] ?? 0, hits.length - 1)];   // same call repeated: replay in recorded order
    served[key] = (served[key] ?? 0) + 1;
    await route.fulfill({ status: f.status, contentType: f.contentType || 'application/json', body: f.resBody ?? '' });
  });
  return { unmatched };
}
export const waitApi = (page: Page, method: string, path: string) =>
  page.waitForResponse(r => r.request().method() === method && new URL(r.url()).pathname === path);
