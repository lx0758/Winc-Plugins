# Build management for the Winc SFTP plugin.
#
#   make            build all platforms buildable on this host
#                   (Linux: linux + windows; macOS: macos + linux + windows)
#   make windows    Windows x64 (uses cargo-zigbuild + zig when not on Windows)
#   make linux      Linux x64
#   make macos      macOS x64 + arm64 (native on macOS; cross needs an Apple SDK)
#   make test / check / test-integration / plugin-check / fmt / clean / help
#
# Override tools with e.g. `make windows ZIG=/path/to/zig`.
# Override platforms with `make all PLATFORMS="linux windows"`.

SHELL := /bin/bash
CARGO ?= cargo
RUSTUP ?= rustup
ZIG ?= zig
WINC ?= winc
PROFILE ?= release

UNAME_S := $(shell uname -s 2>/dev/null || echo unknown)
UNAME_M := $(shell uname -m 2>/dev/null || echo unknown)

ifeq ($(UNAME_S),Darwin)
PLATFORMS ?= macos linux windows
else
PLATFORMS ?= linux windows
endif

LINUX_TARGET ?= x86_64-unknown-linux-gnu
WINDOWS_TARGET ?= x86_64-pc-windows-gnu
MACOS_X64_TARGET ?= x86_64-apple-darwin
MACOS_ARM_TARGET ?= aarch64-apple-darwin

PROFILE_FLAG := $(if $(filter release,$(PROFILE)),--release,--profile $(PROFILE))
PROFILE_DIR := $(if $(filter release,$(PROFILE)),release,$(PROFILE))
DIST := dist

.PHONY: all linux windows macos macos-x64 macos-arm64 check test test-integration \
        plugin-check fmt clean help

all: $(PLATFORMS)

help:
	@echo "Host: $(UNAME_S) $(UNAME_M); default PLATFORMS: $(PLATFORMS)"
	@echo "Targets:"
	@echo "  all (default)  build PLATFORMS (default: $(PLATFORMS))"
	@echo "  linux          Linux x64  -> .winc-bin/winc-sftp, $(DIST)/linux-x64/winc-sftp"
	@echo "  windows        Windows x64 -> .winc-bin/winc-sftp.exe, $(DIST)/windows-x64/winc-sftp.exe"
	@echo "  macos          macOS x64 + arm64 -> $(DIST)/macos-x64/winc-sftp, $(DIST)/macos-arm64/winc-sftp"
	@echo "  macos-x64      macOS x64 only"
	@echo "  macos-arm64    macOS arm64 only"
	@echo "  check / test / test-integration / plugin-check / fmt / clean"
	@echo
	@echo "Variables: CARGO=$(CARGO) ZIG=$(ZIG) PROFILE=$(PROFILE) PLATFORMS=\"$(PLATFORMS)\""

define ensure_target
@if command -v $(RUSTUP) >/dev/null 2>&1; then $(RUSTUP) target add $(1) >/dev/null 2>&1 || true; fi
endef

# Cross build with zig (works for Windows/Linux targets without a C toolchain).
define zigbuild
@command -v $(ZIG) >/dev/null 2>&1 || { \
	echo "error: zig not found. Install zig (https://ziglang.org/download/) or pass ZIG=/path/to/zig" >&2; exit 1; }
@command -v cargo-zigbuild >/dev/null 2>&1 || { \
	echo "error: cargo-zigbuild not found. Run: cargo install cargo-zigbuild --locked" >&2; exit 1; }
$(call ensure_target,$(1))
PATH="$$(dirname "$$(command -v $(ZIG))"):$$PATH" $(CARGO) zigbuild $(PROFILE_FLAG) --target $(1)
endef

ifeq ($(UNAME_S)-$(UNAME_M),Linux-x86_64)
linux:
	$(CARGO) build $(PROFILE_FLAG)
	mkdir -p .winc-bin $(DIST)/linux-x64
	cp target/$(PROFILE_DIR)/winc-sftp .winc-bin/winc-sftp.tmp && mv -f .winc-bin/winc-sftp.tmp .winc-bin/winc-sftp
	cp target/$(PROFILE_DIR)/winc-sftp $(DIST)/linux-x64/winc-sftp.tmp && mv -f $(DIST)/linux-x64/winc-sftp.tmp $(DIST)/linux-x64/winc-sftp
	@echo "Built .winc-bin/winc-sftp and $(DIST)/linux-x64/winc-sftp"
else
linux:
	$(call zigbuild,$(LINUX_TARGET))
	mkdir -p .winc-bin $(DIST)/linux-x64
	cp target/$(LINUX_TARGET)/$(PROFILE_DIR)/winc-sftp $(DIST)/linux-x64/winc-sftp.tmp && mv -f $(DIST)/linux-x64/winc-sftp.tmp $(DIST)/linux-x64/winc-sftp
	@if [ "$(UNAME_S)" = "Linux" ]; then cp target/$(LINUX_TARGET)/$(PROFILE_DIR)/winc-sftp .winc-bin/winc-sftp.tmp && mv -f .winc-bin/winc-sftp.tmp .winc-bin/winc-sftp; fi
	@echo "Built $(DIST)/linux-x64/winc-sftp"
endif

ifneq (,$(filter MINGW% MSYS% CYGWIN% Windows_NT,$(UNAME_S)))
windows:
	$(CARGO) build $(PROFILE_FLAG)
	mkdir -p .winc-bin $(DIST)/windows-x64
	cp target/$(PROFILE_DIR)/winc-sftp.exe .winc-bin/winc-sftp.exe.tmp && mv -f .winc-bin/winc-sftp.exe.tmp .winc-bin/winc-sftp.exe
	cp target/$(PROFILE_DIR)/winc-sftp.exe $(DIST)/windows-x64/winc-sftp.exe.tmp && mv -f $(DIST)/windows-x64/winc-sftp.exe.tmp $(DIST)/windows-x64/winc-sftp.exe
	@echo "Built .winc-bin/winc-sftp.exe and $(DIST)/windows-x64/winc-sftp.exe"
else
windows:
	$(call zigbuild,$(WINDOWS_TARGET))
	mkdir -p .winc-bin $(DIST)/windows-x64
	cp target/$(WINDOWS_TARGET)/$(PROFILE_DIR)/winc-sftp.exe .winc-bin/winc-sftp.exe.tmp && mv -f .winc-bin/winc-sftp.exe.tmp .winc-bin/winc-sftp.exe
	cp target/$(WINDOWS_TARGET)/$(PROFILE_DIR)/winc-sftp.exe $(DIST)/windows-x64/winc-sftp.exe.tmp && mv -f $(DIST)/windows-x64/winc-sftp.exe.tmp $(DIST)/windows-x64/winc-sftp.exe
	@echo "Built .winc-bin/winc-sftp.exe and $(DIST)/windows-x64/winc-sftp.exe"
endif

macos: macos-x64 macos-arm64

ifeq ($(UNAME_S),Darwin)
macos-x64:
	$(call ensure_target,$(MACOS_X64_TARGET))
	$(CARGO) build $(PROFILE_FLAG) --target $(MACOS_X64_TARGET)
	mkdir -p $(DIST)/macos-x64
	cp target/$(MACOS_X64_TARGET)/$(PROFILE_DIR)/winc-sftp $(DIST)/macos-x64/winc-sftp
	@if [ "$(UNAME_M)" = "x86_64" ]; then mkdir -p .winc-bin; cp target/$(MACOS_X64_TARGET)/$(PROFILE_DIR)/winc-sftp .winc-bin/winc-sftp; fi
	@echo "Built $(DIST)/macos-x64/winc-sftp"

macos-arm64:
	$(call ensure_target,$(MACOS_ARM_TARGET))
	$(CARGO) build $(PROFILE_FLAG) --target $(MACOS_ARM_TARGET)
	mkdir -p $(DIST)/macos-arm64
	cp target/$(MACOS_ARM_TARGET)/$(PROFILE_DIR)/winc-sftp $(DIST)/macos-arm64/winc-sftp
	@if [ "$(UNAME_M)" = "arm64" ]; then mkdir -p .winc-bin; cp target/$(MACOS_ARM_TARGET)/$(PROFILE_DIR)/winc-sftp .winc-bin/winc-sftp; fi
	@echo "Built $(DIST)/macos-arm64/winc-sftp"
else
# Cross-compiling macOS from another OS requires an Apple SDK
# (set SDKROOT or DEVELOPER_DIR); zig alone does not ship system frameworks.
macos-x64:
	@echo "note: cross-building macOS needs an Apple SDK (SDKROOT/DEVELOPER_DIR)"
	$(call zigbuild,$(MACOS_X64_TARGET))
	mkdir -p $(DIST)/macos-x64
	cp target/$(MACOS_X64_TARGET)/$(PROFILE_DIR)/winc-sftp $(DIST)/macos-x64/winc-sftp
	@echo "Built $(DIST)/macos-x64/winc-sftp"

macos-arm64:
	@echo "note: cross-building macOS needs an Apple SDK (SDKROOT/DEVELOPER_DIR)"
	$(call zigbuild,$(MACOS_ARM_TARGET))
	mkdir -p $(DIST)/macos-arm64
	cp target/$(MACOS_ARM_TARGET)/$(PROFILE_DIR)/winc-sftp $(DIST)/macos-arm64/winc-sftp
	@echo "Built $(DIST)/macos-arm64/winc-sftp"
endif

check:
	$(CARGO) check

test:
	$(CARGO) test

test-integration:
	python3 tests/integration_test.py

plugin-check:
	@if command -v $(WINC) >/dev/null 2>&1; then $(WINC) plugin check .; \
	else echo "winc CLI not found; skipping plugin check"; fi

fmt:
	$(CARGO) fmt

clean:
	$(CARGO) clean
	rm -rf $(DIST)
	rm -f .winc-bin/winc-sftp .winc-bin/winc-sftp.exe
