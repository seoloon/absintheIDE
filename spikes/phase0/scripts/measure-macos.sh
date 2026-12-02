#!/usr/bin/env bash
# Phase 0 measurements on macOS (release build).
# Usage: scripts/measure-macos.sh <path to 100k-line file> [runs=5]
# WebKit runs pages in XPC services (com.apple.WebKit.*) that are NOT children of the app:
# they are identified as the WebKit processes that appeared after launch.
set -euo pipefail
BIG="${1:?usage: measure-macos.sh <big file> [runs]}"; RUNS="${2:-5}"
HERE="$(cd "$(dirname "$0")" && pwd)"
EXE="${EXE:-$HERE/../src-tauri/target/release/phase0}"
CSV="$HOME/Library/Application Support/dev.coresys.absinthe.spike/metrics.csv"
lines() { [ -f "$CSV" ] && wc -l < "$CSV" | tr -d ' ' || echo 0; }
stop_app() { pkill -x phase0 2>/dev/null || true; sleep 1; }
webkit_pids() { pgrep -f 'com.apple.WebKit\.(WebContent|Networking|GPU)' | sort || true; }
# Physical footprint in MB (what Activity Monitor calls "Memory").
footprint_mb() { footprint -p "$1" 2>/dev/null | awk '/phys_footprint:/ {v=$2; u=$3} END { if (u ~ /GB/) v*=1024; if (u ~ /KB/) v/=1024; print v+0 }'; }
now_ms() { python3 -c 'import time; print(int(time.time()*1000))'; }

stop_app
echo "== Démarrage ($RUNS lancements, fenêtre vide) =="
walls=()
for i in $(seq 1 "$RUNS"); do
  before=$(lines); t0=$(now_ms)
  env -u SPIKE_OPEN -u SPIKE_TERMINAL -u SPIKE_EXTRA_WINDOWS "$EXE" >/dev/null 2>&1 &
  while [ "$(lines)" -le "$before" ] && [ $(( $(now_ms) - t0 )) -lt 20000 ]; do sleep 0.01; done
  wall=$(( $(now_ms) - t0 )); rust=$(tail -1 "$CSV" | cut -d, -f2)
  echo "run $i : ${wall} ms (depuis main : ${rust%.*} ms)"; walls+=("$wall")
  stop_app
done
median=$(printf '%s\n' "${walls[@]}" | sort -n | sed -n "$(( (RUNS + 1) / 2 ))p")
echo "Médiane : ${median} ms (budget < 1500)"

measure() { # $1 = extra windows
  stop_app; pre=$(webkit_pids)
  SPIKE_OPEN="$BIG" SPIKE_TERMINAL=1 SPIKE_EXTRA_WINDOWS="$1" "$EXE" >/dev/null 2>&1 & app=$!
  sleep 10
  new=$(comm -13 <(echo "$pre") <(webkit_pids))
  total=$(footprint_mb "$app"); n=1
  for p in $new; do total=$(echo "$total + $(footprint_mb "$p")" | bc); n=$((n+1)); done
  echo "$total $n"
}
echo "== Mémoire : 1 fenêtre, 1 fichier, 1 terminal =="
read -r m1 n1 < <(measure 0); echo "Total : ${m1} Mo sur ${n1} processus (budget < 300)"
echo "== Mémoire : + 1 fenêtre vide =="
read -r m2 n2 < <(measure 1); echo "Total : ${m2} Mo sur ${n2} processus ; fenêtre supplémentaire : $(echo "$m2 - $m1" | bc) Mo (budget < 80)"
stop_app
