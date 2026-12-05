#!/bin/bash
awk '/\.setup\(/,/Ok\(\(\)\)/' "$(dirname "$0")/src/lib.rs" | head -45