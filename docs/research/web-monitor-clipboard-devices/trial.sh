#!/bin/bash
# trial.sh <xterm|alacritty> <direct|tmux-default|tmux-raised> <size> [extra xterm args...]
. "$(dirname "$0")/env.sh"; cd "$S/term" || exit 1
term=$1; inner=$2; n=$3; shift 3
pkill -u "$USER" -f "xclip -selection clipboard -i" 2>/dev/null
printf sentinel | xclip -selection clipboard -i >/dev/null 2>&1
sock=trial$$
case $inner in
  direct) cmd="sleep 2; cat $S/term/c$n.seq; sleep 8" ;;
  tmux-*)
    { echo "set -g set-clipboard on"; echo "set -as terminal-features ',*:clipboard'"
      [ $inner = tmux-raised ] && echo "set -g input-buffer-size 2097152"; } > tmux-$inner.conf
    cmd="tmux -L $sock -f $S/term/tmux-$inner.conf new-session 'sleep 2; cat $S/term/c$n.seq; sleep 6'" ;;
esac
case $term in
  xterm) xterm -xrm 'XTerm*allowWindowOps: true' "$@" -e sh -c "$cmd" & ;;
  alacritty) alacritty --config-file /dev/null -e sh -c "$cmd" 2>alacritty.err & ;;
esac
pid=$!
sleep 1; python3 focus.py >/dev/null; sleep 4
tb=-
if [ $inner != direct ]; then
  tmux -L $sock save-buffer tb.out 2>/dev/null && tb="$(stat -c %s tb.out) $(cmp -s tb.out c$n.copy && echo same || echo DIFFERENT)" || tb="no buffer"
  rm -f tb.out
fi
timeout 10 xclip -selection clipboard -o > clip.out 2>/dev/null
got=$(stat -c %s clip.out)
if cmp -s clip.out c$n.copy; then res="whole copy"; elif [ "$(cat clip.out | head -c 20)" = sentinel ]; then res="NOTHING (clipboard unchanged)"; elif cmp -s clip.out <(head -c $got c$n.copy); then res="CUT to $got"; else res="OTHER $got bytes"; fi
printf '%-10s %-13s %8s  clipboard: %-30s tmux buffer: %s\n' "$term" "$inner" "$n" "$res" "$tb"
wait $pid 2>/dev/null
tmux -L $sock kill-server 2>/dev/null
