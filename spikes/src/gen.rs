//! Reads a recorded session from disk (redacted data only) and produces attribution, fixtures and a Playwright test.
use crate::redact::unpct;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub fn load(path: &Path) -> (Vec<Value>, usize) {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut bad = 0;
    let recs = text.lines().filter_map(|l| serde_json::from_str(l).map_err(|_| bad += 1).ok()).collect();
    (recs, bad)
}

/// (path, query pairs) of a URL.
pub fn split_url(url: &str) -> (String, Vec<(String, String)>) {
    let rest = url.split_once("://").map(|x| x.1).unwrap_or(url);
    let rest = &rest[rest.find('/').unwrap_or(rest.len())..];
    let rest = rest.split('#').next().unwrap_or("");
    let (path, q) = rest.split_once('?').unwrap_or((rest, ""));
    let query = q.split('&').filter(|s| !s.is_empty()).map(|kv| { let (k, v) = kv.split_once('=').unwrap_or((kv, "")); (unpct(k), unpct(v)) }).collect();
    (path.to_string(), query)
}

fn is_api(r: &Value) -> bool {
    r["kind"] == "exchange" && (r["type"] == "Fetch" || r["type"] == "XHR")
}

/// Attribute each API exchange to an action, or mark it background / page_load / uncorrelated.
/// Rule (spike): polling endpoints are background; otherwise the most recent action within 10 s.
pub fn attribute(recs: &mut [Value]) -> Value {
    let actions: Vec<(usize, f64)> = recs.iter().enumerate().filter(|(_, r)| r["kind"] == "action").map(|(i, r)| (i, r["wall_ms"].as_f64().unwrap_or(0.0))).collect();
    let mut times: HashMap<String, Vec<f64>> = HashMap::new();
    for r in recs.iter().filter(|r| is_api(r)) {
        times.entry(format!("{} {}", r["method"].as_str().unwrap_or(""), split_url(r["url"].as_str().unwrap_or("")).0)).or_default().push(r["wall_ms"].as_f64().unwrap_or(0.0));
    }
    let background: HashSet<String> = times.into_iter().filter(|(_, t)| {
        if t.len() < 4 { return false; }
        let mut gaps: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
        gaps.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let med = gaps[gaps.len() / 2];
        med >= 500.0 && gaps.iter().all(|g| (g / med) > 0.6 && (g / med) < 1.6)
    }).map(|(k, _)| k).collect();

    let (mut labelled, mut correct, mut counts, mut wrong) = (0, 0, HashMap::<&str, usize>::new(), Vec::new());
    for i in 0..recs.len() {
        if !is_api(&recs[i]) { continue; }
        let url = recs[i]["url"].as_str().unwrap_or("").to_string();
        let (path, query) = split_url(&url);
        let wall = recs[i]["wall_ms"].as_f64().unwrap_or(0.0);
        let key = format!("{} {}", recs[i]["method"].as_str().unwrap_or(""), path);
        let prev = actions.iter().rev().find(|(_, w)| *w <= wall + 2.0);
        let (kind, idx) = if background.contains(&key) { ("background", None) } else {
            match prev { None => ("page_load", None), Some((_, w)) if wall - w > 10_000.0 => ("uncorrelated", None), Some((a, _)) => ("action", Some(*a)) }
        };
        *counts.entry(kind).or_default() += 1;
        recs[i]["cause"] = json!({"kind": kind, "action": idx});
        // Ground truth: the test app labels every request with the button that caused it.
        if let Some((_, truth)) = query.iter().find(|(k, _)| k == "cause") {
            labelled += 1;
            let got = idx.and_then(|a| recs[a]["locators"].as_array().and_then(|l| l.iter().find(|x| x["kind"] == "testid")).and_then(|x| x["value"].as_str()).map(String::from));
            if got.as_deref() == Some(truth.as_str()) { correct += 1 } else { wrong.push(json!({"request": format!("{key}"), "caused_by": truth, "attributed_to": got.unwrap_or(kind.into())})); }
        }
    }
    json!({"labelled_requests": labelled, "correct": correct, "wrong": wrong, "counts": counts})
}

fn volatile(s: &str) -> bool {
    thread_local!(static RE: Regex = Regex::new(r"^(\d{10}|\d{13}|[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}|\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d.*)$").unwrap());
    s.contains("{{secret:") || RE.with(|r| r.is_match(s))
}

/// Replace volatile / redacted leaves with "<*>" and return their dot paths.
fn mask(v: &mut Value, path: &str, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => for (k, x) in m.iter_mut() { mask(x, &if path.is_empty() { k.clone() } else { format!("{path}.{k}") }, out) },
        Value::Array(a) => for (i, x) in a.iter_mut().enumerate() { mask(x, &format!("{path}.{i}"), out) },
        Value::String(s) if volatile(s) => { *v = json!("<*>"); out.push(path.into()) }
        Value::Number(n) if volatile(&n.to_string()) => { *v = json!("<*>"); out.push(path.into()) }
        _ => {}
    }
}

/// The one function through which recorded strings reach generated code.
fn lit(s: &str) -> String {
    serde_json::to_string(s).unwrap().replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

fn locator(a: &Value) -> String {
    let all = a["locators"].as_array().cloned().unwrap_or_default();
    let pick = all.iter().find(|l| l["unique"] == true).or(all.first());
    match pick {
        Some(l) if l["kind"] == "testid" => format!("page.getByTestId({})", lit(l["value"].as_str().unwrap_or(""))),
        Some(l) if l["kind"] == "role" && ["button", "link", "textbox", "checkbox"].contains(&l["role"].as_str().unwrap_or("")) =>
            format!("page.getByRole({}, {{ name: {}, exact: true }})", lit(l["role"].as_str().unwrap()), lit(l["name"].as_str().unwrap_or(""))),
        Some(l) if l["kind"] == "label" => format!("page.getByLabel({}, {{ exact: true }})", lit(l["name"].as_str().unwrap_or(""))),
        Some(l) if l["kind"] == "css" => format!("page.locator({})", lit(l["value"].as_str().unwrap_or(""))),
        _ => "page.locator('NO_LOCATOR')".into(),
    }
}

/// Writes flow.fixtures.json and flow.spec.ts. `recs` must already be attributed. Returns a summary.
pub fn generate(recs: &[Value], out_dir: &Path) -> Result<Value, String> {
    let mut fixtures = Vec::new();
    let mut fx_of: HashMap<usize, (String, String)> = HashMap::new();
    for (i, r) in recs.iter().enumerate() {
        if !is_api(r) || r["body_state"] != "ok" || r["status"].as_i64().unwrap_or(0) == 0 { continue; }
        let (path, q) = split_url(r["url"].as_str().unwrap_or(""));
        let mut query = Value::Object(q.into_iter().map(|(k, v)| (k, Value::String(v))).collect::<Map<_, _>>());
        let (mut iq, mut ib) = (Vec::new(), Vec::new());
        mask(&mut query, "", &mut iq);
        let mut body = match r["req_body"].as_str() { None => Value::Null, Some(s) => serde_json::from_str(s).unwrap_or(Value::String(s.into())) };
        mask(&mut body, "", &mut ib);
        let method = r["method"].as_str().unwrap_or("").to_string();
        fx_of.insert(i, (method.clone(), path.clone()));
        fixtures.push(json!({"method": method, "path": path, "query": query, "ignoreQuery": iq, "body": body, "ignoreBody": ib,
            "status": r["status"], "contentType": r["res_headers"]["content-type"].as_str().unwrap_or("application/json"), "resBody": r["res_body"]}));
    }
    if fixtures.is_empty() { return Err("no API exchange with a captured body: nothing to replay".into()); }

    let mut ts = String::from("// GENERATED by the TraceForge spike. Do not edit.\nimport { test, expect } from '@playwright/test';\nimport { readFileSync } from 'fs';\nimport { join } from 'path';\nimport { install, waitApi } from './traceforge-routes';\n\nconst fixtures = JSON.parse(readFileSync(join(__dirname, 'flow.fixtures.json'), 'utf8'));\nconst clock = async (page: any, ms: number) => { if (!process.env.TF_NO_CLOCK) await page.clock.setFixedTime(new Date(ms)); };\n\ntest('recorded flow', async ({ page, baseURL }) => {\n  const tf = await install(page, fixtures, new URL(baseURL!).origin);\n");
    let (mut steps, mut started, mut asserts, mut waits_total, mut no_locator) = (0, false, 0, 0, 0);
    let mut i = 0;
    while i < recs.len() {
        let r = &recs[i];
        let wall = r["wall_ms"].as_f64().unwrap_or(0.0) as u64;
        if r["kind"] == "nav" && !started {
            started = true;
            let (path, _) = split_url(r["url"].as_str().unwrap_or("/"));
            ts += &format!("  await clock(page, {wall});\n  await page.goto({});\n", lit(&path));
        } else if r["kind"] == "action" {
            steps += 1;
            let loc = locator(r);
            if loc.contains("NO_LOCATOR") { no_locator += 1; }
            let act = if r["type"] == "fill" {
                if r["secret"] == true {
                    let name: String = r["name"].as_str().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
                    format!("{loc}.fill(process.env.TF_SECRET_{name} ?? 'tf-placeholder')")
                } else { format!("{loc}.fill({})", lit(r["value"].as_str().unwrap_or(""))) }
            } else { format!("{loc}.click()") };
            let mut waits: Vec<(String, String)> = Vec::new();
            for (j, x) in recs.iter().enumerate() {
                if x["cause"]["action"].as_u64() == Some(i as u64) { if let Some(k) = fx_of.get(&j) { if !waits.contains(k) { waits.push(k.clone()); } } }
            }
            waits_total += waits.len();
            ts += &format!("  await test.step({}, async () => {{\n    await clock(page, {wall});\n", lit(&format!("{} {} {}", steps, r["type"].as_str().unwrap_or(""), loc)));
            if waits.is_empty() { ts += &format!("    await {act};\n"); } else {
                ts += "    await Promise.all([\n";
                for (m, p) in &waits { ts += &format!("      waitApi(page, {}, {}),\n", lit(m), lit(p)); }
                ts += &format!("      {act},\n    ]);\n");
            }
            // The text snapshot taken after this step (if any) becomes its assertion.
            if let Some(a) = recs[i + 1..].iter().take_while(|x| x["kind"] != "action").find(|x| x["kind"] == "assert") {
                asserts += 1;
                ts += &format!("    await expect(page.getByTestId({})).toHaveText({});\n", lit(a["testid"].as_str().unwrap_or("")), lit(a["text"].as_str().unwrap_or("")));
            }
            ts += "  });\n";
        }
        i += 1;
    }
    ts += "  expect(tf.unmatched).toEqual([]);\n});\n";
    if !started || steps == 0 { return Err("recording has no navigation or no actions: no test generated".into()); }
    if no_locator > 0 { return Err(format!("{no_locator} step(s) have no usable locator: refusing to emit a test that cannot work")); }
    std::fs::write(out_dir.join("flow.fixtures.json"), serde_json::to_string_pretty(&fixtures).unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(out_dir.join("flow.spec.ts"), &ts).map_err(|e| e.to_string())?;
    Ok(json!({"steps": steps, "fixtures": fixtures.len(), "response_waits": waits_total, "text_assertions": asserts}))
}
