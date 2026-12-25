# -*- coding: utf-8 -*-
"""Класс widget-mode на html/body при режиме виджета."""
import re

p = r"X:\Strata\Workspace\wattledger\ui\index.html"
s = open(p, encoding="utf-8").read()

old = "    document.documentElement.style.background = 'transparent';"
new = ("    document.documentElement.classList.add('widget-mode');\n"
       "    document.body.classList.add('widget-mode');\n"
       "    document.documentElement.style.background = 'transparent';")
print("cnt:", s.count(old))
if s.count(old) == 1:
    s = s.replace(old, new, 1)
    open(p, "w", encoding="utf-8").write(s)
    print("ok")
else:
    raise SystemExit("якорь не найден уникально")

m = re.findall(r"<script>(.*?)</script>", s, re.S)
open(r"X:\Strata\Workspace\wattledger\tools\_check.js", "w", encoding="utf-8").write("\n".join(m))
