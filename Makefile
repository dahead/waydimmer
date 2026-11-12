# waydimmer – build / install / deploy
#
#   make            → release build
#   make install    → binary nach $(BINDIR) kopieren (Default: ~/.local/bin)
#   make deploy     → install + laufende Instanz neu starten
#   make uninstall  → Instanz beenden, Binary entfernen
#
# Systemweit:  sudo make install PREFIX=/usr/local

BIN      := waydimmer
PREFIX   ?= $(HOME)/.local
BINDIR   ?= $(PREFIX)/bin
CARGO    ?= cargo
ARGS     ?=
TARGET   := target/release/$(BIN)

.PHONY: all build debug test lint install deploy restart stop uninstall clean

all: build

build:
	$(CARGO) build --release

debug:
	$(CARGO) build

test:
	$(CARGO) test

lint:
	$(CARGO) clippy --release -- -D warnings

# Als root (sudo make install) nicht neu bauen – sonst gehört target/ root.
install: $(if $(filter 0,$(shell id -u)),,build)
	@test -x $(TARGET) || { echo "✗ $(TARGET) fehlt – zuerst 'make' ausführen"; exit 1; }
	install -Dm755 $(TARGET) $(DESTDIR)$(BINDIR)/$(BIN)
	@echo "→ installiert: $(DESTDIR)$(BINDIR)/$(BIN)"

deploy: install restart

# Startet losgelöst vom Terminal (setsid). Die Umgebung der Hyprland-Session
# (WAYLAND_DISPLAY, HYPRLAND_INSTANCE_SIGNATURE, D-Bus) wird von der Shell
# geerbt, aus der make aufgerufen wird. Log: $(LOG)
LOG ?= $(or $(XDG_RUNTIME_DIR),/tmp)/$(BIN).log

restart: stop
	@setsid -f "$(BINDIR)/$(BIN)" $(ARGS) >"$(LOG)" 2>&1 < /dev/null
	@sleep 1
	@pgrep -x $(BIN) >/dev/null && echo "→ $(BIN) läuft (PID $$(pgrep -x $(BIN)))" \
		|| { echo "✗ $(BIN) konnte nicht gestartet werden – manuell starten: $(BINDIR)/$(BIN)"; exit 1; }

stop:
	-@pkill -x $(BIN) && echo "→ alte Instanz beendet" && sleep 0.5 || true

uninstall: stop
	rm -f $(DESTDIR)$(BINDIR)/$(BIN)

clean:
	$(CARGO) clean
