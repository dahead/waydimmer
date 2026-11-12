# waydimmer – build / install / deploy
#
#   make            → release build
#   make install    → copy binary to $(BINDIR) (default: ~/.local/bin)
#   make deploy     → install + restart the running instance
#   make uninstall  → stop the instance, remove the binary
#
# System-wide:  make && sudo make install PREFIX=/usr/local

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

# Don't rebuild as root (sudo make install) – target/ would end up owned by root.
install: $(if $(filter 0,$(shell id -u)),,build)
	@test -x $(TARGET) || { echo "✗ $(TARGET) missing – run 'make' first"; exit 1; }
	install -Dm755 $(TARGET) $(DESTDIR)$(BINDIR)/$(BIN)
	@echo "→ installed: $(DESTDIR)$(BINDIR)/$(BIN)"

deploy: install restart

# Starts detached from the terminal (setsid). The Hyprland session environment
# (WAYLAND_DISPLAY, HYPRLAND_INSTANCE_SIGNATURE, D-Bus) is inherited from the
# shell make is run from. Log: $(LOG)
LOG ?= $(or $(XDG_RUNTIME_DIR),/tmp)/$(BIN).log

restart: stop
	@setsid -f "$(BINDIR)/$(BIN)" $(ARGS) >"$(LOG)" 2>&1 < /dev/null
	@sleep 1
	@pgrep -x $(BIN) >/dev/null && echo "→ $(BIN) running (PID $$(pgrep -x $(BIN)))" \
		|| { echo "✗ $(BIN) failed to start – see $(LOG) or run $(BINDIR)/$(BIN) manually"; exit 1; }

stop:
	-@pkill -x $(BIN) && echo "→ stopped old instance" && sleep 0.5 || true

uninstall: stop
	rm -f $(DESTDIR)$(BINDIR)/$(BIN)

clean:
	$(CARGO) clean
