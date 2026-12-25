# -*- coding: utf-8 -*-
"""Фиксы потерянных кавычек после патча + проверка синтаксиса JS."""
import re

p = r"X:\Strata\Workspace\wattledger\ui\index.html"
s = open(p, encoding="utf-8").read()

fixes = [
    ("HW.gpu.temp + ' °C') · ' + HW.gpu.watts + ' W'",
     "HW.gpu.temp + ' °C · ' + HW.gpu.watts + ' W')"),
    ("id=\"gpuTempVal\">' + (g.temp === null ? '— °C' : g.temp + ' °C')</div></div>'",
     "id=\"gpuTempVal\">' + (g.temp === null ? '— °C' : g.temp + ' °C') + '</div></div>'"),
    ("id=\"cpuTempVal\">' + (c.temp === null ? '— °C' : c.temp + ' °C')</div></div>'",
     "id=\"cpuTempVal\">' + (c.temp === null ? '— °C' : c.temp + ' °C') + '</div></div>'"),
]
for old, new in fixes:
    n = s.count(old)
    if n == 1:
        s = s.replace(old, new, 1)
        print("fixed:", n, "->", new[:30])
    elif n == 0 and s.count(new) == 1:
        print("already fixed:", new[:30])
    else:
        print("NOT FOUND (n=%d)" % n, old[:40])
        raise SystemExit("anchor lost")

open(p, "w", encoding="utf-8").write(s)
m = re.findall(r"<script>(.*?)</script>", s, re.S)
open(r"X:\Strata\Workspace\wattledger\tools\_check.js", "w", encoding="utf-8").write("\n".join(m))
print("js block len:", sum(len(x) for x in m))
