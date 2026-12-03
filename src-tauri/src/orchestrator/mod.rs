pub mod messages;
pub mod state;

use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::AppHandle;
use tokio::sync::mpsc::{self as tokio_mpsc, UnboundedReceiver};
use tokio_util::sync::CancellationToken;
use tracing::warn;
use uuid::Uuid;

use crate::capture::{CaptureError, CaptureTarget, Capturer};
use crate::config::PipelineConfig;
use crate::ipc::{
    emit_answer_delta, emit_answer_done, emit_answer_error, emit_answer_start, emit_status,
    AnswerErrorPayload, AnswerStartPayload,
};
use crate::llm::client::LlmClient;
use crate::llm::{LlmError, TokenEvent, Usage};
use crate::orchestrator::messages::OrchMsg;
use crate::orchestrator::state::{OrchestratorState, StatusUi};
use crate::preprocess::{prepare_fast_hash, prepare_miss_path, Prepared};
use crate::router::{route, should_escalate, Tier};
use crate::store::cache::{AnswerCache, CachedAnswer};
use crate::store::db::{self, MetricRow};
use crate::store::session::Session;

pub struct OrchestratorHandle {
    pub tx: tokio_mpsc::UnboundedSender<OrchMsg>,
}

pub fn spawn(
    app: AppHandle,
    cfg: Arc<PipelineConfig>,
    llm: Arc<Option<LlmClient>>,
    cache: Arc<AnswerCache>,
    metrics_tx: Sender<MetricRow>,
    capturer: Arc<dyn Capturer>,
) -> OrchestratorHandle {
    let (tx, rx) = tokio_mpsc::unbounded_channel();
    tokio::spawn(run(
        app,
        cfg,
        llm,
        cache,
        metrics_tx,
        capturer,
        rx,
    ));
    OrchestratorHandle { tx }
}

struct ActiveRequest {
    req_id: Uuid,
    cancel: CancellationToken,
    started: Instant,
    tier: Tier,
    prepared: Option<Prepared>,
    answer_buf: String,
    escalated: bool,
    capture_target: String,
}

struct Runtime {
    state: OrchestratorState,
    session: Session,
    active: Option<ActiveRequest>,
    last_verify: bool,
    last_target: CaptureTarget,
}

async fn run(
    app: AppHandle,
    cfg: Arc<PipelineConfig>,
    llm: Arc<Option<LlmClient>>,
    cache: Arc<AnswerCache>,
    metrics_tx: Sender<MetricRow>,
    capturer: Arc<dyn Capturer>,
    mut rx: UnboundedReceiver<OrchMsg>,
) {
    let mut rt = Runtime {
        state: OrchestratorState::Idle,
        session: Session::default(),
        active: None,
        last_verify: false,
        last_target: CaptureTarget::Display(0),
    };

    let mut watchdog = tokio::time::interval(Duration::from_secs(1));

    loop {
        tokio::select! {
            msg = rx.recv() => {
                let Some(msg) = msg else { break };
                handle_msg(&app, &cfg, &llm, &cache, &metrics_tx, &capturer, &mut rt, msg).await;
            }
            _ = watchdog.tick() => {
                check_watchdog(&app, &cfg, &mut rt);
            }
        }
    }
}

fn check_watchdog(app: &AppHandle, cfg: &PipelineConfig, rt: &mut Runtime) {
    let Some(active) = rt.active.as_ref() else {
        return;
    };
    let elapsed = active.started.elapsed().as_millis() as u64;
    if elapsed > cfg.timeouts.request_total_ms {
        let req_id = active.req_id;
        cancel_active(rt);
        emit_answer_error(
            app,
            AnswerErrorPayload {
                req_id,
                kind: "timeout".into(),
                message: "Request took too long".into(),
                retryable: true,
            },
        );
        rt.state = OrchestratorState::Idle;
        emit_status(app, StatusUi::Idle);
    }
}

fn cancel_active(rt: &mut Runtime) {
    if let Some(active) = rt.active.take() {
        active.cancel.cancel();
    }
}

fn start_request(
    rt: &mut Runtime,
    tier: Tier,
    prepared: Option<Prepared>,
    capture_target: String,
) -> Uuid {
    cancel_active(rt);
    let req_id = Uuid::new_v4();
    rt.active = Some(ActiveRequest {
        req_id,
        cancel: CancellationToken::new(),
        started: Instant::now(),
        tier,
        prepared,
        answer_buf: String::new(),
        escalated: false,
        capture_target,
    });
    req_id
}

fn record_metric(metrics_tx: &Sender<MetricRow>, req_id: Uuid, stage: &str, ms: i64, target: &str) {
    let _ = metrics_tx.send(MetricRow {
        req_id: req_id.to_string(),
        stage: stage.to_string(),
        ms,
        ts: db::open()
            .ok()
            .map(|_| 0)
            .unwrap_or(0),
        capture_target: Some(target.to_string()),
    });
}

async fn handle_msg(
    app: &AppHandle,
    cfg: &Arc<PipelineConfig>,
    llm: &Arc<Option<LlmClient>>,
    cache: &Arc<AnswerCache>,
    metrics_tx: &Sender<MetricRow>,
    capturer: &Arc<dyn Capturer>,
    rt: &mut Runtime,
    msg: OrchMsg,
) {
    match msg {
        OrchMsg::Trigger { target, verify } => {
            rt.last_target = target.clone();
            rt.last_verify = verify;
            cancel_active(rt);
            rt.state = OrchestratorState::Capturing;
            emit_status(app, StatusUi::Capturing);
            let cap = capturer.clone();
            let target_clone = target;
            let permit = capturer.check_permission();
            if permit == crate::capture::PermissionState::Denied {
                emit_answer_error(
                    app,
                    AnswerErrorPayload {
                        req_id: Uuid::new_v4(),
                        kind: "permission".into(),
                        message: "Screen recording permission required".into(),
                        retryable: false,
                    },
                );
                rt.state = OrchestratorState::Idle;
                emit_status(app, StatusUi::Idle);
                return;
            }
            let start = Instant::now();
            match cap.capture(target_clone.clone()).await {
                Ok(frame) => {
                    record_metric(
                        metrics_tx,
                        Uuid::new_v4(),
                        "capture",
                        start.elapsed().as_millis() as i64,
                        &format!("{target_clone:?}"),
                    );
                    handle_msg(
                        app,
                        cfg,
                        llm,
                        cache,
                        metrics_tx,
                        capturer,
                        rt,
                        OrchMsg::FrameReady(frame),
                    )
                    .await;
                }
                Err(CaptureError::PermissionDenied) => {
                    emit_answer_error(
                        app,
                        AnswerErrorPayload {
                            req_id: Uuid::new_v4(),
                            kind: "permission".into(),
                            message: "Screen recording permission required".into(),
                            retryable: false,
                        },
                    );
                    rt.state = OrchestratorState::Idle;
                    emit_status(app, StatusUi::Idle);
                }
                Err(e) => {
                    warn!(?e, "capture failed, fallback display");
                    let fallback = CaptureTarget::Display(0);
                    if let Ok(frame) = cap.capture(fallback).await {
                        handle_msg(
                            app,
                            cfg,
                            llm,
                            cache,
                            metrics_tx,
                            capturer,
                            rt,
                            OrchMsg::FrameReady(frame),
                        )
                        .await;
                    } else {
                        rt.state = OrchestratorState::Idle;
                        emit_status(app, StatusUi::Idle);
                    }
                }
            }
        }
        OrchMsg::RegionReady { display, rect } => {
            handle_msg(
                app,
                cfg,
                llm,
                cache,
                metrics_tx,
                capturer,
                rt,
                OrchMsg::Trigger {
                    target: CaptureTarget::Region { display, rect },
                    verify: rt.last_verify,
                },
            )
            .await;
        }
        OrchMsg::FollowUp { text } => {
            rt.session.set_follow_up_note(text);
            let Some(prepared) = rt.session.last_prepared().cloned() else {
                emit_answer_error(
                    app,
                    AnswerErrorPayload {
                        req_id: Uuid::new_v4(),
                        kind: "state".into(),
                        message: "No prior capture for follow-up".into(),
                        retryable: false,
                    },
                );
                return;
            };
            let tier = route(&prepared, rt.last_verify, cfg);
            let req_id = start_request(rt, tier, Some(prepared), "followup".into());
            rt.state = OrchestratorState::Requesting;
            emit_status(app, StatusUi::Thinking);
            begin_llm(
                app,
                cfg,
                llm,
                cache,
                metrics_tx,
                rt,
                req_id,
                tier,
                prepared,
            )
            .await;
        }
        OrchMsg::FrameReady(frame) => {
            rt.state = OrchestratorState::Preprocessing;
            emit_status(app, StatusUi::Thinking);
            let start = Instant::now();
            let (hash, _partial) = prepare_fast_hash(&frame, cfg).await;
            if let Some(hit) = cache.get(hash) {
                rt.state = OrchestratorState::CacheServe;
                emit_status(app, StatusUi::CacheHit);
                let req_id = Uuid::new_v4();
                emit_answer_start(
                    app,
                    AnswerStartPayload {
                        req_id,
                        model: hit.model.clone(),
                    },
                );
                emit_answer_delta(&app, req_id, &hit.text);
                emit_answer_done(app, req_id, Usage::default(), 0, start.elapsed().as_millis() as u64);
                rt.state = OrchestratorState::Idle;
                emit_status(app, StatusUi::Idle);
                return;
            }
            let prepared = prepare_miss_path(frame, cfg).await;
            rt.session.set_last_prepared(prepared.clone());
            handle_msg(
                app,
                cfg,
                llm,
                cache,
                metrics_tx,
                capturer,
                rt,
                OrchMsg::PreparedReady(prepared),
            )
            .await;
        }
        OrchMsg::PreparedReady(prepared) => {
            let tier = route(&prepared, rt.last_verify, cfg);
            let req_id = start_request(
                rt,
                tier,
                Some(prepared.clone()),
                format!("{:?}", rt.last_target),
            );
            rt.state = OrchestratorState::Requesting;
            begin_llm(
                app,
                cfg,
                llm,
                cache,
                metrics_tx,
                rt,
                req_id,
                tier,
                prepared,
            )
            .await;
        }
        OrchMsg::Token(event) => {
            dispatch_token(app, cfg, cache, rt, event).await;
        }
        OrchMsg::Feedback { req_id, value } => {
            if let Ok(conn) = db::open() {
                let _ = db::set_feedback(&conn, &req_id.to_string(), value);
            }
            if value < 0 {
                if let Some(active) = rt.active.as_ref() {
                    if active.req_id == req_id && !active.escalated {
                        if let Some(prepared) = active.prepared.clone() {
                            let next = active.tier.escalate();
                            let new_id = start_request(
                                rt,
                                next,
                                Some(prepared.clone()),
                                active.capture_target.clone(),
                            );
                            rt.active.as_mut().map(|a| a.escalated = true);
                            begin_llm(
                                app,
                                cfg,
                                llm,
                                cache,
                                metrics_tx,
                                rt,
                                new_id,
                                next,
                                prepared,
                            )
                            .await;
                        }
                    }
                }
            }
        }
        OrchMsg::TickWatchdog => check_watchdog(app, cfg, rt),
        #[cfg(test)]
        OrchMsg::TestInject(e) => dispatch_token(app, cfg, cache, rt, e).await,
    }
}

async fn begin_llm(
    app: &AppHandle,
    cfg: &Arc<PipelineConfig>,
    llm: &Arc<Option<LlmClient>>,
    _cache: &Arc<AnswerCache>,
    _metrics_tx: &Sender<MetricRow>,
    rt: &mut Runtime,
    req_id: Uuid,
    tier: Tier,
    prepared: Prepared,
) {
    let Some(client) = llm.as_ref() else {
        emit_answer_error(
            app,
            AnswerErrorPayload {
                req_id,
                kind: "config".into(),
                message: "API key not configured".into(),
                retryable: false,
            },
        );
        rt.state = OrchestratorState::Idle;
        emit_status(app, StatusUi::Idle);
        return;
    };
  let cancel = rt
        .active
        .as_ref()
        .map(|a| a.cancel.clone())
        .unwrap_or_default();
    let history = rt.session.turns_for_prompt();
    let note = rt.session.follow_up_note().to_string();
    let mut token_rx = client.spawn_stream(cfg, &prepared, &history, &note, tier, req_id, cancel);
    rt.state = OrchestratorState::Streaming;
    while let Some(ev) = token_rx.recv().await {
        dispatch_token(app, cfg, _cache, rt, ev).await;
        if matches!(rt.state, OrchestratorState::Idle) {
            break;
        }
    }
}

async fn dispatch_token(
    app: &AppHandle,
    cfg: &Arc<PipelineConfig>,
    cache: &Arc<AnswerCache>,
    rt: &mut Runtime,
    event: TokenEvent,
) {
    match event {
        TokenEvent::Start { req_id, model } => {
            emit_answer_start(
                app,
                AnswerStartPayload { req_id, model },
            );
        }
        TokenEvent::Delta(text) => {
            if let Some(active) = rt.active.as_mut() {
                active.answer_buf.push_str(&text);
                emit_answer_delta(app, active.req_id, &text);
            }
        }
        TokenEvent::Done(usage) => {
            let (req_id, buf, tier, prepared, hash) = if let Some(active) = rt.active.take() {
                let hash = active.prepared.as_ref().map(|p| p.hash).unwrap_or(0);
                (
                    active.req_id,
                    active.answer_buf,
                    active.tier,
                    active.prepared,
                    hash,
                )
            } else {
                return;
            };
            let total = usage.input_tokens; // placeholder timing
            let ttft = 0u64;
            emit_answer_done(app, req_id, usage, ttft, total);

            let read_line = buf.lines().next().unwrap_or("").to_string();
            if let Some(p) = prepared {
                rt.session.push_turn(
                    read_line.clone(),
                    p.ocr.clone(),
                    buf.clone(),
                    p.webp.clone(),
                );
                cache.put(
                    hash,
                    CachedAnswer {
                        model: tier.model(cfg).to_string(),
                        text: buf.clone(),
                        read_line: read_line.clone(),
                    },
                );
                if let Ok(conn) = db::open() {
                    let _ = db::insert_turn(
                        &conn,
                        &req_id.to_string(),
                        hash,
                        tier.model(cfg),
                        &read_line,
                        &p.ocr.as_ref().map(|o| o.0.as_str()).unwrap_or(""),
                        &buf,
                    );
                }
            }
            rt.state = OrchestratorState::Idle;
            emit_status(app, StatusUi::Idle);
        }
        TokenEvent::Error(e) => {
            let req_id = rt.active.take().map(|a| a.req_id).unwrap_or_else(Uuid::new_v4);
            let (kind, retryable) = match e {
                LlmError::Offline => ("offline", false),
                LlmError::RateLimit => ("rate_limit", true),
                LlmError::Server => ("server", true),
                LlmError::Cancelled => ("cancelled", true),
                _ => ("error", false),
            };
            emit_answer_error(
                app,
                AnswerErrorPayload {
                    req_id,
                    kind: kind.into(),
                    message: format!("{e}"),
                    retryable,
                },
            );
            rt.state = OrchestratorState::Idle;
            emit_status(app, StatusUi::Idle);
        }
    }
}

// Fix Usage::default for cache path
impl Default for Usage {
    fn default() -> Self {
        Usage {
            input_tokens: 0,
            output_tokens: 0,
        }
    }
}