# -*- coding: utf-8 -*-
"""Чистка Cargo.toml app: убираем egui/tokio, оставляем wry+tao."""
p = r"X:\Strata\Workspace\wattledger\crates\wattledger-app\Cargo.toml"
s = open(p, encoding="utf-8").read()
new = """[package]
name = "wattledger-app"
version.workspace = true
edition.workspace = true
authors.workspace = true
license.workspace = true
description = "WattLedger App: окно WebView2 (tao + wry) поверх ui/index.html; режим виджета --widget"

[[bin]]
name = "wattledger-app"
path = "src/main.rs"

[dependencies]
tao = "0.38.0"
wry = "0.58.2"
"""
open(p, "w", encoding="utf-8").write(new)
print("Cargo.toml app записан")
print(new)
