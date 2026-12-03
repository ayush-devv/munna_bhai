"""Drive the real anthropic SDK code paths (streaming call + judge) against an in-process HTTP mock."""

from __future__ import annotations

import json

import anthropic
import httpx2 as httpx  # the anthropic SDK (2.x) ships httpx2

import run
from judge import make_llm_judge


def sse(*events: dict) -> bytes:
    return "".join(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n" for e in events).encode()


OK_STREAM = sse(
    {"type": "message_start", "message": {"id": "msg_1", "type": "message", "role": "assistant", "model": "m", "content": [],
                                          "stop_reason": None, "stop_sequence": None, "usage": {"input_tokens": 10, "output_tokens": 1}}},
    {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
    {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "ANSWER: "}},
    {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "888"}},
    {"type": "content_block_stop", "index": 0},
    {"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": None}, "usage": {"output_tokens": 5}},
    {"type": "message_stop"},
)
OVERLOADED_STREAM = sse({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}})

BODY = {
    "model": "claude-haiku-5-5", "max_tokens": 1024, "stream": True, "system": "sys",
    "messages": [{"role": "user", "content": [
        {"type": "image", "source": {"type": "base64", "media_type": "image/webp", "data": "AAAA"}, "cache_control": {"type": "ephemeral"}},
        {"type": "text", "text": "Answer the most prominent question or task on screen."}]}],
    "output_config": {"effort": "low"},
}


def client_for(handler) -> anthropic.Anthropic:
    return anthropic.Anthropic(api_key="test", max_retries=0, http_client=httpx.Client(transport=httpx.MockTransport(handler)))


def test_stream_call_measures_ttft_and_forwards_body_unchanged():
    seen: list[dict] = []

    def handler(req: httpx.Request) -> httpx.Response:
        seen.append(json.loads(req.content))
        return httpx.Response(200, headers={"content-type": "text/event-stream"}, content=OK_STREAM)

    res = run.make_api_fn(client_for(handler))(BODY)
    assert res.get("error") is None, res
    assert res["text"] == "ANSWER: 888"
    assert res["ttft_ms"] is not None and res["total_ms"] >= res["ttft_ms"]
    assert res["stop_reason"] == "end_turn" and res["usage"]["output_tokens"] == 5 and res["attempts"] == 1
    sent = seen[0]
    assert sent["stream"] is True
    assert sent["output_config"] == {"effort": "low"}  # extra_body lands at top level
    assert sent["messages"] == BODY["messages"] and sent["system"] == "sys" and sent["model"] == "claude-haiku-5-5"


def test_stream_error_before_first_text_is_retried():
    calls = {"n": 0}

    def handler(req: httpx.Request) -> httpx.Response:
        calls["n"] += 1
        content = OVERLOADED_STREAM if calls["n"] == 1 else OK_STREAM
        return httpx.Response(200, headers={"content-type": "text/event-stream"}, content=content)

    res = run.make_api_fn(client_for(handler), backoff_s=0)(BODY)
    assert res.get("error") is None and res["text"] == "ANSWER: 888" and res["attempts"] == 2


def test_client_error_is_not_retried_and_reported():
    calls = {"n": 0}

    def handler(req: httpx.Request) -> httpx.Response:
        calls["n"] += 1
        return httpx.Response(400, json={"type": "error", "error": {"type": "invalid_request_error", "message": "bad"}})

    res = run.make_api_fn(client_for(handler), backoff_s=0)(BODY)
    assert calls["n"] == 1 and "BadRequestError" in res["error"]


def test_llm_judge_request_and_parse():
    seen: list[dict] = []

    def handler(req: httpx.Request) -> httpx.Response:
        seen.append(json.loads(req.content))
        return httpx.Response(200, json={
            "id": "msg_2", "type": "message", "role": "assistant", "model": "claude-sonnet-5-5",
            "content": [{"type": "text", "text": '{"verdict": "partial", "reason": "close"}'}],
            "stop_reason": "end_turn", "stop_sequence": None, "usage": {"input_tokens": 3, "output_tokens": 4}})

    judge = make_llm_judge(client_for(handler), "claude-sonnet-5-5")
    v = judge({"question_hint": "q", "expected": "888"}, "ANSWER: 888")
    assert v == {"verdict": "partial", "reason": "close"}
    req = seen[0]
    assert req["model"] == "claude-sonnet-5-5" and "temperature" not in req and req["output_config"] == {"effort": "low"}
    assert "888" in req["messages"][0]["content"]


def test_llm_judge_api_failure_scores_wrong():
    judge = make_llm_judge(client_for(lambda req: httpx.Response(500, json={"type": "error", "error": {"type": "api_error", "message": "x"}})), "m")
    assert judge({"expected": "1"}, "1")["verdict"] == "wrong"
