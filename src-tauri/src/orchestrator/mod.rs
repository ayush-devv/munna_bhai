//! The orchestrator actor.
//!
//! One task owns all request state. It never awaits slow work: capture, preprocessing and the
//! LLM stream run as spawned tasks that report back through the same channel, tagged with the
//! `req_id` they belong to. Any message whose `req_id` is not the active request is dropped, so
//! a cancelled request can never touch its successor.

pub mod messages;
#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info};
use uuid::Uuid;

use crate::assist_mode::{route_with_mode, AssistMode};
use crate::capture::{CaptureError, CaptureTarget, Capturer, RawFrame};
use crate::config::PipelineConfig;
use crate::ipc::{RequestKind, StatusUi, UiEvent, UiSink};
use crate::llm::prompt::build_messages_body;
use crate::llm::{LlmBackend, LlmError, LlmRequest, TokenEvent, Usage};
use crate::preprocess::{self, hash::frame_key, PrepError};
use crate::router::{route, should_escalate, Tier};
use crate::store::cache::{AnswerCache, CachedAnswer};
use crate::store::db::{DbHandle, DbMsg, TurnRow};
use crate::store::session::{read_line, Session};
use messages::{OrchMsg, PrepOutcome};

const WATCHDOG_TICK: Duration = Duration::from_millis(250);
const REGION_SETTLE: Duration = Duration::from_millis(120);
const STEALTH_SETTLE: Duration = Duration::from_millis(150);

pub struct Deps {
    pub cfg: Arc<PipelineConfig>,
    pub ui: Arc<dyn UiSink>,
    pub capturer: Arc<dyn Capturer>,
    pub llm: Option<Arc<dyn LlmBackend>>,
    pub cache: Arc<AnswerCache>,
    pub db: DbHandle,
}

#[derive(Clone)]
pub struct OrchestratorHandle {
    pub tx: UnboundedSender<OrchMsg>,
}

/// Spawns the actor on the current tokio runtime.
pub fn spawn(deps: Deps) -> OrchestratorHandle {
    let (tx, rx) = unbounded_channel();
    let handle = OrchestratorHandle { tx: tx.clone() };
    tokio::spawn(run(Actor::new(deps, tx), rx));
    handle
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Capturing,
    Preparing,
    Streaming,
}

struct Active {
    req_id: Uuid,
    cancel: CancellationToken,
    started: Instant,
    /// Last time this request made progress (start, stage change, stream event).
    /// The watchdog measures from here, so a long answer that keeps streaming is never cut off.
    progress: Instant,
    kind: RequestKind,
    stage: Stage,
    verify: bool,
    mode: AssistMode,
    target: &'static str,
    tier: Option<Tier>,
    model: String,
    question: String,
    /// Position of this answer in the current capture's exchanges.
    index: usize,
    capture_hash: Option<u64>,
    /// Whether the final answer may be written to the screen cache.
    cacheable: bool,
    answer: String,
}

#[derive(Clone)]
struct Completed {
    req_id: Uuid,
    tier: Tier,
    question: String,
    index: usize,
    capture_hash: u64,
    cacheable: bool,
    escalated: bool,
}

struct Actor {
    deps: Deps,
    tx: UnboundedSender<OrchMsg>,
    session: Session,
    active: Option<Active>,
    last_completed: Option<Completed>,
    /// Frame of a cache-hit capture, kept so a follow-up can be prepared lazily.
    pending_frame: Option<(u64, Arc<RawFrame>)>,
}

async fn run(mut actor: Actor, mut rx: UnboundedReceiver<OrchMsg>) {
    let mut tick = tokio::time::interval(WATCHDOG_TICK);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    actor.status(StatusUi::Idle);
    loop {
        tokio::select! {
            msg = rx.recv() => match msg {
                Some(m) => actor.handle(m),
                None => break,
            },
            _ = tick.tick() => actor.check_watchdog(),
        }
    }
    actor.cancel_active();
    debug!("orchestrator stopped");
}

impl Actor {
    fn new(deps: Deps, tx: UnboundedSender<OrchMsg>) -> Self {
        Self {
            deps,
            tx,
            session: Session::default(),
            active: None,
            last_completed: None,
            pending_frame: None,
        }
    }

    // ───────────────────────────── dispatch ─────────────────────────────

    fn handle(&mut self, msg: OrchMsg) {
        match msg {
            OrchMsg::Trigger { target, verify, mode } => self.on_trigger(target, verify, mode),
            OrchMsg::FollowUp { text } => self.on_followup(text),
            OrchMsg::Feedback { req_id, value } => self.on_feedback(req_id, value),
            OrchMsg::Cancel => {
                if self.active.is_some() {
                    self.cancel_active();
                    self.status(StatusUi::Idle);
                }
            }
            OrchMsg::SetBackend(b) => self.deps.llm = b,
            OrchMsg::CaptureDone { req_id, result, ms } => {
                if self.is_active(req_id, Stage::Capturing) {
                    self.on_capture_done(result, ms);
                }
            }
            OrchMsg::PrepDone { req_id, result } => {
                if self.is_active(req_id, Stage::Preparing) {
                    self.on_prep_done(result);
                }
            }
            OrchMsg::Stream { req_id, ev } => {
                if self.is_active(req_id, Stage::Streaming) {
                    self.on_stream(ev);
                }
            }
        }
    }

    /// True if `req_id` is the active request in `stage`; also counts as progress for the watchdog.
    fn is_active(&mut self, req_id: Uuid, stage: Stage) -> bool {
        match self.active.as_mut() {
            Some(a) if a.req_id == req_id && a.stage == stage => {
                a.progress = Instant::now();
                true
            }
            _ => false,
        }
    }

    // ───────────────────────────── triggers ─────────────────────────────

    fn on_trigger(&mut self, target: CaptureTarget, verify: bool, mode: AssistMode) {
        let label = target.label();
        let req_id = self.begin(
            RequestKind::Capture,
            String::new(),
            verify,
            mode,
            label,
            Stage::Capturing,
        );
        self.status(StatusUi::Capturing);
        let a = self.active.as_ref().expect("just started");
        let mode = a.mode;
        let (cancel, capturer, tx) = (
            a.cancel.clone(),
            self.deps.capturer.clone(),
            self.tx.clone(),
        );
        tokio::spawn(async move {
            if mode != AssistMode::Default {
                tokio::select! {
                    _ = cancel.cancelled() => return,
                    _ = tokio::time::sleep(STEALTH_SETTLE) => {}
                }
            } else if matches!(target, CaptureTarget::Region { .. }) {
                // Selector overlays were just closed; let the compositor drop them first.
                tokio::select! {
                    _ = cancel.cancelled() => return,
                    _ = tokio::time::sleep(REGION_SETTLE) => {}
                }
            }
            let t = Instant::now();
            let result = tokio::select! {
                _ = cancel.cancelled() => return,
                r = capturer.capture(target) => r,
            };
            let ms = t.elapsed().as_millis() as u64;
            let _ = tx.send(OrchMsg::CaptureDone { req_id, result, ms });
        });
    }

    fn on_followup(&mut self, text: String) {
        let (Some(index), Some(hash)) = (self.session.next_index(), self.session.current_hash())
        else {
            let req_id = self.begin(
                RequestKind::FollowUp,
                text,
                false,
                AssistMode::Default,
                "followup",
                Stage::Preparing,
            );
            self.fail(
                req_id,
                "state",
                "Capture something first (⌥B, ⌥A or ⌥R).".into(),
                false,
            );
            return;
        };
        self.begin(
            RequestKind::FollowUp,
            text.clone(),
            false,
            self.session.capture_mode(),
            "followup",
            Stage::Preparing,
        );
        if let Some(a) = self.active.as_mut() {
            a.index = index;
            a.capture_hash = Some(hash);
            a.cacheable = false;
        }
        self.status(StatusUi::Thinking);
        if self.session.current_prepared().is_some() {
            self.route_and_stream();
        } else if let Some((_, frame)) = self.pending_frame.clone().filter(|(h, _)| *h == hash) {
            self.spawn_prepare(frame, hash);
        } else {
            let req_id = self.active.as_ref().map(|a| a.req_id).unwrap_or_default();
            self.fail(
                req_id,
                "state",
                "That capture expired — capture again.".into(),
                false,
            );
        }
    }

    fn on_feedback(&mut self, req_id: Uuid, value: i32) {
        self.deps.db.send(DbMsg::Feedback {
            id: req_id.to_string(),
            value,
        });
        if value >= 0 {
            return;
        }
        // Every 👎 gets a visible outcome: an escalation request or a notice saying why not.
        let message = match self.last_completed.clone().filter(|c| c.req_id == req_id) {
            None => "This answer can't be retried anymore — capture again.",
            Some(c) if c.escalated => "This answer already came from the strongest model.",
            Some(c) => {
                if c.cacheable {
                    // Never serve an answer the user rejected, even if the escalation is cancelled.
                    self.deps.cache.evict(c.capture_hash);
                }
                if self.escalate(c) {
                    return;
                }
                "That capture is no longer current — capture again to retry."
            }
        };
        self.deps.ui.emit(UiEvent::Notice {
            req_id,
            message: message.into(),
        });
    }

    // ───────────────────────────── stage results ─────────────────────────────

    fn on_capture_done(&mut self, result: Result<RawFrame, CaptureError>, ms: u64) {
        let (req_id, target, verify, cancel) = {
            let a = self.active.as_ref().expect("checked by caller");
            (a.req_id, a.target, a.verify, a.cancel.clone())
        };
        let frame = match result {
            Ok(f) => f,
            Err(CaptureError::PermissionDenied) => {
                return self.fail(
                    req_id,
                    "permission",
                    "Screen Recording permission is required. Grant it in System Settings, then try again.".into(),
                    false,
                )
            }
            Err(e) => return self.fail(req_id, "capture", e.to_string(), true),
        };
        self.deps
            .db
            .metric(&req_id.to_string(), "capture", ms, target, None);
        if let Some(note) = &frame.note {
            self.deps.ui.emit(UiEvent::Notice {
                req_id,
                message: note.clone(),
            });
        }
        if let Some(a) = self.active.as_mut() {
            a.stage = Stage::Preparing;
        }
        self.status(StatusUi::Thinking);

        let (verify, mode) = self
            .active
            .as_ref()
            .map(|a| (a.verify, a.mode))
            .unwrap_or((false, AssistMode::Default));
        let (tx, cache, cfg) = (
            self.tx.clone(),
            self.deps.cache.clone(),
            self.deps.cfg.clone(),
        );
        let frame = Arc::new(frame);
        tokio::spawn(async move {
            let work = async {
                let t = Instant::now();
                let f = frame.clone();
                let hash =
                    tokio::task::spawn_blocking(move || frame_key(&f.rgba, f.width, f.height))
                        .await
                        .map_err(|e| PrepError::Encode(e.to_string()))?;
                let hash_ms = t.elapsed().as_millis() as u64;
                if !verify && mode == AssistMode::Default {
                    if let Some(answer) = cache.get(hash) {
                        return Ok(PrepOutcome::Hit {
                            hash,
                            answer,
                            frame,
                            hash_ms,
                        });
                    }
                }
                let (prepared, timings) = preprocess::prepare(frame, hash, &cfg.preprocess).await?;
                Ok(PrepOutcome::Miss {
                    prepared,
                    timings,
                    hash_ms,
                })
            };
            let result = tokio::select! {
                _ = cancel.cancelled() => return,
                r = work => r,
            };
            let _ = tx.send(OrchMsg::PrepDone { req_id, result });
        });
    }

    fn on_prep_done(&mut self, result: Result<PrepOutcome, PrepError>) {
        let (req_id, kind, target) = {
            let a = self.active.as_ref().expect("checked by caller");
            (a.req_id, a.kind, a.target)
        };
        let id = req_id.to_string();
        match result {
            Err(e) => self.fail(req_id, "preprocess", e.to_string(), true),
            Ok(PrepOutcome::Hit {
                hash,
                answer,
                frame,
                hash_ms,
            }) => {
                self.deps.db.metric(&id, "hash", hash_ms, target, None);
                self.serve_cached(req_id, hash, answer, frame);
            }
            Ok(PrepOutcome::Miss {
                prepared,
                timings,
                hash_ms,
            }) => {
                let db = &self.deps.db;
                db.metric(&id, "hash", hash_ms, target, None);
                db.metric(
                    &id,
                    "encode",
                    timings.encode_ms,
                    target,
                    Some(format!("{}B", prepared.image.len())),
                );
                db.metric(
                    &id,
                    "ocr",
                    timings.ocr_ms,
                    target,
                    Some(if timings.ocr_timed_out {
                        "timeout".into()
                    } else if prepared.ocr.is_some() {
                        "ok".into()
                    } else {
                        "none".into()
                    }),
                );
                let hash = prepared.hash;
                match kind {
                    RequestKind::Capture => {
                        self.pending_frame = None;
                        let mode = self.active.as_ref().map(|a| a.mode).unwrap_or(AssistMode::Default);
                        self.session.start_capture(hash, Some(prepared), mode);
                        if let Some(a) = self.active.as_mut() {
                            a.capture_hash = Some(hash);
                            a.index = 0;
                        }
                    }
                    // Lazy preparation for a follow-up on a cache-hit capture.
                    _ => {
                        self.pending_frame = None;
                        self.session.set_prepared(prepared);
                    }
                }
                self.route_and_stream();
            }
        }
    }

    fn serve_cached(
        &mut self,
        req_id: Uuid,
        hash: u64,
        answer: CachedAnswer,
        frame: Arc<RawFrame>,
    ) {
        let started = self
            .active
            .as_ref()
            .map(|a| a.started)
            .unwrap_or_else(Instant::now);
        let ui = &self.deps.ui;
        ui.emit(UiEvent::AnswerStart {
            req_id,
            model: answer.model.clone(),
            cached: true,
        });
        ui.emit(UiEvent::AnswerDelta {
            req_id,
            text: answer.text.clone(),
        });
        let total_ms = started.elapsed().as_millis() as u64;
        ui.emit(UiEvent::AnswerDone {
            req_id,
            usage: Usage::default(),
            ttft_ms: total_ms,
            total_ms,
            cached: true,
        });
        let target = self.active.as_ref().map(|a| a.target).unwrap_or("display");
        self.deps
            .db
            .metric(&req_id.to_string(), "cache_hit", total_ms, target, None);

        // Persist a row so history and 👍/👎 work for cached answers too.
        self.deps.db.send(DbMsg::Turn(TurnRow {
            id: req_id.to_string(),
            hash,
            model: answer.model.clone(),
            question: String::new(),
            read_line: read_line(&answer.text),
            ocr_text: None,
            answer: answer.text.clone(),
        }));

        self.session.start_capture(hash, None, self.session.capture_mode());
        self.session
            .record(hash, 0, String::new(), answer.text.clone());
        self.pending_frame = Some((hash, frame));
        let tier = tier_for_model(&self.deps.cfg, &answer.model);
        self.last_completed = Some(Completed {
            req_id,
            tier,
            question: String::new(),
            index: 0,
            capture_hash: hash,
            cacheable: true,
            escalated: tier == Tier::Deep,
        });
        self.active = None;
        self.status(StatusUi::Idle);
    }

    // ───────────────────────────── LLM ─────────────────────────────

    /// Routes the active request (unless its tier is fixed) and starts streaming.
    fn route_and_stream(&mut self) {
        let Some(prepared) = self.session.current_prepared().cloned() else {
            let req_id = self.active.as_ref().map(|a| a.req_id).unwrap_or_default();
            return self.fail(req_id, "state", "No capture to answer about.".into(), false);
        };
        let cfg = self.deps.cfg.clone();
        let Some(a) = self.active.as_mut() else {
            return;
        };
        if a.tier.is_none() {
            let (tier, reason) = route_with_mode(&prepared, a.verify, &cfg, a.mode);
            a.tier = Some(tier);
            self.deps.db.metric(
                &a.req_id.to_string(),
                "route",
                0,
                a.target,
                Some(format!("{tier:?}/{reason:?}")),
            );
        }
        self.start_stream();
    }

    fn start_stream(&mut self) {
        let cfg = self.deps.cfg.clone();
        let Some(llm) = self.deps.llm.clone() else {
            let req_id = self.active.as_ref().map(|a| a.req_id).unwrap_or_default();
            return self.fail(
                req_id,
                "config",
                "Add your Anthropic API key in the panel to get answers.".into(),
                false,
            );
        };
        let Some(a) = self.active.as_mut() else {
            return;
        };
        let tier = a.tier.unwrap_or(Tier::Fast);
        let Some(ctx) = self.session.context(a.index, &a.question) else {
            let req_id = a.req_id;
            return self.fail(req_id, "state", "No capture to answer about.".into(), false);
        };
        a.model = tier.model(&cfg).to_string();
        a.stage = Stage::Streaming;
        a.answer.clear();
        let req = LlmRequest {
            model: a.model.clone(),
            body: build_messages_body(&cfg, &ctx, &a.model, a.mode),
        };
        let (req_id, cancel, tx) = (a.req_id, a.cancel.clone(), self.tx.clone());
        let mut rx = llm.spawn_stream(req, cancel.clone());
        tokio::spawn(async move {
            loop {
                let ev = tokio::select! {
                    _ = cancel.cancelled() => return,
                    ev = rx.recv() => ev,
                };
                let Some(ev) = ev else { return };
                let terminal = matches!(ev, TokenEvent::Done { .. } | TokenEvent::Error(_));
                if tx.send(OrchMsg::Stream { req_id, ev }).is_err() || terminal {
                    return;
                }
            }
        });
    }

    fn on_stream(&mut self, ev: TokenEvent) {
        let Some(a) = self.active.as_mut() else {
            return;
        };
        let req_id = a.req_id;
        match ev {
            TokenEvent::Start { model } => {
                self.deps.ui.emit(UiEvent::AnswerStart {
                    req_id,
                    model,
                    cached: false,
                });
            }
            TokenEvent::Delta(text) => {
                a.answer.push_str(&text);
                self.deps.ui.emit(UiEvent::AnswerDelta { req_id, text });
            }
            TokenEvent::Done {
                usage,
                ttft_ms,
                total_ms,
            } => self.on_done(usage, ttft_ms, total_ms),
            TokenEvent::Error(e) => {
                let retryable = e.user_retryable();
                let message = match &e {
                    LlmError::Auth => {
                        "The API key was rejected. Update it in the panel.".to_string()
                    }
                    LlmError::Offline => "You appear to be offline.".to_string(),
                    other => other.to_string(),
                };
                self.fail(req_id, e.kind(), message, retryable);
            }
        }
    }

    fn on_done(&mut self, usage: Usage, ttft_ms: u64, total_ms: u64) {
        let Some(a) = self.active.take() else { return };
        let started_ms = a.started.elapsed().as_millis() as u64;
        self.deps.ui.emit(UiEvent::AnswerDone {
            req_id: a.req_id,
            usage,
            ttft_ms,
            total_ms: started_ms,
            cached: false,
        });
        let id = a.req_id.to_string();
        let db = &self.deps.db;
        db.metric(&id, "llm_ttft", ttft_ms, a.target, Some(a.model.clone()));
        db.metric(&id, "llm_total", total_ms, a.target, Some(a.model.clone()));
        db.metric(
            &id,
            "request_total",
            started_ms,
            a.target,
            Some(format!(
                "in={} out={} cache_read={}",
                usage.input_tokens, usage.output_tokens, usage.cache_read_input_tokens
            )),
        );

        let hash = a.capture_hash.unwrap_or_default();
        let tier = a.tier.unwrap_or(Tier::Fast);
        // The session may store the answer in a different slot than requested (it trims old
        // exchanges once full); an escalation must replace that slot, not the requested one.
        let index = self
            .session
            .record(hash, a.index, a.question.clone(), a.answer.clone())
            .unwrap_or(a.index);
        if a.cacheable {
            self.deps.cache.put(
                hash,
                CachedAnswer {
                    model: a.model.clone(),
                    text: a.answer.clone(),
                },
            );
        }
        let ocr = if self.deps.cfg.db.store_ocr {
            self.session
                .current_prepared()
                .and_then(|p| p.ocr.as_ref())
                .map(|o| o.0.clone())
        } else {
            None
        };
        db.send(DbMsg::Turn(TurnRow {
            id: id.clone(),
            hash,
            model: a.model.clone(),
            question: a.question.clone(),
            read_line: read_line(&a.answer),
            ocr_text: ocr,
            answer: a.answer.clone(),
        }));
        info!(req_id = %id, model = %a.model, ttft_ms, total_ms = started_ms, "answer done");

        let escalated = a.kind == RequestKind::Escalation || tier == Tier::Deep;
        let completed = Completed {
            req_id: a.req_id,
            tier,
            question: a.question,
            index,
            capture_hash: hash,
            cacheable: a.cacheable,
            escalated,
        };
        self.last_completed = Some(completed.clone());
        let auto_escalated =
            !escalated && should_escalate(&a.answer, &self.deps.cfg) && self.escalate(completed);
        if !auto_escalated {
            self.status(StatusUi::Idle);
        }
    }

    /// One step up the tier ladder for the same question on the same capture.
    /// Returns `false` (and starts nothing) when there is no tier above or the capture is gone.
    fn escalate(&mut self, c: Completed) -> bool {
        let Some(next) = c.tier.escalate() else {
            return false;
        };
        if self.session.current_hash() != Some(c.capture_hash) {
            return false; // the user has moved on to another capture
        }
        // A cache-hit capture has no encoded image yet: prepare it from the kept frame.
        let frame = if self.session.current_prepared().is_some() {
            None
        } else {
            match self
                .pending_frame
                .clone()
                .filter(|(h, _)| *h == c.capture_hash)
            {
                Some((_, f)) => Some(f),
                None => return false,
            }
        };
        self.begin(
            RequestKind::Escalation,
            c.question,
            false,
            self.session.capture_mode(),
            "escalation",
            Stage::Preparing,
        );
        if let Some(a) = self.active.as_mut() {
            a.tier = Some(next);
            a.index = c.index;
            a.capture_hash = Some(c.capture_hash);
            a.cacheable = c.cacheable;
        }
        self.status(StatusUi::Escalating);
        match frame {
            Some(f) => self.spawn_prepare(f, c.capture_hash),
            None => self.start_stream(),
        }
        true
    }

    // ───────────────────────────── helpers ─────────────────────────────

    /// Cancels whatever is running and starts a new request; announces its id to the UI.
    fn begin(
        &mut self,
        kind: RequestKind,
        question: String,
        verify: bool,
        mode: AssistMode,
        target: &'static str,
        stage: Stage,
    ) -> Uuid {
        self.cancel_active();
        let req_id = Uuid::new_v4();
        self.deps.ui.emit(UiEvent::RequestStart {
            req_id,
            kind,
            question: question.clone(),
        });
        self.active = Some(Active {
            req_id,
            cancel: CancellationToken::new(),
            started: Instant::now(),
            progress: Instant::now(),
            kind,
            stage,
            verify,
            mode,
            target,
            tier: None,
            model: String::new(),
            question,
            index: 0,
            capture_hash: None,
            // Capture answers (incl. verify/deep ones) are the best known answer for that exact
            // screen; follow-ups override this to false.
            cacheable: kind != RequestKind::FollowUp,
            answer: String::new(),
        });
        req_id
    }

    fn spawn_prepare(&mut self, frame: Arc<RawFrame>, hash: u64) {
        let Some(a) = self.active.as_mut() else {
            return;
        };
        a.stage = Stage::Preparing;
        let (req_id, cancel, tx, cfg, _verify, _mode) = (
            a.req_id,
            a.cancel.clone(),
            self.tx.clone(),
            self.deps.cfg.clone(),
            a.verify,
            a.mode,
        );
        tokio::spawn(async move {
            let result = tokio::select! {
                _ = cancel.cancelled() => return,
                r = preprocess::prepare(frame, hash, &cfg.preprocess) => r,
            };
            let result = result.map(|(prepared, timings)| PrepOutcome::Miss {
                prepared,
                timings,
                hash_ms: 0,
            });
            let _ = tx.send(OrchMsg::PrepDone { req_id, result });
        });
    }

    fn cancel_active(&mut self) {
        if let Some(a) = self.active.take() {
            a.cancel.cancel();
        }
    }

    fn fail(&mut self, req_id: Uuid, kind: &str, message: String, retryable: bool) {
        if self.active.as_ref().is_some_and(|a| a.req_id == req_id) {
            self.cancel_active();
        }
        self.deps.ui.emit(UiEvent::AnswerError {
            req_id,
            kind: kind.to_string(),
            message,
            retryable,
        });
        self.status(StatusUi::Idle);
    }

    fn check_watchdog(&mut self) {
        let limit = Duration::from_millis(self.deps.cfg.timeouts.request_total_ms);
        let Some(a) = self.active.as_ref() else {
            return;
        };
        if a.progress.elapsed() > limit {
            let req_id = a.req_id;
            self.fail(
                req_id,
                "timeout",
                "That took too long — press the hotkey to try again.".into(),
                true,
            );
        }
    }

    fn status(&self, status: StatusUi) {
        self.deps.ui.emit(UiEvent::Status { status });
    }
}

fn tier_for_model(cfg: &PipelineConfig, model: &str) -> Tier {
    [Tier::Deep, Tier::Balanced, Tier::Fast]
        .into_iter()
        .find(|t| t.model(cfg) == model)
        .unwrap_or(Tier::Fast)
}
