.PHONY: all build release test clean install uninstall

BIN_NAME := appimgr
PREFIX ?= $(HOME)/.local
BIN_DIR := $(PREFIX)/bin
CARGO ?= cargo

all: build

build:
	$(CARGO) build

release:
	$(CARGO) build --release

test:
	$(CARGO) test

install: release
	install -d $(BIN_DIR)
	install -m 755 target/release/$(BIN_NAME) $(BIN_DIR)/$(BIN_NAME)

# Removes only the executable. Managed AppImages are deliberately preserved.
# Run `appimgr uninstall --purge --yes` to remove the executable and all data.
uninstall:
	rm -f $(BIN_DIR)/$(BIN_NAME)

clean:
	$(CARGO) clean
