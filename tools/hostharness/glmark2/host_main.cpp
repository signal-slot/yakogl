/* SPDX-License-Identifier: GPL-3.0-only */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* SPDX-FileCopyrightText: 2008 Ben Smith */
/* SPDX-FileCopyrightText: 2010-2012 Linaro Limited */
/* Derived from glmark2 src/main.cpp (22c527cb), GPL-3.0-or-later upstream; offered here under
 * GPL-3.0-only until LICENSES/GPL-3.0-or-later.txt exists. */
/*
 * host_main.cpp - glmark2-es2 on the host against YakoGL, the Linux OSAL
 * (src/osal/linux.c: GPU memory is malloc'd, every submit completes at once,
 * nothing is rendered) and shim.c (README.md).
 *
 * Upstream's main.cpp with a window system of our own: the native window is
 * a struct gles_native_window over a malloc'd XRGB8888 buffer, which linux.c
 * maps at its host address. Upstream's own main cannot be used: its window
 * systems are X11, Wayland, DRM, ... and the null one has no window.
 *
 *   glmark2-host --gm2-list          the default benchmark list, one per line
 *   glmark2-host <glmark2 options>   upstream's options (run.sh passes
 *                                    "-b :nframes=N -b <entry>")
 *
 * Around every scene, on stderr with the library's lines:
 *   gm2: scene-begin <entry index>
 *   gm2: scene-end <info string>: <ok|failed|unsupported> frames=F draws=D refused=R
 *        gl_errors=E incomplete_draws=I
 * (one line) frames counts the frames the scene drew (MainLoop::draw, each ending
 * in its swap), draws counts glDrawArrays/glDrawElements calls, refused the draws the
 * library refused (yakogl_draws_refused, src/core/backend.rs) during the scene,
 * gl_errors the GL errors its entry points raised (yakogl_gl_errors_raised,
 * src/gl/context.rs) and incomplete_draws the draws that sampled an
 * incomplete texture (yakogl_incomplete_texture_draws, src/gl/draw.rs):
 * the counters the board's GLMARK2 record carries.
 *
 * No picture is read back: the host OSAL renders nothing (its submits
 * complete at once), so every host picture is black whatever the scene draws.
 * The picture value is the board sample's (driver/docs/glmark2.md).
 *
 * A scene whose set-up logged a failed shader compile or program link ends
 * "failed" with no frame drawn, also when glmark2's set-up went on (terrain,
 * desktop blur): the board sample's rule (its after_scene_setup, #11424).
 *
 * Built with GM2_DK_POOL (run.sh GM2_DK_POOL=1, README.md) the window is the
 * STM32MP257F-DK's board_window(), and dk_pool.c is told the scenes and the
 * frames where the board sample tells its kick log.
 */
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <iostream>
#include <string>
#include <vector>

/* upstream glmark2 (GLMARK2_SRC/src) */
#include "benchmark-collection.h"
#include "canvas-generic.h"
#include "default-benchmarks.h"
#include "gl-state-egl.h"
#include "log.h"
#include "main-loop.h"
#include "native-state.h"
#include "options.h"
#include "results-file.h"
#include "scene-collection.h"

#include <EGL/eglplatform.h> /* YakoGL's: struct gles_native_window */

#include "shim.h"

extern "C" unsigned int yakogl_draws_refused(void);
extern "C" unsigned int yakogl_gl_errors_raised(void);
extern "C" unsigned int yakogl_incomplete_texture_draws(void);

namespace {

/* ---- a failed shader in the set-up ------------------------------------- */

/* The stream Log::init hands every log line to (upstream log.cc, extra_out):
 * while armed, it reads the first "Error: " line and notes whether it says a
 * shader compile or a program link failed (Scene::load_shaders_from_strings,
 * scene.cpp:313-339). The board sample decides on the same line
 * (driver/samples/zephyr/glmark2/src/main.cpp, SetupErrors and
 * shader_failed; the words are record.rs glmark2_why's). */
class ShaderErrors : public std::streambuf
{
public:
    void arm()
    {
        armed_ = true;
        seen_ = false;
        failed_ = false;
        line_.clear();
    }
    /* Ends the window: a last line without its newline counts too. */
    bool disarm()
    {
        line_end();
        armed_ = false;
        return failed_;
    }

protected:
    int_type overflow(int_type c) override
    {
        if (c == traits_type::eof()) {
            return traits_type::not_eof(c);
        }
        if (c == '\n') {
            line_end();
        } else if (armed_) {
            line_ += static_cast<char>(c);
        }
        return c;
    }

private:
    void line_end()
    {
        static const char *const failed[] = {"Error: Failed to add vertex shader",
                                             "Error: Failed to add fragment shader",
                                             "Error: Failed to link program"};
        if (armed_ && !seen_ && line_.compare(0, 7, "Error: ") == 0) {
            seen_ = true;
            for (const char *f : failed) {
                failed_ = failed_ || line_.compare(0, std::strlen(f), f) == 0;
            }
        }
        line_.clear();
    }

    bool armed_ = false;
    bool seen_ = false; /* the first error line came */
    bool failed_ = false;
    std::string line_;
};

ShaderErrors s_shader_errors;
std::ostream s_shader_log(&s_shader_errors);

class NativeStateHost : public NativeState
{
public:
    ~NativeStateHost() override { std::free(buf_); }

#if defined(GM2_DK_POOL)
    /* Before eglInitialize, as the board sample calls board_window() before
     * it has a canvas: the window lies in the pool before all that is EGL's. */
    bool init_display() override
    {
        const auto &size = Options::size;
        return nw_.phys != 0 || gm2_dk_window(size.first, size.second, &nw_) == 0;
    }
#else
    bool init_display() override { return true; }
#endif

    /* EGL_DEFAULT_DISPLAY */
    void *display() override { return nullptr; }

    bool create_window(WindowProperties const &p) override
    {
        if (p.width <= 0 || p.height <= 0 || p.width > 8192 || p.height > 8192) {
            return false;
        }
#if defined(GM2_DK_POOL)
        /* one window a run, as on the board */
        if (static_cast<uint32_t>(p.width) != nw_.width || static_cast<uint32_t>(p.height) != nw_.height) {
            return false;
        }
#else
        std::free(buf_);
        const size_t stride = static_cast<size_t>(p.width) * 4u;
        buf_ = std::aligned_alloc(4096, (stride * p.height + 4095) & ~size_t(4095));
        if (!buf_) {
            return false;
        }
        std::memset(buf_, 0, stride * p.height);
        nw_.phys = reinterpret_cast<uintptr_t>(buf_);
        nw_.width = p.width;
        nw_.height = p.height;
        nw_.stride_bytes = stride;
        nw_.format = GLES_NATIVE_FORMAT_XRGB8888;
#endif
        props_ = WindowProperties(p.width, p.height, false, 0, {});
        return true;
    }

    void *window(WindowProperties &p) override
    {
        p = nw_.phys ? props_ : WindowProperties();
        return nw_.phys ? &nw_ : nullptr;
    }

    void visible(bool) override {}
    bool should_quit() override { return false; }
    void flip() override {}

private:
    void *buf_ = nullptr;
    struct gles_native_window nw_ {};
    WindowProperties props_;
};

class RecordingLoop : public MainLoop
{
public:
    RecordingLoop(Canvas &canvas, const std::vector<Benchmark *> &benchmarks)
        : MainLoop(canvas, benchmarks)
    {
    }

    unsigned failed = 0;

    void before_scene_setup() override
    {
        std::fprintf(stderr, "gm2: scene-begin %u\n",
                     static_cast<unsigned>(bench_iter_ - benchmarks_.begin()));
        frames_ = 0;
        draws_ = gm2_draws();
        refused_ = yakogl_draws_refused();
        gl_errors_ = yakogl_gl_errors_raised();
        incomplete_ = yakogl_incomplete_texture_draws();
        s_shader_errors.arm();
#if defined(GM2_DK_POOL)
        gm2_dk_mem(static_cast<unsigned>(bench_iter_ - benchmarks_.begin()), "before setup");
#endif
    }

    void after_scene_setup() override
    {
        if (s_shader_errors.disarm() && scene_setup_status_ == SceneSetupStatusSuccess) {
            scene_setup_status_ = SceneSetupStatusFailure;
            scene_->running(false);
        }
#if defined(GM2_DK_POOL)
        gm2_dk_scene(scene_->info_string().c_str());
#endif
    }

    void draw() override
    {
#if defined(GM2_DK_POOL)
        gm2_dk_frame();
#endif
        MainLoop::draw();
        ++frames_;
    }

    void log_scene_result() override
    {
#if defined(GM2_DK_POOL)
        gm2_dk_scene("");
        gm2_dk_mem(static_cast<unsigned>(bench_iter_ - benchmarks_.begin()), "end");
#endif
        MainLoop::log_scene_result();
        const char *st = scene_setup_status_ == SceneSetupStatusSuccess       ? "ok"
                         : scene_setup_status_ == SceneSetupStatusUnsupported ? "unsupported"
                                                                              : "failed";
        failed += scene_setup_status_ == SceneSetupStatusFailure;
        std::fprintf(stderr,
                     "gm2: scene-end %s: %s frames=%u draws=%lu refused=%u gl_errors=%u "
                     "incomplete_draws=%u\n",
                     scene_->info_string().c_str(), st, frames_, gm2_draws() - draws_,
                     yakogl_draws_refused() - refused_, yakogl_gl_errors_raised() - gl_errors_,
                     yakogl_incomplete_texture_draws() - incomplete_);
    }

private:
    unsigned frames_ = 0;
    unsigned long draws_ = 0;
    unsigned refused_ = 0;
    unsigned gl_errors_ = 0;
    unsigned incomplete_ = 0;
};

} // namespace

int main(int argc, char *argv[])
{
    if (argc == 2 && !std::strcmp(argv[1], "--gm2-list")) {
        for (const auto &b : DefaultBenchmarks::get()) {
            std::printf("%s\n", b.c_str());
        }
        return 0;
    }
    /* one stream with the library's and shim.c's stderr lines, in order */
    std::setvbuf(stdout, nullptr, _IONBF, 0);
    std::cout << std::unitbuf;

    if (!Options::parse_args(argc, argv)) {
        return 1;
    }
    Log::init("glmark2-es2", Options::show_debug, &s_shader_log);
    if (!ResultsFile::init(Options::results_file)) {
        return 1;
    }
    if (Options::show_help || Options::show_version || Options::list_scenes || Options::validate) {
        std::fprintf(stderr, "glmark2-host: not a benchmark run\n");
        return 2;
    }

    NativeStateHost native;
    GLStateEGL gl;
    CanvasGeneric canvas(native, gl, Options::size.first, Options::size.second);
    canvas.offscreen(Options::offscreen);
    canvas.visual_config(Options::visual_config);

    SceneCollection scenes(canvas);
    scenes.register_scenes();

    if (!canvas.init()) {
        std::fprintf(stderr, "gm2: canvas-init-failed\n");
        return 1;
    }
    ResultsFile &results = ResultsFile::get();
    results.begin();
    results.begin_info();
    Log::info("=======================================================\n");
    Log::info("    glmark2 %s\n", GLMARK_VERSION);
    Log::info("=======================================================\n");
    canvas.print_info();
    Log::info("=======================================================\n");
    results.end_info();
    canvas.visible(true);

    BenchmarkCollection collection;
    collection.populate_from_options();
    unsigned failed;
    {
        RecordingLoop loop(canvas, collection.benchmarks());
        while (loop.step()) {
        }
        Log::info("                                  glmark2 Score: %u \n", loop.score());
        failed = loop.failed;
    }
    results.end();
    return failed ? 3 : 0;
}
