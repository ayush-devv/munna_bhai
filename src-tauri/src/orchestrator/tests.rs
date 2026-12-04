use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use super::messages::OrchMsg;
use super::{spawn, Deps, OrchestratorHandle};
use crate::assist_mode::AssistMode;
use crate::capture::mock::MockCapturer;
use crate::capture::{CaptureError, CaptureTarget, RawFrame};
use crate::config::test_config;
use crate::ipc::mock::RecordingSink;
use crate::ipc::{RequestKind, UiEvent};
use crate::llm::mock::{MockLlm, Step};
use crate::llm::TokenEvent;
use crate::preprocess::hash::frame_key;
use crate::store::cache::AnswerCache;
use crate::store::db::DbHandle;

struct H {
    orch: OrchestratorHandle,
    ui: Arc<RecordingSink>,
    cap: Arc<MockCapturer>,
    llm: Arc<MockLlm>,
    cache: Arc<AnswerCache>,
}

fn frame(seed: u8) -> RawFrame {
    RawFrame::new(vec![seed; 4 * 64 * 32], 64, 32)
}

fn harness(scripts: Vec<Vec<Step>>, request_total_ms: u64) -> H {
    let mut cfg = test_config();
    cfg.timeouts.request_total_ms = request_total_ms;
    let ui = Arc::new(RecordingSink::default());
    let cap = Arc::new(MockCapturer::ok(frame(1)));
    let llm = Arc::new(MockLlm::new(scripts));
    let cache = Arc::new(AnswerCache::new(60));
    let orch = spawn(Deps {
        cfg: Arc::new(cfg),
        ui: ui.clone(),
        capturer: cap.clone(),
        llm: Some(llm.clone()),
        cache: cache.clone(),
        db: DbHandle::disabled(),
    });
    H {
        orch,
        ui,
        cap,
        llm,
        cache,
    }
}

impl H {
    fn send(&self, m: OrchMsg) {
        self.orch.tx.send(m).unwrap();
    }
    fn trigger(&self, verify: bool) {
        self.send(OrchMsg::Trigger {
            target: CaptureTarget::Display(None),
            mode: AssistMode::Default,
            verify,
        });
    }
    /// Waits until `pred` holds on the event log (or panics after 5 s).
    async fn wait(&self, what: &str, pred: impl Fn(&[UiEvent]) -> bool) -> Vec<UiEvent> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let evs = self.ui.events();
            if pred(&evs) {
                return evs;
            }
            if tokio::time::Instant::now() > deadline {
                panic!("timed out waiting for {what}; events: {evs:#?}");
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    async fn wait_done_count(&self, n: usize) -> Vec<UiEvent> {
        self.wait(&format!("{n} answer:done"), |e| dones(e).len() >= n)
            .await
    }
    async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

fn starts(evs: &[UiEvent]) -> Vec<(Uuid, RequestKind)> {
    evs.iter()
        .filter_map(|e| match e {
            UiEvent::RequestStart { req_id, kind, .. } => Some((*req_id, *kind)),
            _ => None,
        })
        .collect()
}

fn dones(evs: &[UiEvent]) -> Vec<(Uuid, bool)> {
    evs.iter()
        .filter_map(|e| match e {
            UiEvent::AnswerDone { req_id, cached, .. } => Some((*req_id, *cached)),
            _ => None,
        })
        .collect()
}

fn errors(evs: &[UiEvent]) -> Vec<(Uuid, String)> {
    evs.iter()
        .filter_map(|e| match e {
            UiEvent::AnswerError { req_id, kind, .. } => Some((*req_id, kind.clone())),
            _ => None,
        })
        .collect()
}

fn text_of(evs: &[UiEvent], id: Uuid) -> String {
    evs.iter()
        .filter_map(|e| match e {
            UiEvent::AnswerDelta { req_id, text } if *req_id == id => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn trigger_cancels_inflight() {
    let slow = vec![
        Step::Ev(TokenEvent::Start { model: "m".into() }),
        Step::Ev(TokenEvent::Delta("old".into())),
        Step::Sleep(Duration::from_secs(3)),
        Step::Ev(TokenEvent::Delta("late".into())),
        Step::Ev(TokenEvent::Done {
            usage: Default::default(),
            ttft_ms: 1,
            total_ms: 1,
        }),
    ];
    let h = harness(vec![slow, MockLlm::answer("new")], 20_000);
    h.trigger(false);
    let evs = h
        .wait("first delta", |e| {
            e.iter()
                .any(|x| matches!(x, UiEvent::AnswerDelta { text, .. } if text == "old"))
        })
        .await;
    let first = starts(&evs)[0].0;

    h.cap.set_frame(frame(2));
    h.trigger(false);
    let evs = h.wait_done_count(1).await;
    h.settle().await;
    let evs2 = h.ui.events();
    let second = starts(&evs)[1].0;
    assert_eq!(
        dones(&evs2),
        vec![(second, false)],
        "only the second request completes"
    );
    assert_eq!(text_of(&evs2, first), "old", "no deltas after cancel");
    assert_eq!(text_of(&evs2, second), "new");
    // stale_error_ignored: the cancelled stream's Cancelled event must not surface.
    assert!(errors(&evs2).is_empty(), "{:?}", errors(&evs2));
}

#[tokio::test]
async fn watchdog_fires() {
    let hang = vec![
        Step::Ev(TokenEvent::Start { model: "m".into() }),
        Step::Hang,
    ];
    let h = harness(vec![hang], 400);
    h.trigger(false);
    let evs = h.wait("timeout error", |e| !errors(e).is_empty()).await;
    let (id, kind) = &errors(&evs)[0];
    assert_eq!(kind, "timeout");
    assert_eq!(*id, starts(&evs)[0].0);
}

#[tokio::test]
async fn permission_error_adopted() {
    let h = harness(vec![MockLlm::answer("x")], 20_000);
    *h.cap.result.lock().unwrap() = Err(CaptureError::PermissionDenied);
    h.trigger(false);
    let evs = h.wait("permission error", |e| !errors(e).is_empty()).await;
    let start = starts(&evs)[0].0;
    assert_eq!(errors(&evs), vec![(start, "permission".to_string())]);
    assert!(h.llm.models().is_empty());
}

#[tokio::test]
async fn thumbs_down_escalates_once() {
    let h = harness(vec![MockLlm::answer("A1"), MockLlm::answer("A2")], 20_000);
    h.trigger(false);
    let evs = h.wait_done_count(1).await;
    let first = starts(&evs)[0].0;

    h.send(OrchMsg::Feedback {
        req_id: first,
        value: -1,
    });
    let evs = h.wait_done_count(2).await;
    let st = starts(&evs);
    assert_eq!(st[1].1, RequestKind::Escalation);
    let cfg = test_config();
    assert_eq!(
        h.llm.models(),
        vec![cfg.tier.fast.model.clone(), cfg.tier.balanced.model.clone()]
    );

    // Second 👎 on the same original, and 👎 on the escalated answer: no further requests.
    h.send(OrchMsg::Feedback {
        req_id: first,
        value: -1,
    });
    h.send(OrchMsg::Feedback {
        req_id: st[1].0,
        value: -1,
    });
    h.settle().await;
    assert_eq!(h.llm.models().len(), 2);
}

#[tokio::test]
async fn phrase_escalates() {
    let h = harness(
        vec![
            MockLlm::answer("READ: x\nThe value is unclear"),
            MockLlm::answer("unclear again"),
        ],
        20_000,
    );
    h.trigger(false);
    h.wait_done_count(2).await;
    h.settle().await;
    let cfg = test_config();
    assert_eq!(
        h.llm.models(),
        vec![cfg.tier.fast.model.clone(), cfg.tier.balanced.model.clone()]
    );
}

#[tokio::test]
async fn followup_without_capture() {
    let h = harness(vec![MockLlm::answer("A1"), MockLlm::answer("A2")], 20_000);
    h.trigger(false);
    h.wait_done_count(1).await;
    h.send(OrchMsg::FollowUp {
        text: "why?".into(),
    });
    let evs = h.wait_done_count(2).await;
    assert_eq!(h.cap.call_count(), 1, "follow-up must not recapture");
    assert_eq!(starts(&evs)[1].1, RequestKind::FollowUp);
    let reqs = h.llm.requests.lock().unwrap();
    let msgs = reqs[1].body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[1]["content"], "A1");
    assert_eq!(msgs[2]["content"], "User question: why?");
}

#[tokio::test]
async fn followup_before_any_capture_is_an_error() {
    let h = harness(vec![MockLlm::answer("A")], 20_000);
    h.send(OrchMsg::FollowUp { text: "hi".into() });
    let evs = h.wait("state error", |e| !errors(e).is_empty()).await;
    assert_eq!(errors(&evs)[0].1, "state");
}

#[tokio::test]
async fn cache_hit_skips_llm() {
    let h = harness(vec![MockLlm::answer("A1")], 20_000);
    h.trigger(false);
    h.wait_done_count(1).await;
    h.trigger(false);
    let evs = h.wait_done_count(2).await;
    assert!(dones(&evs)[1].1, "second answer served from cache");
    assert_eq!(h.llm.models().len(), 1);
    assert_eq!(text_of(&evs, dones(&evs)[1].0), "A1");
}

#[tokio::test]
async fn followup_after_cache_hit_prepares_lazily() {
    let h = harness(vec![MockLlm::answer("A1"), MockLlm::answer("A2")], 20_000);
    h.trigger(false);
    h.wait_done_count(1).await;
    h.trigger(false); // cache hit, no image encoded
    h.wait_done_count(2).await;
    h.send(OrchMsg::FollowUp {
        text: "more".into(),
    });
    h.wait_done_count(3).await;
    let reqs = h.llm.requests.lock().unwrap();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[1].body["messages"][0]["content"][0]["type"], "image");
}

#[tokio::test]
async fn verify_bypasses_cache_and_uses_deep() {
    let h = harness(vec![MockLlm::answer("A1"), MockLlm::answer("A2")], 20_000);
    h.trigger(false);
    h.wait_done_count(1).await;
    h.trigger(true);
    let evs = h.wait_done_count(2).await;
    assert!(!dones(&evs)[1].1);
    let cfg = test_config();
    assert_eq!(h.llm.models()[1], cfg.tier.deep.model);
    // The deep answer now is the cached best answer for this screen.
    let key = frame_key(&frame(1).rgba, 64, 32);
    assert_eq!(h.cache.get(key).unwrap().text, "A2");
}

#[tokio::test]
async fn escalation_evicts_cache() {
    let h = harness(
        vec![
            MockLlm::answer("weak"),
            vec![
                Step::Ev(TokenEvent::Start { model: "m".into() }),
                Step::Hang,
            ],
        ],
        20_000,
    );
    let key = frame_key(&frame(1).rgba, 64, 32);
    h.trigger(false);
    let evs = h.wait_done_count(1).await;
    assert!(h.cache.get(key).is_some());
    h.send(OrchMsg::Feedback {
        req_id: starts(&evs)[0].0,
        value: -1,
    });
    h.wait("escalation start", |e| starts(e).len() == 2).await;
    assert!(
        h.cache.get(key).is_none(),
        "rejected answer evicted immediately"
    );
    h.send(OrchMsg::Cancel);
}

#[tokio::test]
async fn missing_api_key_reports_config_error() {
    let ui = Arc::new(RecordingSink::default());
    let orch = spawn(Deps {
        cfg: Arc::new(test_config()),
        ui: ui.clone(),
        capturer: Arc::new(MockCapturer::ok(frame(3))),
        llm: None,
        cache: Arc::new(AnswerCache::new(60)),
        db: DbHandle::disabled(),
    });
    orch.tx
        .send(OrchMsg::Trigger {
            target: CaptureTarget::Display(None),
            mode: AssistMode::Default,
            verify: false,
        })
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if errors(&ui.events()).iter().any(|(_, k)| k == "config") {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "{:#?}", ui.events());
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn notices(evs: &[UiEvent]) -> Vec<(Uuid, String)> {
    evs.iter()
        .filter_map(|e| match e {
            UiEvent::Notice { req_id, message } => Some((*req_id, message.clone())),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn thumbs_down_on_deep_answer_explains_instead_of_hanging() {
    let h = harness(vec![MockLlm::answer("deep")], 20_000);
    h.trigger(true); // verify → deep tier
    let evs = h.wait_done_count(1).await;
    let id = starts(&evs)[0].0;
    h.send(OrchMsg::Feedback {
        req_id: id,
        value: -1,
    });
    let evs = h.wait("notice", |e| !notices(e).is_empty()).await;
    assert_eq!(
        notices(&evs)[0].0,
        id,
        "notice is tagged with the rejected answer"
    );
    assert_eq!(starts(&evs).len(), 1, "no escalation request");
    assert_eq!(h.llm.models().len(), 1);
}

#[tokio::test]
async fn thumbs_down_on_cache_hit_of_earlier_screen_escalates() {
    let h = harness(
        vec![
            MockLlm::answer("A on screen 1"),
            MockLlm::answer("B on screen 2"),
            MockLlm::answer("A escalated"),
        ],
        20_000,
    );
    h.trigger(false); // screen 1
    h.wait_done_count(1).await;
    h.cap.set_frame(frame(2));
    h.trigger(false); // screen 2
    h.wait_done_count(2).await;
    h.cap.set_frame(frame(1));
    h.trigger(false); // back to screen 1: cache hit, nothing encoded
    let evs = h.wait_done_count(3).await;
    let (hit, cached) = dones(&evs)[2];
    assert!(cached);

    h.send(OrchMsg::Feedback {
        req_id: hit,
        value: -1,
    });
    let evs = h.wait_done_count(4).await;
    assert_eq!(starts(&evs)[3].1, RequestKind::Escalation);
    assert!(notices(&evs).is_empty(), "{:?}", notices(&evs));
    let cfg = test_config();
    assert_eq!(h.llm.models()[2], cfg.tier.balanced.model);
    let reqs = h.llm.requests.lock().unwrap();
    let msgs = reqs[2].body["messages"].as_array().unwrap();
    assert!(
        msgs.iter().any(|m| m["content"][0]["type"] == "image"),
        "the escalation was sent with the lazily prepared image"
    );
}

#[tokio::test]
async fn watchdog_spares_a_long_answer_that_keeps_streaming() {
    let mut slow = vec![Step::Ev(TokenEvent::Start { model: "m".into() })];
    for _ in 0..8 {
        slow.push(Step::Sleep(Duration::from_millis(150)));
        slow.push(Step::Ev(TokenEvent::Delta("x".into())));
    }
    slow.push(Step::Ev(TokenEvent::Done {
        usage: Default::default(),
        ttft_ms: 1,
        total_ms: 1,
    }));
    // ~1.2 s in total, but never more than 150 ms without progress.
    let h = harness(vec![slow], 400);
    h.trigger(false);
    let evs = h
        .wait("done or error", |e| {
            !dones(e).is_empty() || !errors(e).is_empty()
        })
        .await;
    assert!(errors(&evs).is_empty(), "{:?}", errors(&evs));
}

#[tokio::test]
async fn escalation_after_full_session_does_not_resend_rejected_answer() {
    let mut scripts = vec![MockLlm::answer("A0")];
    for i in 1..=crate::store::session::MAX_EXCHANGES {
        scripts.push(MockLlm::answer(&format!("A{i}")));
    }
    scripts.push(MockLlm::answer("strong"));
    let h = harness(scripts, 20_000);
    h.trigger(false);
    h.wait_done_count(1).await;
    let n = crate::store::session::MAX_EXCHANGES;
    for i in 1..=n {
        h.send(OrchMsg::FollowUp {
            text: format!("q{i}"),
        });
        h.wait_done_count(i + 1).await;
    }
    // The last answer ("A{n}") was stored after the session was full; reject it.
    let evs = h.ui.events();
    let last = dones(&evs)[n].0;
    h.send(OrchMsg::Feedback {
        req_id: last,
        value: -1,
    });
    h.wait_done_count(n + 2).await;
    let reqs = h.llm.requests.lock().unwrap();
    let body = reqs.last().unwrap().body.to_string();
    assert!(
        !body.contains(&format!("\"A{n}\"")),
        "rejected answer must not be in the escalation prompt"
    );
}
