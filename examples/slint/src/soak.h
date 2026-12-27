/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* soak.h -- the soak's line a minute (CONFIG_SLINT_SOAK; soak.c). */
#ifndef SLINT_SOAK_H
#define SLINT_SOAK_H

#include <stdint.h>

struct sys_heap;

/* The animation starts; `ui` is Slint's heap. */
void soak_start(struct sys_heap *ui);
/* After each frame shown: a line when a minute has gone by. */
void soak_frame(uint32_t frames);
/* The animation is over: the last line, and what changed since the first. */
void soak_end(uint32_t frames);

#endif /* SLINT_SOAK_H */
