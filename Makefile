# omarchy-launch-screensaver
#
#   make          release build
#   make check    tests and compiler checks
#   make benchmark
#   make run      build and launch (force)
#   make install  install to $(PREFIX)/bin

PREFIX           ?= /usr/local
CARGO            ?= cargo
CARGO_TARGET_DIR ?= build/rust
RUNFLAGS          ?=
# Static linking needs the target named, or it would apply to build-time macros too.
TARGET           ?= $(shell rustc -vV | sed -n 's/^host: //p')
BIN               := $(CARGO_TARGET_DIR)/$(TARGET)/release/omarchy-launch-screensaver

export CARGO_TARGET_DIR

.PHONY: all benchmark check clean run install

all:
	RUSTFLAGS="$(RUSTFLAGS) -C target-feature=+crt-static" $(CARGO) build --release --locked --target $(TARGET)
	@echo $(BIN)

benchmark:
	$(CARGO) bench --bench render

check:
	$(CARGO) test
	$(CARGO) check

clean:
	$(CARGO) clean

run: all
	$(BIN) force $(RUNFLAGS)

install: all
	install -Dm755 $(BIN) $(DESTDIR)$(PREFIX)/bin/omarchy-launch-screensaver
