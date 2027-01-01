/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * ms_wide_line on a Linux driver: an ES 3.0 context of the system's libEGL,
 * on a small pbuffer or without a surface, and the pictures of
 * ../src/ms_wide_line.c on stdout. Needs no window system: when the default
 * display gives no context, Mesa's surfaceless platform, the GBM platform and
 * the EGL device platform are tried. MSWL_PLATFORM forces one of them.
 */
#define _POSIX_C_SOURCE 200809L /* O_CLOEXEC */

#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES3/gl3.h>

#include "../src/ms_wide_line.h"

#ifndef EGL_PLATFORM_SURFACELESS_MESA
#define EGL_PLATFORM_SURFACELESS_MESA 0x31DD
#endif
#ifndef EGL_PLATFORM_GBM_KHR
#define EGL_PLATFORM_GBM_KHR 0x31D7 /* EGL_PLATFORM_GBM_MESA is the same */
#endif
#ifndef EGL_PLATFORM_DEVICE_EXT
#define EGL_PLATFORM_DEVICE_EXT 0x313F
#endif

/* The display that has the current context. */
static EGLDisplay current = EGL_NO_DISPLAY;
/* Why the platform tried last gave no context. */
static char why[256];

static void print_line(const char *line)
{
	(void)puts(line);
}

static int failed(const char *reason, const char *detail)
{
	(void)snprintf(why, sizeof(why), "%s: %s", reason, detail);
	return 0;
}

static int egl_failed(const char *call)
{
	(void)snprintf(why, sizeof(why), "%s: EGL error 0x%x", call, (unsigned int)eglGetError());
	return 0;
}

static int has(const char *list, const char *name)
{
	return list != NULL && strstr(list, name) != NULL;
}

/* Makes an ES 3.0 context current on an initialized display. */
static int context(EGLDisplay dpy)
{
	/* EGL_SURFACE_TYPE's default is a window, so it is always given */
	EGLint cfg_attribs[] = {
		EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT,
		EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
		EGL_NONE,
	};
	static const EGLint surf_attribs[] = {EGL_WIDTH, 16, EGL_HEIGHT, 16, EGL_NONE};
	static const EGLint ctx_attribs[] = {EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE};
	EGLSurface surf = EGL_NO_SURFACE;
	EGLContext ctx;
	EGLConfig cfg;
	EGLint n = 0;

	if (eglChooseConfig(dpy, cfg_attribs, &cfg, 1, &n) && n > 0) {
		surf = eglCreatePbufferSurface(dpy, cfg, surf_attribs);
	}
	if (surf == EGL_NO_SURFACE) {
		if (!has(eglQueryString(dpy, EGL_EXTENSIONS), "EGL_KHR_surfaceless_context")) {
			return egl_failed("no pbuffer and no EGL_KHR_surfaceless_context");
		}
		/* no bit asked for: a GBM display may have no pbuffer config */
		cfg_attribs[1] = 0;
		if (!eglChooseConfig(dpy, cfg_attribs, &cfg, 1, &n) || n < 1) {
			return egl_failed("eglChooseConfig");
		}
	}
	(void)eglBindAPI(EGL_OPENGL_ES_API);
	ctx = eglCreateContext(dpy, cfg, EGL_NO_CONTEXT, ctx_attribs);
	if (ctx == EGL_NO_CONTEXT) {
		return egl_failed("eglCreateContext");
	}
	if (!eglMakeCurrent(dpy, surf, surf, ctx)) {
		return egl_failed("eglMakeCurrent");
	}
	return 1;
}

/* Initializes dpy and makes a context current on it; terminates it if not. */
static int start(EGLDisplay dpy)
{
	if (dpy == EGL_NO_DISPLAY) {
		return egl_failed("no display");
	}
	if (!eglInitialize(dpy, NULL, NULL)) {
		return egl_failed("eglInitialize");
	}
	if (!context(dpy)) {
		(void)eglTerminate(dpy);
		return 0;
	}
	current = dpy;
	return 1;
}

/* eglGetPlatformDisplayEXT, or EGL 1.5's form of it, and start(). */
static int start_platform(EGLenum platform, void *native)
{
	/* EGL 1.5's EGLAttrib is intptr_t; older headers have neither */
	typedef EGLDisplay(EGLAPIENTRY * core_fn)(EGLenum, void *, const intptr_t *);
	const char *client = eglQueryString(EGL_NO_DISPLAY, EGL_EXTENSIONS);
	PFNEGLGETPLATFORMDISPLAYEXTPROC ext;
	core_fn core;

	if (has(client, "EGL_EXT_platform_base")) {
		ext = (PFNEGLGETPLATFORMDISPLAYEXTPROC)eglGetProcAddress(
			"eglGetPlatformDisplayEXT");
		if (ext != NULL) {
			return start(ext(platform, native, NULL));
		}
	}
	core = (core_fn)eglGetProcAddress("eglGetPlatformDisplay");
	if (core == NULL) {
		return failed("libEGL", "no eglGetPlatformDisplay or its EXT form");
	}
	return start(core(platform, native, NULL));
}

static int start_default(void)
{
	return start(eglGetDisplay(EGL_DEFAULT_DISPLAY));
}

static int start_surfaceless(void)
{
	if (!has(eglQueryString(EGL_NO_DISPLAY, EGL_EXTENSIONS), "EGL_MESA_platform_surfaceless")) {
		return failed("libEGL", "does not name EGL_MESA_platform_surfaceless");
	}
	return start_platform(EGL_PLATFORM_SURFACELESS_MESA, NULL);
}

/* libgbm is loaded here, so that building needs nothing of it and the program
 * starts where it is missing. */
static int start_gbm(void)
{
	void *lib = dlopen("libgbm.so.1", RTLD_NOW | RTLD_LOCAL);
	void *(*create)(int fd);
	void (*destroy)(void *device);

	if (lib == NULL) {
		return failed("dlopen", dlerror());
	}
	create = (void *(*)(int))dlsym(lib, "gbm_create_device");
	destroy = (void (*)(void *))dlsym(lib, "gbm_device_destroy");
	if (create == NULL || destroy == NULL) {
		return failed("libgbm.so.1", "a function is missing");
	}
	(void)failed("/dev/dri/renderD128 to 135", "none opens");
	for (int minor = 128; minor < 136; minor++) {
		char node[32];
		void *device;
		int fd;

		(void)snprintf(node, sizeof(node), "/dev/dri/renderD%d", minor);
		fd = open(node, O_RDWR | O_CLOEXEC);
		if (fd < 0) {
			if (errno != ENOENT) {
				(void)failed(node, strerror(errno));
			}
			continue;
		}
		device = create(fd);
		if (device == NULL) {
			(void)failed(node, "gbm_create_device failed");
		} else if (start_platform(EGL_PLATFORM_GBM_KHR, device)) {
			return 1; /* the device and fd stay until the process ends */
		} else {
			destroy(device);
		}
		(void)close(fd);
	}
	return 0;
}

static int start_device(void)
{
	const char *client = eglQueryString(EGL_NO_DISPLAY, EGL_EXTENSIONS);
	PFNEGLQUERYDEVICESEXTPROC query;
	EGLDeviceEXT devices[8];
	EGLint n = 0;

	if (!has(client, "EGL_EXT_device_base") && !has(client, "EGL_EXT_device_enumeration")) {
		return failed("libEGL", "names no EGL device enumeration");
	}
	query = (PFNEGLQUERYDEVICESEXTPROC)eglGetProcAddress("eglQueryDevicesEXT");
	if (query == NULL) {
		return failed("libEGL", "no eglQueryDevicesEXT");
	}
	if (!query(8, devices, &n)) {
		return egl_failed("eglQueryDevicesEXT");
	}
	(void)failed("eglQueryDevicesEXT", "no device");
	for (EGLint i = 0; i < n; i++) {
		if (start_platform(EGL_PLATFORM_DEVICE_EXT, devices[i])) {
			return 1;
		}
	}
	return 0;
}

/* Tries the platforms in order, or the one of MSWL_PLATFORM. Prints a line for
 * each that gives no context and one for the platform that does; 0 when none
 * does. */
static int platform(void)
{
	static const struct {
		const char *name;
		int (*start)(void);
	} platforms[] = {
		{"default", start_default},
		{"surfaceless", start_surfaceless},
		{"gbm", start_gbm},
		{"device", start_device},
	};
	const char *forced = getenv("MSWL_PLATFORM");
	int known = 0;

	if (forced != NULL && *forced == '\0') {
		forced = NULL;
	}
	for (size_t i = 0; i < sizeof(platforms) / sizeof(platforms[0]); i++) {
		if (forced != NULL && strcmp(forced, platforms[i].name) != 0) {
			continue;
		}
		known = 1;
		if (platforms[i].start()) {
			(void)printf("ms_wide_line: EGL platform %s\n", platforms[i].name);
			return 1;
		}
		(void)printf("ms_wide_line: EGL platform %s failed: %s\n", platforms[i].name, why);
		(void)fflush(stdout);
	}
	if (!known) {
		(void)fprintf(stderr, "ms_wide_line: MSWL_PLATFORM=%s: not default, "
				      "surfaceless, gbm or device\n", forced);
	} else {
		(void)fprintf(stderr, "ms_wide_line: no EGL platform gave an ES 3.0 context\n");
	}
	return 0;
}

int main(void)
{
	int errors;

	if (!platform()) {
		return 1;
	}
	(void)printf("ms_wide_line: EGL_VENDOR %s, EGL_VERSION %s\n",
		     eglQueryString(current, EGL_VENDOR), eglQueryString(current, EGL_VERSION));
	/* the probe prints the other facts of the driver before its pictures */
	(void)printf("ms_wide_line: GL_VENDOR %s\n", (const char *)glGetString(GL_VENDOR));
	/* kept in a redirected log if the driver crashes while drawing */
	(void)fflush(stdout);

	errors = ms_wide_line_run(print_line, NULL);

	(void)eglMakeCurrent(current, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
	(void)eglTerminate(current);
	return fflush(stdout) == 0 && errors == 0 ? 0 : 1;
}
