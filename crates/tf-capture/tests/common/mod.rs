//! Shared by the capture test files: one recording session against the test app.
#![allow(dead_code)]
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tf_capture::browser::chrome_path;
use tf_capture::capture::{start, Handle, Options};
use tf_capture::network::{Captured, Stats};
use tf_capture::testkit::{temp_root, Page, Server};
use tf_model::*;
use tokio::task::JoinHandle;

pub type Log = Arc<Mutex<Vec<(Instant, Captured)>>>;

/// Several of these tests assert timings. Ten Chromes at once on one machine distort them,
/// so at most two sessions run at a time however many test threads there are.
pub static GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

pub struct Session {
    pub h: Handle,
    pub page: Page,
    pub log: Log,
    pub collector: JoinHandle<()>,
    pub _gate: tokio::sync::SemaphorePermit<'static>,
}

impl Session {
    pub async fn start(name: &str, server: &Server) -> Session {
        let _gate = GATE.acquire().await.unwrap();
        let mut h = start(Options { chrome: chrome_path().unwrap(), headless: true, url: server.url() + "/", profiles_root: temp_root(name), limits: Default::default() }).await.unwrap();
        let (_, closed) = tokio::sync::mpsc::channel(1);
        let mut events = std::mem::replace(&mut h.events, closed);
        let log: Log = Arc::default();
        let l = log.clone();
        let collector = tokio::spawn(async move {
            while let Some(c) = events.recv().await {
                l.lock().unwrap().push((Instant::now(), c));
            }
        });
        let page = Page { cdp: h.cdp.clone(), session: h.page.clone() };
        page.wait_for("location.pathname==='/' && document.readyState==='complete' && !!document.querySelector('[data-testid=out]')").await;
        page.wait_engine().await;
        Session { h, page, log, collector, _gate }
    }

    /// Wait until an event matching `pred` has been captured.
    pub async fn wait_event(&self, max: Duration, pred: impl Fn(&Event) -> bool) -> Option<(Instant, Captured)> {
        let start = Instant::now();
        loop {
            if let Some(hit) = self.log.lock().unwrap().iter().find(|(_, c)| pred(&c.event)).cloned() {
                return Some(hit);
            }
            if start.elapsed() > max {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    pub async fn end(mut self) -> (Vec<Captured>, Stats) {
        self.h.stop();
        self.collector.await.unwrap();
        let stats = self.h.finished().await;
        let log = self.log.lock().unwrap().iter().map(|(_, c)| c.clone()).collect();
        (log, stats)
    }

    /// Wait for a different document to finish loading after `trigger`.
    pub async fn after_new_document(&self, trigger: &str) {
        self.page.eval("window.__old = 1").await;
        self.page.eval(trigger).await;
        self.page.wait_for("!window.__old && document.readyState==='complete'").await;
        self.page.wait_engine().await;
    }
}
