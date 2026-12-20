# SPDX-License-Identifier: GPL-3.0-only

BUILD ?= build
SYSROOT := $(shell rustc --print sysroot)
RUSTLIB := $(SYSROOT)/lib/rustlib/$(shell rustc --print host-tuple)/bin
OBJCOPY := LD_LIBRARY_PATH=$(SYSROOT)/lib $(RUSTLIB)/rust-objcopy
LLD := LD_LIBRARY_PATH=$(SYSROOT)/lib $(RUSTLIB)/rust-lld -flavor gnu

BOOTLOADER_BIN := $(BUILD)/librecalc-bootloader.bin
KERNEL_BIN := $(BUILD)/librecalc-kernel.bin
TRAMPOLINE_BIN := $(BUILD)/librecalc-bootloader-table.bin
APPS_BIN := $(BUILD)/apps.bin
LIBRARY_BIN := $(BUILD)/graphite-ui.bin
LIBRARY_ELF := $(BUILD)/graphite-ui.elf
LIBRARY_SYMBOLS := $(BUILD)/graphite-ui.sym
FIRMWARE_BIN := $(BUILD)/librecalc-firmware.bin
FLASH_START := 0x90000000
SHARED_EXPORTS := librecalc_ui_draw librecalc_ui_text_size librecalc_ui_key_text librecalc_i18n_lookup librecalc_float_parse librecalc_float_fmt \
	librecalc_cas_set_angle_mode librecalc_cas_eval librecalc_cas_assign librecalc_cas_from_eigenmath librecalc_cas_has_variables
LAST_APPS := units settings
TEST_PACKAGES := librecalc-numeric librecalc-eigenmath librecalc-math librecalc-i18n librecalc-abi \
	graphite-ui graphite-plot librecalc-probability librecalc-statistics librecalc-solver
APPS := home $(filter-out home $(LAST_APPS),$(sort $(notdir $(wildcard apps/*)))) $(LAST_APPS)

.PHONY: all bootloader kernel eadk sdk test clean

all: bootloader kernel eadk
	python3 tools/pack_dfu.py $(BOOTLOADER_BIN) $(TRAMPOLINE_BIN) $(FIRMWARE_BIN) $(BUILD)/librecalc.dfu

$(BUILD):
	mkdir -p $@

test:
	cargo test --target $(shell rustc --print host-tuple) $(addprefix --package ,$(TEST_PACKAGES))

clean:
	rm -rf $(BUILD)
	cargo clean

bootloader: | $(BUILD)
	cargo build --release --package librecalc-bootloader
	cp target/thumbv7em-none-eabihf/release/librecalc-bootloader $(BUILD)/librecalc-bootloader.elf
	$(OBJCOPY) -O binary --remove-section=.trampoline $(BUILD)/librecalc-bootloader.elf $(BOOTLOADER_BIN)
	$(OBJCOPY) -O binary --only-section=.trampoline $(BUILD)/librecalc-bootloader.elf $(TRAMPOLINE_BIN)
	python3 tools/pack_dfu.py $(BOOTLOADER_BIN) $(TRAMPOLINE_BIN) $(BUILD)/librecalc-bootloader.dfu

eadk: | $(BUILD)
	cargo build --release --package librecalc-eadk
	cp target/thumbv7em-none-eabihf/release/liblibrecalc_eadk.a $(BUILD)/eadk.a

sdk: eadk kernel
	rm -rf $(BUILD)/librecalc-sdk
	mkdir -p $(BUILD)/librecalc-sdk/lib $(BUILD)/librecalc-sdk/tools
	cp -r kernel/eadk/include LICENSE $(FIRMWARE_BIN) $(BUILD)/librecalc-sdk/
	cp $(BUILD)/eadk.a $(BUILD)/librecalc-sdk/lib/
	cp tools/lcnwa.py tools/lcpy.py tools/pack_dfu.py $(BUILD)/librecalc-sdk/tools/
	git describe --tags --always --dirty > $(BUILD)/librecalc-sdk/VERSION
	tar -czf $(BUILD)/librecalc-sdk.tar.gz -C $(BUILD) librecalc-sdk

kernel: | $(BUILD)
	cargo build --release --package graphite-ui-library
	cargo build --release $(addprefix --package librecalc-,$(APPS))
	cargo build --release --package librecalc-kernel
	$(OBJCOPY) -O binary target/thumbv7em-none-eabihf/release/librecalc-kernel $(KERNEL_BIN)
	@set -eu; \
	page_size=4096; \
	kernel_size=$$(stat -c %s $(KERNEL_BIN)); \
	header_offset=131072; \
	test $$kernel_size -le $$header_offset || { echo "kernel outgrew the Epsilon userland header at +$$header_offset" >&2; exit 1; }; \
	library_start=$$((($(FLASH_START) + kernel_size + 15) & ~15)); \
	header_end=$$(($(FLASH_START) + header_offset + 0x40)); \
	if [ $$library_start -lt $$header_end ]; then library_start=$$header_end; fi; \
	$(LLD) -T tools/library.ld --gc-sections --defsym=__shared_flash=$$library_start \
		$(addprefix --undefined=,$(SHARED_EXPORTS)) target/thumbv7em-none-eabihf/release/libgraphite_ui_library.a -o $(LIBRARY_ELF); \
	$(OBJCOPY) -O binary $(LIBRARY_ELF) $(LIBRARY_BIN); \
	$(OBJCOPY) --only-keep-debug --strip-all $(addprefix --keep-symbol=,$(SHARED_EXPORTS)) $(LIBRARY_ELF) $(LIBRARY_SYMBOLS); \
	apps_start=$$(((library_start + $$(stat -c %s $(LIBRARY_BIN)) + page_size - 1) & ~(page_size - 1))); \
	: > $(APPS_BIN); \
	for app in $(APPS); do \
		truncate -s %$$page_size $(APPS_BIN); \
		address=$$((apps_start + $$(stat -c %s $(APPS_BIN)))); \
		$(LLD) -T tools/app.ld --gc-sections --just-symbols=$(LIBRARY_SYMBOLS) --defsym=__app_flash=$$address \
			-u _start -u __app_name -u __app_icon -u __app_flags -u __app_heap \
			target/thumbv7em-none-eabihf/release/liblibrecalc_$$app.a -o $(BUILD)/$$app.elf; \
		$(OBJCOPY) -O binary $(BUILD)/$$app.elf $(BUILD)/$$app.bin; \
		cat $(BUILD)/$$app.bin >> $(APPS_BIN); \
	done; \
	apps_end=$$((apps_start + $$(stat -c %s $(APPS_BIN)))); \
	python3 tools/eps_userland.py $(BUILD)/eps-userland.bin --apps-start=$$apps_end; \
	cargo rustc --release --package librecalc-kernel -- \
		-C link-arg=--defsym=__apps_start=$$apps_start -C link-arg=--defsym=__apps_end=$$apps_end \
		-C link-arg=--defsym=__boot_app=$$apps_start; \
	cp target/thumbv7em-none-eabihf/release/librecalc-kernel $(BUILD)/librecalc-kernel.elf; \
	$(OBJCOPY) -O binary $(BUILD)/librecalc-kernel.elf $(KERNEL_BIN); \
	test "$$(stat -c %s $(KERNEL_BIN))" = "$$kernel_size" || { echo "Kernel size changed after relinking" >&2; exit 1; }; \
	cp $(KERNEL_BIN) $(FIRMWARE_BIN); \
	truncate -s $$header_offset $(FIRMWARE_BIN); \
	cat $(BUILD)/eps-userland.bin >> $(FIRMWARE_BIN); \
	truncate -s $$((library_start - $(FLASH_START))) $(FIRMWARE_BIN); \
	cat $(LIBRARY_BIN) >> $(FIRMWARE_BIN); \
	truncate -s $$((apps_start - $(FLASH_START))) $(FIRMWARE_BIN); \
	cat $(APPS_BIN) >> $(FIRMWARE_BIN)
