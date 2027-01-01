/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2027 Signal Slot, Inc. */
/*
 * ms_wide_line on a Linux driver: an ES 3.0 context of the system's libEGL,
 * on a small pbuffer or without a surface, and the pictures of
 * ../src/ms_wide_line.c on stdout. Needs no window system: when the default
 * display does not start, Mesa's surfaceless platform is tried.
 */
#include <stdio.h>
#include <string.h>

#include <EGL/egl.h>
#include <EGL/eglext.h>

#include "../src/ms_wide_line.h"

#ifndef EGL_PLATFORM_SURFACELESS_MESA
#define EGL_PLATFORM_SURFACELESS_MESA 0x31DD
#endif

static void print_line(const char *line)
{
	(void)puts(line);
}

static int egl_fail(const char *call)
{
	(void)fprintf(stderr, "ms_wide_line: %s failed: EGL error 0x%x\n", call,
		      (unsigned int)eglGetError());
	return 1;
}

static int has(const char *list, const char *name)
{
	return list != NULL && strstr(list, name) != NULL;
}

/* The started display, EGL_NO_DISPLAY when none starts. */
static EGLDisplay display(void)
{
	EGLDisplay dpy = eglGetDisplay(EGL_DEFAULT_DISPLAY);
	PFNEGLGETPLATFORMDISPLAYEXTPROC get;

	if (dpy != EGL_NO_DISPLAY && eglInitialize(dpy, NULL, NULL)) {
		(void)printf("ms_wide_line: the default EGL display\n");
		return dpy;
	}
	if (!has(eglQueryString(EGL_NO_DISPLAY, EGL_EXTENSIONS), "EGL_MESA_platform_surfaceless")) {
		return EGL_NO_DISPLAY;
	}
	get = (PFNEGLGETPLATFORMDISPLAYEXTPROC)eglGetProcAddress("eglGetPlatformDisplayEXT");
	dpy = get != NULL ? get(EGL_PLATFORM_SURFACELESS_MESA, NULL, NULL) : EGL_NO_DISPLAY;
	if (dpy == EGL_NO_DISPLAY || !eglInitialize(dpy, NULL, NULL)) {
		return EGL_NO_DISPLAY;
	}
	(void)printf("ms_wide_line: Mesa's surfaceless EGL display\n");
	return dpy;
}

int main(void)
{
	/* EGL_SURFACE_TYPE's default is a window, so it is always given */
	EGLint cfg_attribs[] = {
		EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT,
		EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
		EGL_NONE,
	};
	static const EGLint surf_attribs[] = {EGL_WIDTH, 16, EGL_HEIGHT, 16, EGL_NONE};
	static const EGLint ctx_attribs[] = {EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE};
	EGLDisplay dpy = display();
	EGLSurface surf = EGL_NO_SURFACE;
	EGLContext ctx;
	EGLConfig cfg;
	EGLint n = 0;
	int errors;

	if (dpy == EGL_NO_DISPLAY) {
		return egl_fail("eglInitialize");
	}
	(void)printf("ms_wide_line: EGL_VENDOR %s, EGL_VERSION %s\n",
		     eglQueryString(dpy, EGL_VENDOR), eglQueryString(dpy, EGL_VERSION));
	if (eglChooseConfig(dpy, cfg_attribs, &cfg, 1, &n) && n > 0) {
		surf = eglCreatePbufferSurface(dpy, cfg, surf_attribs);
	}
	if (surf == EGL_NO_SURFACE) {
		if (!has(eglQueryString(dpy, EGL_EXTENSIONS), "EGL_KHR_surfaceless_context")) {
			return egl_fail("eglCreatePbufferSurface");
		}
		cfg_attribs[1] = 0; /* any surface type */
		if (!eglChooseConfig(dpy, cfg_attribs, &cfg, 1, &n) || n < 1) {
			return egl_fail("eglChooseConfig");
		}
	}
	(void)eglBindAPI(EGL_OPENGL_ES_API);
	ctx = eglCreateContext(dpy, cfg, EGL_NO_CONTEXT, ctx_attribs);
	if (ctx == EGL_NO_CONTEXT) {
		return egl_fail("eglCreateContext");
	}
	if (!eglMakeCurrent(dpy, surf, surf, ctx)) {
		return egl_fail("eglMakeCurrent");
	}

	errors = ms_wide_line_run(print_line, NULL);

	(void)eglMakeCurrent(dpy, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
	(void)eglTerminate(dpy);
	return fflush(stdout) == 0 && errors == 0 ? 0 : 1;
}
