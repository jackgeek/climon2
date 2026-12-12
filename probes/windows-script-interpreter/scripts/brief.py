"""Prints a few lines per .jsonl result of issue #980's probe."""
import json
import ntpath
import pathlib
import sys


def flags(items, key):
    return " ".join(f"{i['label'].replace('descendant ', '')}={str(i.get(key))[:22]}" for i in items)


for path in sorted(pathlib.Path(sys.argv[1]).glob(sys.argv[2] if len(sys.argv) > 2 else "*.jsonl")):
    events = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.startswith("{")]
    head, rest = [path.stem], []
    merged = []
    for e in events:
        plain = e["ev"] == "out" and not e["text"].startswith("{")
        if plain and merged and merged[-1].get("plain") == e["stream"]:
            merged[-1]["text"] += e["text"]
            merged[-1]["hex"] += " " + e["hex"]
            continue
        merged.append(dict(e, plain=e["stream"]) if plain else e)
    for e in merged:
        ev = e["ev"]
        if ev == "start":
            head.append("start ok" if e["ok"] else f"START ERROR {e['win32_error']}")
        elif ev == "assign":
            head.append("assign ok" if e["ok"] else f"ASSIGN ERROR {e['win32_error']}")
        elif ev == "out":
            text = e["text"]
            if text.startswith('{"request"'):
                first = json.loads(text.splitlines()[0])
                rest.append(f"answer at {e['t_ms']} ms: exe={first['executable']} enc={first.get('stdout_encoding')} "
                            f"ver={first['version'][:8]} path0={ntpath.basename(first.get('path0', '?'))} "
                            f"cwd={ntpath.basename(first['cwd'])} argv1={first['argv'][1:]} request={first['request']!r}")
            elif text.startswith('{"grandchild"'):
                rest.append("files: " + json.dumps(json.loads(text.splitlines()[0])["files"])[:200])
            elif not text.startswith('{"eof"'):
                rest.append(f"{e['stream']} at {e['t_ms']} ms: [{e['hex'][:60]}] {text[:260]!r}")
        elif ev == "started-process-exited":
            rest.append(f"started process exited {e['exit_code']} ({e['exit_code_hex']}) by {e['seen_by_t_ms']} ms")
        elif ev == "conversation":
            head.append(f"{e['whole_lines']} lines {'/'.join(sorted(set(e['line_endings'])))}" + (" TIMED OUT" if e["timed_out"] else ""))
        elif ev == "who-answers":
            head.append(f"answering is started={e['answering_is_the_started_process']}")
            rest.append("tree: " + " | ".join(f"{p['pid']}<-{p['ppid']} {p['image']}" for p in e["tree"]))
            if e["new_processes_outside_the_tree"]:
                rest.append("outside tree: " + " | ".join(f"{p['pid']}<-{p['ppid']} {p['image']}" for p in e["new_processes_outside_the_tree"]))
        elif ev == "job-membership":
            rest.append("host's job: " + flags(e["in_the_hosts_job"], "in_job") + " || any job: " + flags(e["in_any_job"], "in_job"))
        elif ev == "windows":
            rest.append(f"new visible windows: {e['new_visible_windows']}")
        elif ev == "handles":
            rest.append("marker: " + " ".join(
                f"{m['label'].replace('descendant ', '')}={m['result']['handles_to_the_marker'] if isinstance(m['result'], dict) else m['result']}"
                for m in e["marker"]))
        elif ev == "files":
            rest.append(f"b.txt real path={e['b_at_the_real_path']} package={e['b_in_a_package_folder']}")
        elif ev in ("end", "end-later"):
            extra = f" eof seen={e['script_reported_end_of_file']};" if "script_reported_end_of_file" in e else ""
            rest.append(f"END {e['kind']}:{extra} " + flags(e.get("alive_after_1s", e.get("alive")), "state"))
    print("== " + "; ".join(head))
    for line in rest:
        print("   " + line)
