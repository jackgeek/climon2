# Prints a digest of one results folder of issue #976's probe.
#   python brief.py <folder>
import json, pathlib, sys

def short(entries):
    return ", ".join(f"{e['label']}={e.get('state', e.get('in_job'))}" for e in entries)

for path in sorted(pathlib.Path(sys.argv[1]).glob("*.jsonl")):
    print(f"== {path.name}")
    for raw in path.read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            e = json.loads(raw)
        except ValueError:
            print("   (not JSON)", raw[:200]); continue
        ev = e.get("ev")
        if ev == "host-start": print("   driver in a job:", e["driver_in_a_job"], "| outer job:", e["outer_job"], "| assign error:", e["assign_error"])
        elif ev == "setup": print("   host in a job:", e["host_in_a_job"], "| end:", e["end"], "| handle list:", e["handle_list"])
        elif ev == "plugin-start": print("   plugin start ok:", e["ok"], e["win32_error"], "assign error:", e["assign_error"])
        elif ev == "plugin-started": print("   plugin console:", e["console"])
        elif ev == "child-start": print(f"   child {e['label']}: ok={e['ok']} error={e['win32_error']} assign_error={e['assign_to_nested_job_error']}")
        elif ev == "child-ready": print(f"   {e['who']} console window {e['console']['console_window']} visible={e['console']['console_window_visible']} shares with {e['console']['processes_on_this_console']}")
        elif ev == "ctrl-event-received": print(f"   CTRL EVENT type {e['type']} received by {e['who']}")
        elif ev in ("ctrl-break-sent", "after-ctrl-break", "nested-job-terminated", "nested-job-membership", "plugin-ready-seen", "ctrl-break-stop", "terminate-process", "waited-for-exit", "poll-changed", "poll-end", "provider-start", "askpass-pipe", "plugin-saw-end-of-file"):
            print("  ", ev, {k: v for k, v in e.items() if k not in ("ev", "who", "alive_just_after")})
        elif ev == "askpass-question": print("   QUESTION", json.dumps(e["from_helper"]), "answered:", e["answered"])
        elif ev == "provider-up": print("   provider up:", {k: v for k, v in e.items() if k not in ("ev", "who")})
        elif ev == "provider-job-terminated": print("   before job end:", short(e["alive_before"]), "| after:", short(e["alive_after"]))
        elif ev == "provider-output": print("   stdout:", e["stdout_tail"][-1500:], "\n   stderr:", e["stderr_tail"][-1500:])
        elif ev == "tree": print("   tree:", [(p["name"], p["pid"], p["ppid"]) for p in e["tree"]])
        elif ev == "job-membership": print("   in the host's job:", short(e["in_the_hosts_job"]))
        elif ev == "windows": print("   new visible windows:", e["new_visible_windows"], "| of the tree:", e["visible_windows_of_the_tree"])
        elif ev == "handles":
            for kind in ("marker_file", "marker_event"):
                print(f"   {kind}:", ", ".join(f"{m['label']}={m['result']['handles_to_the_marker']}/{m['result']['handles_examined']}" for m in e[kind]))
        elif ev in ("end", "end-later"): print(f"   END {e['kind']}:", {k: v for k, v in e.items() if k in ("call_ok", "plugin_exit_code", "plugin_exited_after_ms")}, short(e.get("alive_after_1s", e.get("alive", []))))
        elif ev == "plugin-stderr": print("   stderr:", e["text"])
