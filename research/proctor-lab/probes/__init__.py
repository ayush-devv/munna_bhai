from .c1_affinity import run as c1
from .c2_screenshot import run as c2
from .c3_process import run as c3
from .c4_window_title import run as c4
from .c5_network import run as c5

PROBE_RUNNERS = {
    "C1_capture_api_applied": c1,
    "C2_display_screenshot": c2,
    "C3_process_enum": c3,
    "C4_window_title": c4,
    "C5_anthropic_egress": c5,
}