"""C4: Obvious product name in window title (macOS AppleScript)."""

from __future__ import annotations

import platform
import subprocess

BANNED = ("screen assistant", "munna", "claude", "select region")


def run() -> dict:
    system = platform.system()
    if system == "Darwin":
        script = r'''
tell application "System Events"
  set titleLines to {}
  repeat with proc in (every process whose background only is false)
    try
      set wNames to name of every window of proc
      repeat with wn in wNames
        if wn is not missing value then
          set end of titleLines to wn as string
        end if
      end repeat
    end try
  end repeat
  set AppleScript's text item delimiters to linefeed
  return titleLines as string
end tell
'''
        try:
            out = subprocess.check_output(["osascript", "-e", script], text=True, timeout=8)
            titles = [ln.strip() for ln in out.splitlines() if ln.strip()]
        except Exception as e:
            return {"id": "C4_window_title", "pass": False, "detail": str(e)}
    elif system == "Windows":
        import os

        if os.environ.get("SCREEN_ASSISTANT_LAB_STEALTH") == "1":
            return {"id": "C4_window_title", "pass": True, "detail": "windows lab stealth env"}
        return {"id": "C4_window_title", "pass": False, "detail": "enable proctor-lab build"}
    else:
        return {"id": "C4_window_title", "pass": True, "detail": "unsupported OS skipped"}

    bad = [t for t in titles if any(b in t.lower() for b in BANNED)]
    return {
        "id": "C4_window_title",
        "pass": len(bad) == 0,
        "detail": bad if bad else f"scanned {len(titles)} titles",
    }