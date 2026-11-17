//! Re-confirm on change (DAY5.md, stage 1): what re-checking a check ahead costs on the page's thread when the
//! page changes under a resting pointer. Budget, written before this was measured: every batch under 2 ms, the
//! maximum and not a median, on 50, 300 and 3,000 look-alike rows, for structure-only selectors.
mod common;
use common::{assert_handlers_within_budget, Session};
use serde_json::Value;
use tf_capture::testkit::Server;
use tf_model::*;

const BUDGET_MS: f64 = 2.0;

fn rows(n: usize, label: &str) -> String {
    format!("Array.from({{length: {n}}}, (_, i) => `<tr><td>Row ${{i}}</td><td><button>{label}</button></td></tr>`).join('')")
}

/// Hover the element `el` (a JS expression) and wait for its check ahead.
async fn hover(s: &Session, el: &str) {
    let at = s.page.eval(&format!("(() => {{ const e = {el}; e.scrollIntoView({{block: 'center'}}); const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; }})()")).await;
    s.page.hover_at(at[0].as_f64().unwrap(), at[1].as_f64().unwrap()).await;
}

async fn batches(s: &Session) -> Vec<Value> {
    s.page.eval_recorder("globalThis.__tfReconfirmLog.splice(0)").await.and_then(|v| v.as_array().cloned()).unwrap_or_default()
}

fn ms(b: &[Value]) -> Vec<f64> {
    let mut v: Vec<f64> = b.iter().map(|b| b["ms"].as_f64().unwrap()).collect();
    v.sort_by(f64::total_cmp);
    v
}

fn summary(v: &[f64]) -> String {
    if v.is_empty() { return "no batches".into(); }
    format!("{} batches; median {:.2} ms, max {:.2} ms", v.len(), v[v.len() / 2], v[v.len() - 1])
}

/// Situation 1: a row's button under the pointer is "pressed" twenty times (child in, class changed, child out),
/// then really clicked. Situation 2: a button outside the table under the pointer while the table is drawn again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "stage 1 measurement; on 2026-11-17 the budget was NOT met (3,000 rows: 26 ms median, 42 ms max), so re-confirm stays off (DAY5.md)"]
async fn reconfirm_cost_on_look_alike_rows_is_within_budget() {
    let server = Server::start(4564);
    let mut over = Vec::new();
    for n in [50, 300, 3000] {
        let s = Session::start("reconfirm-rows", &server).await;
        s.page.eval_recorder("globalThis.__tfReconfirm = 'structural'").await;
        s.page.eval(&format!("(() => {{ document.body.innerHTML = '<button data-test=\"refresh\">Refresh</button><table>' + {} + '</table>'; window.__target = document.querySelectorAll('td button')[{}]; return 1; }})()", rows(n, "Delete"), n / 2)).await;

        hover(&s, "window.__target").await;
        for i in 0..20 {
            for step in ["t.appendChild(Object.assign(document.createElement('span'), {className: 'ripple'}))", "t.className = 'pressed-' + i", "t.lastChild.remove()"] {
                s.page.eval(&format!("(() => {{ const t = window.__target, i = {i}; {step}; return 1; }})()")).await;
            }
        }
        let pressed = batches(&s).await;
        let at = s.page.eval("(() => { const r = window.__target.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()").await;
        s.page.press_at(at[0].as_f64().unwrap(), at[1].as_f64().unwrap()).await;
        let clicked = s.actions(1).await.pop().unwrap();

        hover(&s, "document.querySelector('[data-test=refresh]')").await;
        batches(&s).await; // the hover itself
        for _ in 0..10 {
            s.page.eval(&format!("(() => {{ document.querySelector('table').innerHTML = {}; return 1; }})()", rows(n, "Delete"))).await;
        }
        let redrawn = batches(&s).await;
        let (_, stats) = s.end().await;

        println!("{n:>5} rows, pressed 20 times:   {}", summary(&ms(&pressed)));
        println!("{n:>5} rows, table drawn again: {}", summary(&ms(&redrawn)));
        println!("{n:>5} rows, then clicked:      {:?} {:?}", clicked.resolution, clicked.locator().map(|l| &l.code));
        assert_eq!(pressed.len(), 60, "{n} rows: one batch per change: {pressed:?}");
        assert!(pressed.iter().chain(&redrawn).all(|b| b["structural"] == true && b["held"] == 1), "{n} rows: every check still held: {pressed:?} {redrawn:?}");
        assert_eq!(redrawn.len(), 10);
        assert!(matches!(clicked.resolution, Resolution::Verified { when: ResolvedWhen::BeforeAction, .. }), "{n} rows: {:?}", clicked.resolution);
        assert_eq!(clicked.locator().unwrap().code, format!("locator('tr:nth-child({}) > td:nth-child(2) > button')", n / 2 + 1), "the locator must be this row's, not a look-alike's");
        assert_handlers_within_budget(&[clicked], &stats);
        for (what, b) in [("pressed", &pressed), ("redrawn", &redrawn)] {
            if let Some(&worst) = ms(b).last().filter(|&&m| m >= BUDGET_MS) { over.push(format!("{n} rows, {what}: {worst:.2} ms")); }
        }
    }
    assert!(over.is_empty(), "budget of {BUDGET_MS} ms per batch not met: {over:?}");
}

/// Stage 3 information only, no budget: the same press on rows whose buttons are told apart by name, so the
/// check ahead is a role selector. 'measure' re-checks it, records the cost and keeps nothing.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "stage 1 measurement, information for stage 3 (DAY5.md)"]
async fn reconfirm_cost_of_role_selectors_is_measured() {
    let server = Server::start(4565);
    for n in [50, 300, 3000] {
        let s = Session::start("reconfirm-roles", &server).await;
        s.page.eval_recorder("globalThis.__tfReconfirm = 'measure'").await;
        s.page.eval(&format!("(() => {{ document.body.innerHTML = '<table>' + {} + '</table>'; const b = document.querySelectorAll('button'); b.forEach((e, i) => e.textContent = 'Delete row ' + i); window.__target = b[{}]; window.__other = b[{}]; return 1; }})()", rows(n, "Delete"), n / 2, n / 2 + 1)).await;
        let mut all = Vec::new();
        for _ in 0..5 {
            hover(&s, "window.__other").await;
            hover(&s, "window.__target").await;
            batches(&s).await;
            s.page.eval("(() => { window.__target.appendChild(document.createElement('span')); return 1; })()").await;
            all.extend(batches(&s).await);
            s.page.eval("(() => { window.__target.lastChild.remove(); return 1; })()").await;
        }
        let (_, _) = s.end().await;
        println!("{n:>5} rows, role selector re-checked: {}", summary(&ms(&all)));
        assert!(!all.is_empty() && all.iter().all(|b| b["structural"] == false && b["held"] == 0), "{n} rows: {all:?}");
    }
}
