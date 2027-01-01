/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* shim.h - shim.c's entry points (README.md). */
#ifndef GM2_SHIM_H
#define GM2_SHIM_H

#ifdef __cplusplus
extern "C" {
#endif

/* what shared-library.o calls after run.sh's objcopy --redefine-sym */
void *gm2_dlopen(const char *name, int flags);
void *gm2_dlsym(void *handle, const char *symbol);
int gm2_dlclose(void *handle);
char *gm2_dlerror(void);

/* glDrawArrays + glDrawElements calls glmark2 made so far */
unsigned long gm2_draws(void);

#if defined(GM2_DK_POOL)
/* GM2_DK_POOL=1 (run.sh): the STM32MP257F-DK's GPU memory (README.md). */
#include <stddef.h>
#include <stdint.h>
struct gles_native_window;
struct osal_gpu_mem;
/* dk_board.c: the board's window, once a process, and the display's "show
 * this buffer" */
int gm2_dk_window(uint32_t w, uint32_t h, struct gles_native_window *out);
int gm2_dk_present(const struct osal_gpu_mem *mem, uint32_t width, uint32_t height, uint32_t stride_bytes,
		   uint32_t format);
/* dk_pool.c: the pool's line for a list entry; the frames of scene `name`
 * start ("": end); a frame starts */
void gm2_dk_mem(unsigned int entry, const char *when);
void gm2_dk_scene(const char *name);
void gm2_dk_frame(void);
/* shim.c: "call=ENTRY for=OBJECT" of the GL or EGL call in progress */
void gm2_dk_what(char *buf, size_t n);
#endif

#ifdef __cplusplus
}
#endif

#endif
