#!/usr/bin/env bash
# Runs the probe inside a detached tmux server on Linux, as the sampler
# would on Windows: reads tmux's pane title at each title mark, its paste
# buffer after each OSC 52 write, and the pane's cells with their SGR at the
# colour and glyph steps. tmux is a terminal emulator in its own right, so
# this shows the probe working and what tmux does; it says nothing about
# Windows. The mouse step needs a real pointer and is not run.
#
# Usage: scripts/linux-tmux.sh   (from probes/terminal-look, after cargo build --release)
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
probe="$here/target/release/probe"
tag="linux-tmux-$(tmux -V | tr -d ' ')"
out="$here/results/$tag.jsonl"
sync=$(mktemp -d)
sock="c2probe-$$"
trap 'tmux -L "$sock" kill-server 2>/dev/null || true; rm -rf "$sync"' EXIT
rm -f "$out"

tmux -L "$sock" -f /dev/null new-session -d -s probe -x 100 -y 30 \
  "sleep 0.5; '$probe' --out '$out' --sync '$sync' --wait 20000 env queries colours glyphs title clipboard; sleep 0.5"
tmux -L "$sock" select-pane -t probe -T "c2probe original title"
tmux -L "$sock" set -g set-clipboard on
tmux -L "$sock" set -g default-terminal tmux-256color
note() { printf '%s\n' "$1" >> "$out"; }
note "{\"sampler\":\"linux-tmux\",\"tmux\":\"$(tmux -V)\",\"kernel\":\"$(uname -sr)\"}"

seen=0
for _ in $(seq 1 1200); do
  [ -f "$out" ] || { sleep 0.1; continue; }
  mapfile -t ready < <(grep -o '"ready":"[^"]*"' "$out" | cut -d'"' -f4)
  while [ "$seen" -lt "${#ready[@]}" ]; do
    step=${ready[$seen]}; seen=$((seen + 1))
    case "$step" in
      title-*)
        t=$(tmux -L "$sock" display -p -t probe '#{pane_title}')
        note "$(jq -cn --arg s "$step" --arg t "$t" '{sampled:$s, pane_title:$t}')" ;;
      clipboard-*-before)
        tmux -L "$sock" set-buffer -b c2probe "c2probe-sentinel" ;;
      clipboard-*)
        size=${step#clipboard-}
        got=$(tmux -L "$sock" show-buffer 2>/dev/null || true)
        want=$("$probe" payload --size "$size")
        note "$(jq -cn --arg s "$step" --argjson n "${#got}" --arg same "$([ "$got" = "$want" ] && echo yes || echo no)" \
          '{sampled:$s, buffer_bytes:$n, equals_payload:$same}')" ;;
      colours|glyphs)
        cells=$(tmux -L "$sock" capture-pane -p -e -t probe | head -16)
        note "$(jq -cn --arg s "$step" --arg c "$cells" '{sampled:$s, capture_pane_e:$c}')" ;;
    esac
    touch "$sync/$step.done"
  done
  grep -q '"probe":"end"' "$out" && break
  sleep 0.1
done
grep -q '"probe":"end"' "$out" || { echo "probe did not finish; see $out" >&2; exit 1; }
echo "wrote $out"
