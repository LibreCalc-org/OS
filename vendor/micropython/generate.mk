# SPDX-License-Identifier: GPL-3.0-only
# Generates micropython_embed from a MicroPython checkout. Run it from an empty folder:
#   make -C /tmp/mp-build -f $PWD/vendor/micropython/generate.mk MICROPYTHON_TOP=/tmp/micropython

LIBRECALC_PORT := $(abspath $(dir $(lastword $(MAKEFILE_LIST)))port)
PACKAGE_DIR := $(abspath $(LIBRECALC_PORT)/../micropython_embed)
ULAB := $(abspath $(LIBRECALC_PORT)/../../ulab/code)

# QSTRs are found by preprocessing with the firmware's compiler and flags.
CROSS_COMPILE ?= arm-none-eabi-
CFLAGS += -I$(LIBRECALC_PORT) -mcpu=cortex-m7 -mthumb -mfpu=fpv5-d16 -mfloat-abi=hard -DNDEBUG
CFLAGS += -I$(ULAB) -DULAB_CONFIG_FILE='"lc_ulab_config.h"'

# extmod modules and ulab (vendor/ulab), which LibreCalc uses, beyond the py/ core that the embed port copies. The
# QSTR rules read SRC_QSTR as they are included, so it is set first.
EXTMOD_SRC := extmod/modrandom.c
SRC_QSTR += $(wildcard $(LIBRECALC_PORT)/*.c) $(EXTMOD_SRC) $(shell find $(ULAB) -name '*.c' | sort)

include $(MICROPYTHON_TOP)/ports/embed/embed.mk

vpath mpconfigport.h $(LIBRECALC_PORT)

.DEFAULT_GOAL := librecalc-package
.PHONY: librecalc-package
librecalc-package: micropython-embed-package
	$(Q)$(CP) $(addprefix $(TOP)/,$(EXTMOD_SRC)) $(PACKAGE_DIR)/extmod
	$(Q)patch -s -p1 -d $(PACKAGE_DIR) < $(LIBRECALC_PORT)/../librecalc.patch
