# -*- coding: utf-8 -*-
# Патч index.html: убираем alert() из кнопки "Трей" (замена — текст в wsStatus).
import io, sys

P = r"X:\Strata\Workspace\wattledger\ui\index.html"
with io.open(P, "r", encoding="utf-8") as f:
    s = f.read()

old = "        alert('Меню трея WattLedger:\\n• Открыть главное окно\\n• Показать/скрыть виджет\\n• Выход');"
new = "        var st=$('wsStatus'); if (st) st.innerHTML = '<span class=\"dot-amber\"></span> трей: Открыть / Виджет / Выход — меню по клику по иконке в трее';"

n = s.count(old)
if n != 1:
    print("NOT FOUND, count =", n); sys.exit(1)
s = s.replace(old, new)

# контрольная проверка: alert больше нет
if "alert(" in s:
    print("alert( остался"); sys.exit(2)

with io.open(P, "w", encoding="utf-8", newline="") as f:
    f.write(s)
print("OK: alert удалён, заменён на wsStatus-подсказку")
