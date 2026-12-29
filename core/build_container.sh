#!/usr/bin/env bash
# Build the aisp-cli image from the repository root (ENGINE=docker to use Docker).
set -euo pipefail
cd "$(dirname "$0")/.."
engine="${ENGINE:-podman}"
"$engine" build -f core/Dockerfile -t aisp-cli .
"$engine" run --rm aisp-cli --version
