"""Prints one compact block per .jsonl result of issue #980's probe."""
import json
import pathlib
import sys


def states(items):
    return ", ".join(f"{i['label']}={i.get('state', i.get('in_job'))}" for i in items)


for path in sorted(pathlib.Path(sys.argv[1]).glob(sys.argv[2] if len(sys.argv) > 2 else "*.jsonl")):
    events = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.startswith("{")]
    print(f"== {path.name}")
    for e in events:
        ev = e["ev"]
        if ev == "start":
            print("  start:", "ok" if e["ok"] else f"error {e['win32_error']}", "pid", e["pid"])
        elif ev == "assign":
            print("  assign:", "ok" if e["ok"] else f"error {e['win32_error']}")
        elif ev == "out":
            text = e["text"]
            if e["stream"] == "stderr" or not text.startswith("{"):
                print(f"  {e['stream']} at {e['t_ms']} ms: {e['hex'][:240]} | {text[:300]!r}")
            else:
                print(f"  stdout at {e['t_ms']} ms: json, ends {e['hex'][-5:]}")
                try:
                    first = json.loads(text.splitlines()[0])
                    if "argv" in first:
                        keep = ("argv", "cwd", "executable", "base_executable", "path0", "stdout_encoding",
                                "stdin_encoding", "utf8_mode", "version", "pid", "ppid", "request")
                        print("   ", {k: first[k] for k in keep if k in first})
                    else:
                        print("   ", first)
                except Exception:
                    print("   ", repr(text[:300]))
        elif ev == "started-process-exited":
            print(f"  started process exited: {e['exit_code']} ({e['exit_code_hex']}) at {e['t_ms']} ms")
        elif ev == "conversation":
            print("  conversation:", e["whole_lines"], "lines", e["line_endings"], "timed out" if e["timed_out"] else "")
        elif ev == "who-answers":
            print("  answering is started:", e["answering_is_the_started_process"])
            for p in e["tree"]:
                print(f"    tree {p['pid']} <- {p['ppid']} {p['image']}")
            for p in e["new_processes_outside_the_tree"]:
                print(f"    outside {p['pid']} <- {p['ppid']} {p['image']}")
        elif ev == "job-membership":
            print("  in host's job:", states(e["in_the_hosts_job"]))
            print("  in any job:   ", states(e["in_any_job"]))
        elif ev == "windows":
            print("  new visible windows:", e["new_visible_windows"])
        elif ev == "handles":
            print("  marker handles:", ", ".join(
                f"{m['label']}={m['result']['handles_to_the_marker'] if isinstance(m['result'], dict) else m['result']}"
                for m in e["marker"]))
        elif ev == "files":
            print("  files:", e["script_says"], "| real path:", e["b_at_the_real_path"], "| package:", e["b_in_a_package_folder"])
        elif ev in ("end", "end-later"):
            extra = f" eof seen={e['script_reported_end_of_file']}" if "script_reported_end_of_file" in e else ""
            print(f"  {e['kind']}:{extra}", states(e.get("alive_after_1s", e.get("alive"))))
