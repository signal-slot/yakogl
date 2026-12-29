// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/*
 * Prints the sizes, offsets, ioctl numbers and constants that
 * tools/mali/panfrost/src/uapi.rs pins in its tests, from the headers the
 * structures were transcribed from: Mesa 26.2.1's panfrost_drm.h and drm.h
 * (third_party/mesa-26.2.1/include/drm-uapi/). One line per pin, in the
 * order of the tests:
 *
 *   size   <name> <sizeof>
 *   offset <struct>.<field> <offsetof>
 *   ioctl  <name> <0x...>
 *   const  <name> <value>
 *
 * uapi_pins.sh builds and runs it and diffs the output against
 * uapi_pins.expected, which the Rust tests include.
 */
#include <stddef.h>
#include <stdio.h>
#include <drm.h>
#include <panfrost_drm.h>

#define SIZE(n, t) printf("size   %s %zu\n", n, sizeof(t))
#define OFFSET(t, f) printf("offset %s.%s %zu\n", #t, #f, offsetof(t, f))
#define IOCTL(n, v) printf("ioctl  %s %#010x\n", n, (unsigned)(v))
#define PARAM(n) printf("const  PARAM_%s %u\n", #n, (unsigned)DRM_PANFROST_PARAM_##n)
#define CONST(n, v) printf("const  %s %llu\n", n, (unsigned long long)(v))

int main(void)
{
	SIZE("drm_version", struct drm_version);
	SIZE("drm_gem_close", struct drm_gem_close);
	SIZE("drm_syncobj_create", struct drm_syncobj_create);
	SIZE("drm_syncobj_destroy", struct drm_syncobj_destroy);
	SIZE("drm_syncobj_wait", struct drm_syncobj_wait);
	SIZE("submit", struct drm_panfrost_submit);
	SIZE("wait_bo", struct drm_panfrost_wait_bo);
	SIZE("create_bo", struct drm_panfrost_create_bo);
	SIZE("mmap_bo", struct drm_panfrost_mmap_bo);
	SIZE("get_param", struct drm_panfrost_get_param);
	SIZE("get_bo_offset", struct drm_panfrost_get_bo_offset);
	SIZE("madvise", struct drm_panfrost_madvise);
	OFFSET(struct drm_panfrost_submit, in_syncs);
	OFFSET(struct drm_panfrost_submit, out_sync);
	OFFSET(struct drm_panfrost_submit, bo_handles);
	OFFSET(struct drm_panfrost_submit, requirements);
	OFFSET(struct drm_panfrost_submit, jm_ctx_handle);
	OFFSET(struct drm_panfrost_wait_bo, timeout_ns);
	OFFSET(struct drm_panfrost_create_bo, handle);
	OFFSET(struct drm_panfrost_create_bo, offset);
	OFFSET(struct drm_panfrost_mmap_bo, offset);
	OFFSET(struct drm_panfrost_get_param, value);
	OFFSET(struct drm_panfrost_get_bo_offset, offset);
	OFFSET(struct drm_panfrost_madvise, retained);
	IOCTL("VERSION", DRM_IOCTL_VERSION);
	IOCTL("GEM_CLOSE", DRM_IOCTL_GEM_CLOSE);
	IOCTL("SYNCOBJ_CREATE", DRM_IOCTL_SYNCOBJ_CREATE);
	IOCTL("SYNCOBJ_DESTROY", DRM_IOCTL_SYNCOBJ_DESTROY);
	IOCTL("SYNCOBJ_WAIT", DRM_IOCTL_SYNCOBJ_WAIT);
	IOCTL("PANFROST_SUBMIT", DRM_IOCTL_PANFROST_SUBMIT);
	IOCTL("PANFROST_WAIT_BO", DRM_IOCTL_PANFROST_WAIT_BO);
	IOCTL("PANFROST_CREATE_BO", DRM_IOCTL_PANFROST_CREATE_BO);
	IOCTL("PANFROST_MMAP_BO", DRM_IOCTL_PANFROST_MMAP_BO);
	IOCTL("PANFROST_GET_PARAM", DRM_IOCTL_PANFROST_GET_PARAM);
	IOCTL("PANFROST_GET_BO_OFFSET", DRM_IOCTL_PANFROST_GET_BO_OFFSET);
	IOCTL("PANFROST_MADVISE", DRM_IOCTL_PANFROST_MADVISE);
	PARAM(GPU_PROD_ID);
	PARAM(GPU_REVISION);
	PARAM(SHADER_PRESENT);
	PARAM(TILER_PRESENT);
	PARAM(L2_PRESENT);
	PARAM(STACK_PRESENT);
	PARAM(AS_PRESENT);
	PARAM(JS_PRESENT);
	PARAM(L2_FEATURES);
	PARAM(CORE_FEATURES);
	PARAM(TILER_FEATURES);
	PARAM(MEM_FEATURES);
	PARAM(MMU_FEATURES);
	PARAM(THREAD_FEATURES);
	PARAM(MAX_THREADS);
	PARAM(THREAD_MAX_WORKGROUP_SZ);
	PARAM(THREAD_MAX_BARRIER_SZ);
	PARAM(COHERENCY_FEATURES);
	PARAM(TEXTURE_FEATURES0);
	PARAM(TEXTURE_FEATURES1);
	PARAM(TEXTURE_FEATURES2);
	PARAM(TEXTURE_FEATURES3);
	PARAM(JS_FEATURES0);
	PARAM(JS_FEATURES1);
	PARAM(JS_FEATURES2);
	PARAM(JS_FEATURES3);
	PARAM(JS_FEATURES4);
	PARAM(JS_FEATURES5);
	PARAM(JS_FEATURES6);
	PARAM(JS_FEATURES7);
	PARAM(JS_FEATURES8);
	PARAM(JS_FEATURES9);
	PARAM(JS_FEATURES10);
	PARAM(JS_FEATURES11);
	PARAM(JS_FEATURES12);
	PARAM(JS_FEATURES13);
	PARAM(JS_FEATURES14);
	PARAM(JS_FEATURES15);
	PARAM(NR_CORE_GROUPS);
	PARAM(THREAD_TLS_ALLOC);
	PARAM(AFBC_FEATURES);
	PARAM(SYSTEM_TIMESTAMP);
	PARAM(SYSTEM_TIMESTAMP_FREQUENCY);
	PARAM(ALLOWED_JM_CTX_PRIORITIES);
	PARAM(SELECTED_COHERENCY);
	CONST("BO_NOEXEC", PANFROST_BO_NOEXEC);
	CONST("BO_HEAP", PANFROST_BO_HEAP);
	CONST("BO_WB_MMAP", PANFROST_BO_WB_MMAP);
	CONST("JD_REQ_FS", PANFROST_JD_REQ_FS);
	CONST("JD_REQ_CYCLE_COUNT", PANFROST_JD_REQ_CYCLE_COUNT);
	CONST("MADV_WILLNEED", PANFROST_MADV_WILLNEED);
	CONST("MADV_DONTNEED", PANFROST_MADV_DONTNEED);
	CONST("GPU_COHERENCY_ACE_LITE", DRM_PANFROST_GPU_COHERENCY_ACE_LITE);
	CONST("GPU_COHERENCY_ACE", DRM_PANFROST_GPU_COHERENCY_ACE);
	CONST("GPU_COHERENCY_NONE", DRM_PANFROST_GPU_COHERENCY_NONE);
	return 0;
}
