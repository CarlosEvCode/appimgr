.PHONY: all build release test clean install

BIN_NAME := omarchy-appimage
PREFIX ?= $(HOME)/.local
BIN_DIR := $(PREFIX)/bin

all: build

build:
	cargo build

release:
	cargo build --release

test:
	cargo test

install: release
	install -d $(BIN_DIR)
	install -m 755 target/release/$(BIN_NAME) $(BIN_DIR)/$(BIN_NAME)

clean:
	cargo clean
