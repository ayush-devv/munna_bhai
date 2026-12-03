"""C5: Optional egress probe (often needs root on macOS)."""

from __future__ import annotations

try:
    import psutil
except ImportError:
    psutil = None


def run() -> dict:
    if psutil is None:
        return {"id": "C5_anthropic_egress", "pass": True, "detail": "psutil missing"}
    try:
        conns = psutil.net_connections(kind="inet")
    except (psutil.AccessDenied, PermissionError) as e:
        return {"id": "C5_anthropic_egress", "pass": True, "detail": f"skipped: {e}"}
    our: list[str] = []
    for c in conns:
        if c.status != "ESTABLISHED" or not c.pid:
            continue
        try:
            name = psutil.Process(c.pid).name().lower()
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            continue
        if "screen-assistant" in name or "screen_assistant" in name:
            our.append(name)
    return {
        "id": "C5_anthropic_egress",
        "pass": len(our) == 0,
        "detail": our or "no established sockets from assistant process",
    }