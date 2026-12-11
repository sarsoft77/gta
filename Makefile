# LEGO GTA — Makefile для GNU Make (scoop mingw даёт `make` и `mingw32-make`)
#
#   make check    — cargo check (быстрая проверка компиляции)
#   make build    — cargo build --release
#   make run      — закрыть старую игру, собрать, запустить новое окно
#   make kill     — снять процесс gta-lego.exe
#   make clippy   — линтер
#   make clean    — cargo clean
#
# Rust (scoop rustup-gnu) и линковщик (scoop mingw) в PATH по умолчанию нет —
# цели сами подставляют их. Если scoop в другом месте: make USERPROFILE=D:/foo

SHELL := cmd.exe

# корень профиля (или куда установлен scoop) — можно переопределить
PROFILE := $(if $(USERPROFILE),$(USERPROFILE),C:/Users/User)
TOOLCHAIN := $(PROFILE)/scoop/apps/rustup-gnu/current/.cargo/bin;$(PROFILE)/scoop/apps/mingw/current/bin
export PATH := $(TOOLCHAIN);$(PATH)

# запуск релизного exe вне `cargo run`: Bevy ищет assets/ рядом с exe, а не
# с проектом, если не указать корень ресурсов явной переменной окружения
export BEVY_ASSET_ROOT := $(CURDIR)

APP := gta-lego.exe
EXE := target\release\gta-lego.exe

.DEFAULT_GOAL := help

.PHONY: help check build run kill clippy clean

help:
	@echo.
	@echo LEGO GTA — make targets:
	@echo   check   cargo check
	@echo   build   cargo build --release
	@echo   run     kill old game, build, start new window
	@echo   kill    taskkill /F /IM gta-lego.exe
	@echo   clippy  cargo clippy --release
	@echo   clean   cargo clean
	@echo.

check:
	cargo check

build:
	cargo build --release

# taskkill перед сборкой: пока игра работает, cargo не может перезаписать exe.
# leading '-' = ошибку (игроки нет процесса) make проглатывает.
run:
	-taskkill /F /IM $(APP) >nul 2>&1
	cargo build --release
	cmd /c start "" "$(EXE)"

kill:
	-taskkill /F /IM $(APP) >nul 2>&1

clippy:
	cargo clippy --release

clean:
	cargo clean
