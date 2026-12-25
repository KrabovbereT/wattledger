# -*- coding: utf-8 -*-
"""Проверка реального JSON wattledger-service: snapshot, get_config, history_list."""
import asyncio, json, sys
import websockets

async def main():
    async with websockets.connect("ws://127.0.0.1:8765") as ws:
        # snapshot
        raw = await asyncio.wait_for(ws.recv(), timeout=5)
        d = json.loads(raw)
        keys = sorted(d.keys())
        print("SNAPSHOT keys:", keys)
        print("cpu:", d.get("cpu"))
        g = d.get("gpu")
        print("gpu[0]:", g[0] if isinstance(g, list) and g else g)
        for k in ("ram_w","disks_w","nic_w","board_w","psu_eff","ext_w","dc_w","ac_w","day_kwh","price_rub_kwh"):
            print(k, "=", d.get(k))

        await ws.send(json.dumps({"cmd":"get_config"}))
        raw = await asyncio.wait_for(ws.recv(), timeout=5)
        print("CONFIG:", raw[:400])

        await ws.send(json.dumps({"cmd":"history_list","days":7,"months":6,"years":2}))
        raw = await asyncio.wait_for(ws.recv(), timeout=5)
        d2 = json.loads(raw)
        print("HIST type:", d2.get("type"), "days:", len(d2.get("days",[])),
              "first day:", d2.get("days",[{}])[0] if d2.get("days") else None,
              "months:", len(d2.get("months",[])), "years:", len(d2.get("years",[])))

        await ws.send(json.dumps({"cmd":"set_config","settings":{"psu_efficiency_pct":88}}))
        raw = await asyncio.wait_for(ws.recv(), timeout=5)
        print("SET_CONFIG:", raw[:200])

asyncio.run(main())
