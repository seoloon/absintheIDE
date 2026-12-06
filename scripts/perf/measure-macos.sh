#!/usr/bin/env bash
# Phase 1 measurements on macOS (release build: pnpm tauri build --no-bundle).
# Usage: scripts/perf/measure-macos.sh <100k-line file> [runs=5]
# Startup (home window), then memory: 1 window with the big file and a terminal; then + 1 window.
# WebKit runs pages in XPC services (com.apple.WebKit.*) that are NOT children of the app:
# they are identified as the WebKit processes that appeared after launch.
set -euo pipefail
BIG="${1:?usage: measure-macos.sh <big file> [runs]}"; RUNS="${2:-5}"
HERE="$(cd "$(dirname "$0")" && pwd)"
EXE="${EXE:-$HERE/../../target/release/absinthe}"
CSV="$HOME/Library/Application Support/com.seoloon.absinthe/metrics.csv"
lines() { [ -f "$CSV" ] && wc -l < "$CSV" | tr -d ' ' || echo 0; }
# Wait until the process is really gone: a launch while it lingers is forwarded to it (single instance).
stop_app() { pkill -x absinthe 2>/dev/null || true; while pgrep -x absinthe >/dev/null; do sleep 0.1; done; sleep 1; }
webkit_pids() { pgrep -f 'com.apple.WebKit\.(WebContent|Networking|GPU)' | sort || true; }
# Physical footprint in MB (what Activity Monitor calls "Memory"). Fails loudly instead of counting 0.
footprint_mb() {
  local v
  v=$(footprint -p "$1" 2>&1 | awk '/phys_footprint:/ {v=$2; u=$3} END { if (u ~ /GB/) v*=1024; if (u ~ /KB/) v/=1024; print v+0 }')
  if [ -z "$v" ] || [ "$v" = 0 ]; then
    echo "ERREUR : footprint n'a rien renvoyé pour le processus $1 ($(ps -o comm= -p "$1")). Relancer avec sudo ?" >&2
    exit 1
  fi
  echo "$v"
}
# All descendants of a pid (the shell started by the integrated terminal, and its children).
descendants() { local c; for c in $(pgrep -P "$1"); do echo "$c"; descendants "$c"; done; }
now_ms() { perl -MTime::HiRes=time -e 'printf "%d\n", time*1000'; }
# A fresh project folder each time, so no saved layout changes the scenario.
new_project() { local d; d=$(mktemp -d "${TMPDIR:-/tmp}/absinthe-perf-XXXXXX"); cp "$BIG" "$d/big.rs"; echo "$d"; }

stop_app
echo "== Démarrage ($RUNS lancements, fenêtre d'accueil) =="
walls=()
for i in $(seq 1 "$RUNS"); do
  before=$(lines); t0=$(now_ms)
  env -u ABSINTHE_PERF_FILE -u ABSINTHE_PERF_TERMINAL -u ABSINTHE_PERF_EXTRA_WINDOWS ABSINTHE_PERF=1 "$EXE" >/dev/null 2>&1 &
  while [ "$(lines)" -le "$before" ] && [ $(( $(now_ms) - t0 )) -lt 20000 ]; do sleep 0.01; done
  wall=$(( $(now_ms) - t0 ))
  if [ "$(lines)" -le "$before" ]; then echo "ERREUR : l'application n'a pas écrit sa métrique de démarrage en 20 s" >&2; exit 1; fi
  rust=$(tail -1 "$CSV" | cut -d, -f2)
  echo "run $i : ${wall} ms (depuis main : ${rust%.*} ms)"; walls+=("$wall")
  stop_app
done
median=$(printf '%s\n' "${walls[@]}" | sort -n | sed -n "$(( (RUNS + 1) / 2 ))p")
echo "Médiane : ${median} ms (budget < 1500)"

measure() { # $1 = extra windows
  stop_app; pre=$(webkit_pids); proj=$(new_project)
  ABSINTHE_PERF=1 ABSINTHE_PERF_FILE="$proj/big.rs" ABSINTHE_PERF_TERMINAL=1 ABSINTHE_PERF_EXTRA_WINDOWS="$1" "$EXE" "$proj" >/dev/null 2>&1 & app=$!
  sleep 10
  # Note: WebKit processes started by OTHER apps (Safari, Mail…) during these 10 s would be counted too: keep them closed.
  new=$(comm -13 <(echo "$pre") <(webkit_pids))
  total=$(footprint_mb "$app") || exit 1; n=1
  for p in $new $(descendants "$app"); do v=$(footprint_mb "$p") || exit 1; total=$(echo "$total + $v" | bc); n=$((n+1)); done
  echo "$total $n"
}
echo "== Mémoire : 1 fenêtre, fichier de 100 000 lignes, 1 terminal =="
read -r m1 n1 < <(measure 0) || exit 1; [ -n "${m1:-}" ] || exit 1; echo "Total : ${m1} Mo sur ${n1} processus (budget < 300)"
echo "== Mémoire : même chose + 1 fenêtre =="
read -r m2 n2 < <(measure 1) || exit 1; [ -n "${m2:-}" ] || exit 1; echo "Total : ${m2} Mo sur ${n2} processus ; fenêtre supplémentaire : $(echo "$m2 - $m1" | bc) Mo (budget < 80)"
stop_app
