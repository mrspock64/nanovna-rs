#!/usr/bin/env python3
"""Add Swedish strings to src/gui/sv_table.rs. Usage: add_sv.py file.json  ({"English": "Svenska", ...}).
Skips keys that already exist."""
import json, sys, re
p = "src/gui/sv_table.rs"
s = open(p).read()
new = json.load(open(sys.argv[1]))
def lit(x): return json.dumps(x, ensure_ascii=False)
add = ""
for k, v in new.items():
    if f"        {lit(k)} =>" in s:
        continue
    add += f"        {lit(k)} => {lit(v)},\n"
s = s.replace("        _ => return None,", add + "        _ => return None,")
open(p, "w").write(s)
print("added", add.count("\n"))
