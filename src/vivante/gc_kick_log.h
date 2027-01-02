/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gc_kick_log.h: what the Vivante backend reports of a submitted kick to the
 * sink gc_debug_set_kick_log() sets. A test knob: the function exists only in
 * a library built with the `test-knobs` feature (src/vivante/kick_log.rs,
 * which mirrors this struct; both sides assert the same layout).
 *
 * A draw counts once the backend has recorded it for good: one that did not
 * fit the stream and was recorded again in the next kick counts there, once.
 */
#ifndef GC_KICK_LOG_H
#define GC_KICK_LOG_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* entries an address list below holds; its num_* counts those left out too */
#define GC_KICK_LOG_STREAMS     4u
#define GC_KICK_LOG_VS_TEXTURES 4u
#define GC_KICK_LOG_FS_TEXTURES 8u

/* The GPU addresses one draw reads and tests, as its command stream names
 * them; words only, no padding. An unused entry is 0. */
struct gc_kick_addrs {
	uint32_t depth_gpu;       /* the depth/stencil target (0: none) */
	uint32_t index_gpu;       /* the index stream (0: drawn without) */
	uint32_t num_streams;     /* vertex streams, in the back end's order */
	uint32_t num_vs_textures; /* textures bound for the vertex stage */
	uint32_t num_fs_textures; /* and for the fragment stage */
	uint32_t stream_gpu[GC_KICK_LOG_STREAMS];
	/* base addresses; an incomplete texture's is the black texel's */
	uint32_t vs_texture_gpu[GC_KICK_LOG_VS_TEXTURES];
	uint32_t fs_texture_gpu[GC_KICK_LOG_FS_TEXTURES];
};

struct gc_kick_log {
	int64_t  fence;        /* what the OSAL's submit returned */
	uint64_t vertices;     /* sum of vertices (or indices) times instances */
	uint32_t kick_id;      /* the backend's own number of the kick, from 1 */
	uint32_t slot;         /* which of the backend's frame slots held it */
	uint32_t stream_gpu;   /* the command stream */
	uint32_t stream_bytes;
	uint32_t arena_gpu;    /* the slot's arena (client arrays, descriptors) */
	uint32_t arena_bytes;  /* used by this kick */
	uint32_t targets;      /* runs of draws into one colour target */
	uint32_t target_gpu;   /* the last one (0: no colour target) */
	uint32_t target_w;
	uint32_t target_h;
	uint32_t draws;        /* draws with geometry, a mipmap level's quad too */
	uint32_t clears;       /* recorded clears, alone or before a draw */
	/* the last draw with geometry (0: none): its code and its instructions
	 * (16 bytes each) */
	uint32_t vs_gpu;
	uint32_t vs_insts;
	uint32_t fs_gpu;
	uint32_t fs_insts;
	/* the largest draw with geometry (vertices times instances, the first
	 * of equals; 0: none): that product, UINT32_MAX when it is larger, and
	 * the draw's addresses */
	uint32_t largest_vertices;
	struct gc_kick_addrs addrs;
};

#ifdef __cplusplus
static_assert(sizeof(struct gc_kick_log) == 168, "struct gc_kick_log");
static_assert(offsetof(struct gc_kick_log, kick_id) == 16, "gc_kick_log.kick_id");
static_assert(offsetof(struct gc_kick_log, fs_insts) == 76, "gc_kick_log.fs_insts");
static_assert(offsetof(struct gc_kick_log, addrs) == 84, "gc_kick_log.addrs");
#else
_Static_assert(sizeof(struct gc_kick_log) == 168, "struct gc_kick_log");
_Static_assert(offsetof(struct gc_kick_log, kick_id) == 16, "gc_kick_log.kick_id");
_Static_assert(offsetof(struct gc_kick_log, fs_insts) == 76, "gc_kick_log.fs_insts");
_Static_assert(offsetof(struct gc_kick_log, addrs) == 84, "gc_kick_log.addrs");
#endif

/* Called on the GL thread right after a kick's submit returned its fence;
 * `k` is valid during the call only. It must not call GL. */
typedef void (*gc_kick_log_sink)(const struct gc_kick_log *k);

/* Set the sink; NULL (the default) for none. */
void gc_debug_set_kick_log(gc_kick_log_sink sink);

#ifdef __cplusplus
}
#endif

#endif /* GC_KICK_LOG_H */
