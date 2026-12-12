"""Prints the hits of a pathwalk.json of issue #980's probe, one block per hit."""
import json
import sys

walk = json.loads(open(sys.argv[1], encoding="utf-8").read())


def check(item):
    if not item or "security" not in item:
        return f"({item.get('open_error') if item else 'none'})"
    s = item["security"]
    if "error" in s:
        return f"(security error {s['error']})"
    return (f"owner={s['owner_account']}:{'pass' if s['item6_owner_passes'] else 'FAIL'} "
            f"acl={'pass' if s['item7_access_list_passes'] else 'FAIL ' + '; '.join(s['item7_too_much'])}")


for name in walk["names"]:
    if not name["hits"]:
        print(f"{name['name']}: no hit")
    for hit in name["hits"]:
        f = hit["file"]
        print(f"{name['name']} [PATH entry {hit['path_index']}] {f['path']} len={f.get('length')} attrs={f.get('attributes')} open={f.get('ordinary_open')}")
        print("   file:", check(f), "| folder:", check(hit["folder"]))
        if "reparse" in f:
            r = f["reparse"]
            print(f"   reparse {r.get('tag')} {r.get('kind')} package={r.get('package')} entry={r.get('entry_point')} target={r.get('target')} type={r.get('app_type')} {r.get('print_name', '')}")
            if "target" in hit:
                print("   target:", check(hit["target"]), "| target folder:", check(hit.get("target_folder")))
