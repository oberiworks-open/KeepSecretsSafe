#!/usr/bin/env bash

set -euo pipefail

current_branch="$(git symbolic-ref --quiet --short HEAD || true)"

if [[ "${current_branch}" == "main" ]]; then
  echo "Direct pushes to main are blocked. Push a feature branch and open a pull request." >&2
  exit 1
fi
