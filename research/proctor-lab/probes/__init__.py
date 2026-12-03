from .c1_affinity import run as c1
from .c2_desktop_capture import run as c2
from .c3_process_windows import run as c3
from .c4_anthropic_egress import run as c4
from .c5_permissions import run as c5
from .c6_behavioral import run as c6
from .c7_lockdown import run as c7

PROBE_RUNNERS = {
    "C1_capture_api_applied": c1,
    "C2_desktop_capture": c2,
    "C3_process_windows": c3,
    "C4_anthropic_egress": c4,
    "C5_permissions_footprint": c5,
    "C6_behavioral": c6,
    "C7_lockdown_browser": c7,
}
