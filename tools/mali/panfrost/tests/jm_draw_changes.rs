// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What the application changes between two draws of one program reaches the
//! GPU, and nothing else of the draw changes with it. The arch-7 back end
//! keeps a program's tables, its place in the frame and the descriptors that
//! draws repeat (src/mali/backend_jm.rs `KeptTables`, src/mali/arch.rs
//! `JmProgramCache`, src/mali/jm/packed.rs); a kept value that outlived a
//! change would draw the picture of the draw before.
//!
//! Each case draws one program with a value, another one and the first one
//! again in one frame over the G31 mock, and reads the three jobs back
//! through their descriptors to the bytes that these name.
//!
//! `cargo test -p yakogl-mali-panfrost --test jm_draw_changes`, with and
//! without `--features report-es2`

use std::collections::BTreeMap;
use std::ffi::{c_void, CString};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};

use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::{glDrawArrays, glDrawElements};
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::{
    glBindFramebuffer, glBindRenderbuffer, glCheckFramebufferStatus, glFramebufferRenderbuffer, glGenFramebuffers,
    glGenRenderbuffers, glRenderbufferStorage,
};
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glShaderSource};
use yakogl::gl::state::*;
use yakogl::gl::texture::{
    glActiveTexture, glBindTexture, glGenTextures, glTexImage2D, glTexParameteri, glTexSubImage2D,
};
use yakogl::gl::vertex::{
    glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttrib4f, glVertexAttribPointer,
};
use yakogl::mali::genxml::v7::{
    Attribute, AttributeBuffer, AttributeBufferContinuationNpot, AttributeType, Blend, ComputeJob, Draw, Format,
    IndexType, IndexedVertexJob, Invocation, JobHeader, JobType, Primitive, PrimitiveSize, RendererState, Sampler,
    SurfaceWithStride, Texture, TilerJob, UniformBuffer, Viewport,
};
use yakogl_mali_panfrost::jm_walk::{unpack_renderer_state, Memory, Stage};
use yakogl_mali_panfrost::mock_g31;

const VS: &str = "attribute vec4 p;\nattribute vec4 a;\nuniform vec4 off;\nuniform float scale[2];\n\
                  varying vec4 v;\nvoid main() { gl_Position = p * scale[1] + off; v = a; }\n";
const FS: &str = "precision highp float;\nvarying vec4 v;\nuniform vec4 tint;\nuniform sampler2D t;\n\
                  void main() { gl_FragColor = texture2D(t, v.xy) * tint; }\n";
/// The same interface with a varying read twice: other code.
const FS_OTHER: &str = "precision highp float;\nvarying vec4 v;\nuniform vec4 tint;\nuniform sampler2D t;\n\
                        void main() { gl_FragColor = texture2D(t, v.xy) * tint + v; }\n";

/// The library is single-threaded; the tests of this file take turns.
static TURN: Mutex<()> = Mutex::new(());

/// The colour targets of the test's draws, each with a Blend descriptor.
static TARGETS: AtomicUsize = AtomicUsize::new(1);

/// A test's turn: its context goes with it, of which EGL has a few only.
struct Turn(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Turn {
    fn take() -> Turn {
        Turn(TURN.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        no_context();
        TARGETS.store(1, Relaxed);
    }
}

/// The current context and its surface destroyed, if there is one.
fn no_context() {
    // SAFETY: EGL 1.5's calls on this thread.
    unsafe {
        let (dpy, ctx, surf) = (eglGetDisplay(null_mut()), eglGetCurrentContext(), eglGetCurrentSurface(EGL_DRAW));
        if !ctx.is_null() {
            eglMakeCurrent(dpy, null_mut(), null_mut(), null_mut());
            assert_eq!((eglDestroyContext(dpy, ctx), eglDestroySurface(dpy, surf)), (1, 1));
        }
    }
}

/// An ES `version` context with a 64x64 framebuffer of colour, depth and
/// stencil, current, in place of the test's before: its state is GL's initial
/// one.
fn context(version: i32) {
    mock_g31::install();
    // SAFETY: EGL 1.5's and GL ES 2.0's calls on this thread; the attribute
    // lists end with EGL_NONE.
    unsafe {
        let dpy = eglGetDisplay(null_mut());
        assert_eq!(eglInitialize(dpy, null_mut(), null_mut()), 1);
        no_context();
        let attribs = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE];
        let (mut cfg, mut n) = (null_mut(), 0);
        assert!(eglChooseConfig(dpy, attribs.as_ptr(), &mut cfg, 1, &mut n) == 1 && n == 1);
        let surf = eglCreatePbufferSurface(dpy, cfg, [EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE].as_ptr());
        let ctx = eglCreateContext(dpy, cfg, null_mut(), [EGL_CONTEXT_CLIENT_VERSION, version, EGL_NONE].as_ptr());
        assert_eq!(eglMakeCurrent(dpy, surf, surf, ctx), 1);
        let (mut fbo, mut rb) = (0, [0; 2]);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glGenRenderbuffers(2, rb.as_mut_ptr());
        for (r, format) in rb.into_iter().zip([GL_RGBA8, GL_DEPTH24_STENCIL8_OES]) {
            glBindRenderbuffer(GL_RENDERBUFFER, r);
            glRenderbufferStorage(GL_RENDERBUFFER, format, 64, 64);
        }
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb[0]);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb[1]);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb[1]);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glViewport(0, 0, 64, 64);
    }
}

/// `vs` and `fs` linked, `p` and `a` at locations 0 and 1, and in use.
unsafe fn program(vs: &str, fs: &str) -> u32 {
    let p = glCreateProgram();
    for (kind, text) in [(GL_VERTEX_SHADER, vs), (GL_FRAGMENT_SHADER, fs)] {
        let s = glCreateShader(kind);
        let text = CString::new(text).unwrap();
        glShaderSource(s, 1, &text.as_ptr(), null());
        glCompileShader(s);
        glAttachShader(p, s);
    }
    glBindAttribLocation(p, 0, c"p".as_ptr());
    glBindAttribLocation(p, 1, c"a".as_ptr());
    glLinkProgram(p);
    let mut ok = 0;
    glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
    assert_eq!(ok, 1, "{fs}");
    glUseProgram(p);
    p
}

unsafe fn at(p: u32, name: &str) -> i32 {
    let name = CString::new(name).unwrap();
    let l = glGetUniformLocation(p, name.as_ptr());
    assert!(l >= 0, "{name:?}");
    l
}

/// A 2D texture of `w`x`h` texels of the byte `v`, bound.
unsafe fn texture(w: i32, h: i32, v: u8) -> u32 {
    let mut t = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    let texels = vec![v; (4 * w * h) as usize];
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as i32, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels.as_ptr().cast());
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as i32);
    t
}

/// A buffer of `n` floats from `first` up, bound to `target`.
unsafe fn floats(first: f32, n: usize) -> u32 {
    let v: Vec<f32> = (0..n).map(|k| first + k as f32).collect();
    let mut b = 0;
    glGenBuffers(1, &mut b);
    glBindBuffer(GL_ARRAY_BUFFER, b);
    glBufferData(GL_ARRAY_BUFFER, 4 * n as isize, v.as_ptr().cast(), GL_STATIC_DRAW);
    b
}

/// The program, its uniforms, its texture and its two arrays set, as every
/// case starts.
unsafe fn scene() -> u32 {
    let p = program(VS, FS);
    glUniform4f(at(p, "off"), 0.5, 0.25, 0.0, 1.0);
    glUniform1fv(at(p, "scale[0]"), 2, [3.0f32, 5.0].as_ptr());
    glUniform4f(at(p, "tint"), 0.125, 0.375, 0.625, 0.875);
    texture(4, 4, 0x40);
    floats(100.0, 64);
    for l in 0..2 {
        glEnableVertexAttribArray(l);
        glVertexAttribPointer(l, 4, GL_FLOAT, 0, 32, (16 * l as usize) as *const c_void);
    }
    p
}

/// What a job gives the GPU, by the name of the part: each descriptor's
/// fields, an address followed to the bytes it names.
type Seen = BTreeMap<String, String>;

struct Reader(Memory);

impl Reader {
    fn bytes(&self, gpu: u64, len: usize) -> &[u8] {
        self.0.read(gpu, len).unwrap_or_else(|| panic!("{len} bytes at {gpu:#x}"))
    }

    fn array<const N: usize>(&self, gpu: u64) -> &[u8; N] {
        self.bytes(gpu, N).try_into().unwrap()
    }

    fn words(&self, gpu: u64, n: usize) -> String {
        if n == 0 {
            return String::new();
        }
        let w = self.bytes(gpu, 4 * n).as_chunks::<4>().0.iter();
        w.map(|w| format!("{:08x}", u32::from_le_bytes(*w))).collect::<Vec<_>>().join(" ")
    }

    /// The attribute buffer at `gpu`, and how it moves from one vertex or
    /// instance to the next.
    fn attribute_buffer(&self, gpu: u64) -> (String, AttributeBuffer) {
        let bytes: &[u8; AttributeBuffer::LENGTH] = self.array(gpu);
        let arms: &[&str] = match AttributeType(u32::from(bytes[0]) & 0x3f) {
            AttributeType::_1D_MODULUS => &["Divisor"],
            AttributeType::_1D_POT_DIVISOR => &["Divisor R"],
            AttributeType::_1D_NPOT_DIVISOR => &["Divisor R", "Divisor E"],
            _ => &[],
        };
        let b = AttributeBuffer::unpack_as(bytes, arms).unwrap();
        let mut step = format!("{:?} {} {} {}", b.type_, b.divisor, b.divisor_r, b.divisor_e);
        if b.type_ == AttributeType::_1D_NPOT_DIVISOR {
            let next = self.array(gpu + AttributeBuffer::LENGTH as u64);
            let c = AttributeBufferContinuationNpot::unpack(next).unwrap();
            step += &format!(" {:#x} {}", c.divisor_numerator, c.divisor);
        }
        (step, b)
    }

    /// The Blend descriptor at `gpu`. One that names a blend shader (mode 0,
    /// the low bits of word 2) has the shader's first words in place of its
    /// address, whose upper half is the fragment `program`'s: a frame may
    /// hold the same shader twice.
    fn blend(&self, gpu: u64, program: u64) -> String {
        let [equation, constant, internal, pc] = [0, 4, 8, 12].map(|i| u32::from_le_bytes(*self.array(gpu + i)));
        if internal & 3 != 0 {
            return self.words(gpu, Blend::LENGTH / 4);
        }
        let code = self.words((program >> 32 << 32) | u64::from(pc & !15), 44);
        format!("{equation:08x} {constant:08x} shader {code}")
    }

    /// One stage's part of a job: its draw descriptor `d`.
    fn stage(&self, s: &str, d: &Draw, vertices: usize, out: &mut Seen) {
        let mut put = |what: String, v: String| assert!(out.insert(format!("{s} {what}"), v).is_none());
        let stage = if s == "vs" { Stage::Vertex } else { Stage::Fragment };
        let mut r = unpack_renderer_state(self.array(d.state), stage).unwrap();
        put("words".into(), self.words(d.push_uniforms, 2 * r.preload.uniform_count as usize));
        for i in 0..r.properties.uniform_buffer_count as usize {
            let u = UniformBuffer::unpack(self.array(d.uniform_buffers + (i * UniformBuffer::LENGTH) as u64)).unwrap();
            put(format!("block {i}"), self.words(u.pointer, if u.pointer == 0 { 0 } else { 4 * u.entries as usize }));
        }
        for i in 0..r.shader.attribute_count as usize {
            let a = Attribute::unpack(self.array(d.attributes + (i * Attribute::LENGTH) as u64)).unwrap();
            put(format!("attribute {i} format"), format!("{:?}", Format(a.format >> 12)));
            put(format!("attribute {i} order"), (a.format & 0xfff).to_string());
            if a.format >> 12 == Format::CONSTANT.0 {
                continue;
            }
            let b = d.attribute_buffers + (a.buffer_index as usize * AttributeBuffer::LENGTH) as u64;
            let (step, b) = self.attribute_buffer(b);
            put(format!("attribute {i} step"), step);
            let rows = (0..vertices).map(|v| {
                let at = b.pointer.wrapping_add_signed(a.offset.into()) + v as u64 * u64::from(b.stride);
                self.words(at, 4)
            });
            put(format!("attribute {i} values"), rows.collect::<Vec<_>>().join(" "));
            put(format!("attribute {i} stride"), b.stride.to_string());
        }
        for i in 0..r.shader.texture_count as usize {
            let mut t = Texture::unpack(self.array(d.textures + (i * Texture::LENGTH) as u64)).unwrap();
            let f = SurfaceWithStride::unpack(self.array(t.surfaces)).unwrap();
            t.surfaces = 0;
            put(format!("texture {i}"), format!("{t:?} {} {}", f.row_stride, f.surface_stride));
            put(format!("texture {i} texel"), self.words(f.pointer, 1));
            let s = Sampler::unpack(self.array(d.samplers + (i * Sampler::LENGTH) as u64)).unwrap();
            put(format!("sampler {i}"), format!("{s:?}"));
        }
        if s == "fs" {
            let v = Viewport::unpack(self.array(d.viewport)).unwrap();
            put("viewport".into(), format!("{v:?}"));
            put("blend".into(), self.blend(d.state + RendererState::LENGTH as u64, r.shader.shader));
            for k in 1..TARGETS.load(Relaxed) {
                let at = RendererState::LENGTH + k * Blend::LENGTH;
                put(format!("blend {k}"), self.blend(d.state + at as u64, r.shader.shader));
            }
            put("faces".into(), format!("{:?}", (d.front_face_ccw, d.cull_front_face, d.cull_back_face)));
            put("query".into(), format!("{:?} {:#x}", d.occlusion_query, d.occlusion));
        }
        put("instance size".into(), d.instance_size.to_string());
        put("code".into(), self.words(r.shader.shader & !15, 32));
        r.shader.shader = 0;
        r.secondary_shader = 0;
        put("state".into(), format!("{r:?}"));
    }

    /// The draws of the chain at `head`.
    fn draws(&self, mut head: u64) -> Vec<Seen> {
        let mut out = Vec::new();
        let mut vertex: Option<Draw> = None;
        while head != 0 {
            let h = JobHeader::unpack(self.array(head)).unwrap();
            let draw = |at: usize| Draw::unpack(self.array(head + at as u64)).unwrap();
            let (invocation, primitive, size, fs) = match h.type_ {
                JobType::INDEXED_VERTEX => {
                    vertex = Some(draw(IndexedVertexJob::VERTEX_DRAW_OFFSET));
                    (
                        IndexedVertexJob::INVOCATION_OFFSET,
                        IndexedVertexJob::PRIMITIVE_OFFSET,
                        IndexedVertexJob::PRIMITIVE_SIZE_OFFSET,
                        draw(IndexedVertexJob::FRAGMENT_DRAW_OFFSET),
                    )
                }
                JobType::VERTEX => {
                    vertex = Some(draw(ComputeJob::DRAW_OFFSET));
                    head = h.next;
                    continue;
                }
                JobType::TILER => (
                    TilerJob::INVOCATION_OFFSET,
                    TilerJob::PRIMITIVE_OFFSET,
                    TilerJob::PRIMITIVE_SIZE_OFFSET,
                    draw(TilerJob::DRAW_OFFSET),
                ),
                _ => {
                    head = h.next;
                    continue;
                }
            };
            let vs = vertex.take().expect("a vertex part");
            let mut seen = Seen::new();
            /* the instances less one stand above the vertices less one */
            let i = Invocation::unpack(self.array(head + invocation as u64)).unwrap();
            let above = |v: u32| v.checked_shr(i.workgroups_z_shift).unwrap_or(0);
            let vertices =
                (i.invocations - above(i.invocations).checked_shl(i.workgroups_z_shift).unwrap_or(0)) as usize + 1;
            seen.insert("vertices".into(), vertices.to_string());
            seen.insert("instances".into(), (above(i.invocations) + 1).to_string());
            let mut p = Primitive::unpack(self.array(head + primitive as u64)).unwrap();
            let bytes = match p.index_type {
                IndexType::UINT16 => 2 * p.index_count as usize,
                IndexType::UINT32 => 4 * p.index_count as usize,
                _ => 0,
            };
            if bytes != 0 {
                seen.insert("indices".into(), format!("{:?}", self.bytes(p.indices, bytes)));
            }
            p.indices = 0;
            seen.insert("primitive".into(), format!("{p:?} {}", fs.offset_start));
            let s = PrimitiveSize::unpack_as(self.array(head + size as u64), &["Fixed Sized"]).unwrap();
            seen.insert("line width".into(), format!("{s:?}"));
            self.stage("vs", &vs, vertices, &mut seen);
            self.stage("fs", &fs, vertices, &mut seen);
            out.push(seen);
            head = h.next;
        }
        out
    }
}

/// The draws of one frame, `draws` made between a clear and a flush.
fn frame(draws: impl FnOnce()) -> Vec<Seen> {
    let before = mock_g31::with(|m| m.kicks.len());
    // SAFETY: GL ES 2.0's calls on the current context.
    unsafe {
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        draws();
        glFlush();
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    assert_eq!(yakogl::backend::yakogl_draws_refused(), 0);
    mock_g31::with(|m| {
        assert_eq!(m.kicks.len(), before + 1, "one frame");
        let mut mem = Memory::new();
        for (gpu, bytes, _) in &m.bufs {
            mem.add(*gpu, bytes.to_vec());
        }
        Reader(mem).draws(m.kicks[before].vertex_tiler)
    })
}

unsafe fn triangle() {
    glDrawArrays(GL_TRIANGLES, 0, 3);
}

/// Three draws in one frame, `set(0)`, `set(1)` and `set(0)` before them:
/// the parts of `changed`, and no other, differ between the first two, and
/// the third is the first again. The second draw, for the caller's look at a
/// value.
fn check(name: &str, changed: &[&str], mut set: impl FnMut(usize), draw: unsafe fn()) -> Seen {
    let seen = frame(|| {
        for k in [0, 1, 0] {
            set(k);
            // SAFETY: a draw on the current context.
            unsafe { draw() };
        }
    });
    let [first, second, third] = <[Seen; 3]>::try_from(seen).unwrap_or_else(|s| panic!("{name}: {} draws", s.len()));
    assert_eq!(first, third, "{name}: the first value again");
    let differ: Vec<&str> = (first.keys().chain(second.keys()))
        .filter(|k| first.get(*k) != second.get(*k))
        .map(String::as_str)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    assert_eq!(differ, changed, "{name}\n{first:#?}\n{second:#?}");
    second
}

fn hex(v: f32) -> String {
    format!("{:08x}", v.to_bits())
}

/// Indices at every offset from 0 to 3, each with an aligned draw before and
/// after it in the same frame: all are drawn, with the application's indices.
/// The mock refuses the whole frame for one list that is at no multiple of
/// its size, as the GPU may end the frame's chain there.
#[test]
fn indices_at_any_offset_reach_the_gpu_aligned() {
    const INDICES: [u32; 6] = [1, 2, 3, 1, 3, 4];
    let _turn = Turn::take();
    context(if cfg!(feature = "report-es2") { 2 } else { 3 });
    // SAFETY: GL ES 2.0's calls on the current context, with live pointers.
    unsafe {
        scene();
        let sizes: &[usize] = if cfg!(feature = "report-es2") { &[2] } else { &[2, 4] };
        for &size in sizes {
            let ty = if size == 2 { GL_UNSIGNED_SHORT } else { GL_UNSIGNED_INT };
            let list: Vec<u8> = INDICES.iter().flat_map(|i| i.to_le_bytes()[..size].to_vec()).collect();
            let buffers = [0, 1, 2, 3].map(|offset| {
                let (mut b, bytes) = (0, [&[0xff; 3][..offset], &list].concat());
                glGenBuffers(1, &mut b);
                glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, b);
                glBufferData(GL_ELEMENT_ARRAY_BUFFER, bytes.len() as isize, bytes.as_ptr().cast(), GL_STATIC_DRAW);
                b
            });
            let draw = |offset: usize| {
                glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, buffers[offset]);
                glDrawElements(GL_TRIANGLES, 6, ty, offset as *const c_void);
            };
            let seen = frame(|| {
                draw(0);
                for offset in 0..4 {
                    draw(offset);
                    draw(0);
                }
            });
            assert_eq!(seen.len(), 9, "{size} bytes an index");
            for (k, s) in seen.iter().enumerate() {
                assert_eq!(s["indices"], format!("{list:?}"), "{size} bytes an index, draw {k}");
                assert_eq!(s, &seen[0], "{size} bytes an index, draw {k}");
            }
        }
    }
}

/// Many draws whose varyings need more memory than the heap has: where a
/// chunk cannot be had, at the first one or at any after it, the frame ends
/// and the draws go on in the next. None is refused, and each has what it has
/// with memory for all.
#[test]
fn a_full_heap_ends_the_frame_and_loses_no_draw() {
    const DRAWS: usize = 700;
    const VERTICES: i32 = 198;
    const KIB: usize = 1024;
    let _turn = Turn::take();
    /* the draws, and how many frames they took, with `room` bytes left */
    let run = |room: Option<usize>| {
        mock_g31::install();
        // SAFETY: EGL 1.5's and GL ES 2.0's calls on this thread, with live
        // pointers.
        unsafe {
            /* the back end starts anew: its frame slots keep their chunks */
            no_context();
            assert_eq!(eglTerminate(eglGetDisplay(null_mut())), 1);
            yakogl::backend::shutdown();
            context(2);
            let p = scene();
            let off = at(p, "off");
            floats(100.0, 8 * VERTICES as usize);
            for l in 0..2 {
                glVertexAttribPointer(l, 4, GL_FLOAT, 0, 32, (16 * l as usize) as *const c_void);
            }
            glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
            let draw = |k: usize| {
                glViewport(k as i32 % 16, 0, 16, 16);
                glUniform4f(off, k as f32, 0.0, 0.0, 1.0);
                glDrawArrays(GL_TRIANGLES, 0, VERTICES);
            };
            /* both slots have what a frame needs beside its draws */
            draw(0);
            glFlush();
            draw(0);
            glFlush();
            let mut kicks = mock_g31::with(|m| {
                (m.heap, m.refused) = (room.map_or(usize::MAX, |r| m.live + r), 0);
                m.kicks.len()
            });
            let first = kicks;
            let mut seen = Vec::new();
            for k in 0..=DRAWS {
                if k < DRAWS {
                    draw(k);
                } else {
                    glFlush();
                }
                /* a frame is read before its slot is another's */
                let new = mock_g31::with(|m| {
                    (m.kicks.len() > kicks).then(|| {
                        let mut mem = Memory::new();
                        for (gpu, bytes, _) in &m.bufs {
                            mem.add(*gpu, bytes.to_vec());
                        }
                        (m.kicks.len(), Reader(mem).draws(m.kicks[kicks].vertex_tiler))
                    })
                });
                if let Some((n, draws)) = new {
                    assert_eq!(n, kicks + 1, "one frame at draw {k}");
                    kicks = n;
                    seen.extend(draws);
                }
            }
            assert_eq!(glGetError(), GL_NO_ERROR);
            assert_eq!(yakogl::backend::yakogl_draws_refused(), 0);
            let refused = mock_g31::with(|m| {
                m.heap = usize::MAX;
                m.refused
            });
            assert_eq!(refused > 0, room.is_some(), "{room:?}");
            (seen, kicks - first)
        }
    };
    let (all, frames) = run(None);
    assert_eq!((all.len(), frames), (DRAWS, 1));
    /* the first chunk that cannot be had, with nothing or 64 KiB in its
     * place: the first (384 KiB, as large as the pool's own memory), the
     * second (768), the third and the fourth (1 MiB each) */
    let mut last = usize::MAX;
    for room in [0, 64, 384, 448, 1152, 1216, 2176, 2240] {
        let (seen, frames) = run(Some(room * KIB));
        assert_eq!(seen.len(), DRAWS, "{room} KiB");
        for (k, (s, want)) in seen.iter().zip(&all).enumerate() {
            assert_eq!(s, want, "{room} KiB, draw {k}");
        }
        assert!(frames > 1 && frames <= last, "{room} KiB: {frames} frames after {last}");
        last = frames;
    }
}

#[test]
fn a_change_between_two_draws_reaches_the_gpu() {
    let _turn = Turn::take();
    context(2);
    // SAFETY: GL ES 2.0's calls on the current context, with live pointers.
    unsafe {
        let p = scene();
        let (off, scale, tint) = (at(p, "off"), at(p, "scale[0]"), at(p, "tint"));

        /* the viewport: its descriptor's box and the vertex shader's words */
        let s = check(
            "glViewport",
            &["fs viewport", "vs block 1", "vs words"],
            |k| glViewport(8 * k as i32, 0, 16, 16),
            triangle,
        );
        assert!(s["fs viewport"].contains("scissor_minimum_x: 8"), "{}", s["fs viewport"]);
        glViewport(0, 0, 64, 64);
        let s = check(
            "glDepthRangef",
            &["fs viewport", "vs block 1", "vs words"],
            |k| glDepthRangef(0.0, [1.0, 0.5][k]),
            triangle,
        );
        assert!(s["fs viewport"].contains("maximum_z: 0.5"), "{}", s["fs viewport"]);
        glDepthRangef(0.0, 1.0);
        glEnable(GL_SCISSOR_TEST);
        let s = check("glScissor", &["fs viewport"], |k| glScissor(0, 0, [16, 24][k], 16), triangle);
        assert!(s["fs viewport"].contains("scissor_maximum_x: 23"), "{}", s["fs viewport"]);
        glDisable(GL_SCISSOR_TEST);

        /* the uniforms of both stages, the array's second element too */
        let s = check("a vertex uniform", &["vs words"], |k| glUniform4f(off, 9.0 + k as f32, 0.0, 0.0, 1.0), triangle);
        assert!(s["vs words"].contains(&hex(10.0)), "{}", s["vs words"]);
        let s = check(
            "a uniform array",
            &["vs words"],
            |k| glUniform1fv(scale, 2, [1.0f32, 7.0 + k as f32].as_ptr()),
            triangle,
        );
        assert!(s["vs words"].contains(&hex(8.0)), "{}", s["vs words"]);
        let s =
            check("a fragment uniform", &["fs words"], |k| glUniform4f(tint, 11.0 + k as f32, 0., 0., 1.), triangle);
        assert!(s["fs words"].contains(&hex(12.0)), "{}", s["fs words"]);

        /* the texture: another image, another size, another sampler state */
        let t = [texture(4, 4, 0x11), texture(4, 4, 0x22), texture(8, 2, 0x11)];
        let s = check("another texture", &["fs texture 0 texel"], |k| glBindTexture(GL_TEXTURE_2D, t[k]), triangle);
        assert_eq!(s["fs texture 0 texel"], "22222222");
        let s = check("another size", &["fs texture 0"], |k| glBindTexture(GL_TEXTURE_2D, t[2 * k]), triangle);
        assert!(s["fs texture 0"].contains("width: 8, height: 2"), "{}", s["fs texture 0"]);
        let wrap = |k: usize| {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, [GL_REPEAT, GL_CLAMP_TO_EDGE][k] as i32);
        };
        check("glTexParameteri", &["fs sampler 0"], wrap, triangle);
        /* an image given again between two draws, of another size */
        let image = |k: usize| {
            let (w, h) = [(4, 4), (2, 2)][k];
            let texels = [0x33u8; 64];
            let bytes = texels.as_ptr().cast();
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as i32, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, bytes);
        };
        let s = check("glTexImage2D", &["fs texture 0"], image, triangle);
        assert!(s["fs texture 0"].contains("width: 2, height: 2"), "{}", s["fs texture 0"]);

        /* the arrays */
        let array = |size: i32, stride: i32, at: usize| {
            glVertexAttribPointer(1, size, GL_FLOAT, 0, stride, at as *const c_void);
        };
        let values = "vs attribute 1 values";
        let s = check("an array's offset", &[values], |k| array(4, 32, 16 + 4 * k), triangle);
        assert!(s[values].starts_with(&hex(105.0)), "{}", s[values]);
        check("an array's stride", &["vs attribute 1 stride", values], |k| array(4, [32, 48][k], 16), triangle);
        /* the fetch fills the two components it lacks
         * (an_array_is_fetched_where_it_lies_in_its_own_format) */
        let record = ["vs attribute 1 format", "vs attribute 1 order"];
        let s = check("an array's size", &record, |k| array([4, 2][k], 32, 16), triangle);
        assert_eq!(s[record[0]], format!("{:?}", Format::RG32F));
        array(4, 32, 16);
        let buffers = [floats(200.0, 64), floats(300.0, 64)];
        let other = |k: usize| {
            glBindBuffer(GL_ARRAY_BUFFER, buffers[k]);
            array(4, 32, 16);
        };
        let s = check("another buffer", &[values], other, triangle);
        assert!(s[values].starts_with(&hex(304.0)), "{}", s[values]);
        glDisableVertexAttribArray(1);
        let s = check("glVertexAttrib4f", &[values], |k| glVertexAttrib4f(1, 1.0 + k as f32, 0., 0., 1.), triangle);
        assert!(s[values].starts_with(&hex(2.0)), "{}", s[values]);
        glEnableVertexAttribArray(1);

        /* the fragment state */
        check("glColorMask", &["fs blend", "fs state"], |k| glColorMask(1, 1 - k as u8, 1, 1), triangle);
        glColorMask(1, 1, 1, 1);
        check(
            "glEnable(GL_BLEND)",
            &["fs blend", "fs state"],
            |k| {
                glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
                [glDisable as unsafe extern "C" fn(u32), glEnable][k](GL_BLEND)
            },
            triangle,
        );
        glEnable(GL_BLEND);
        check("glBlendFunc", &["fs blend"], |k| glBlendFunc(GL_ONE, [GL_ONE, GL_SRC_COLOR][k]), triangle);
        /* one constant for the four channels is the descriptor's */
        glBlendFunc(GL_CONSTANT_COLOR, GL_ZERO);
        check(
            "glBlendColor",
            &["fs blend", "fs block 1", "fs words"],
            |k| {
                let c = [0.25, 0.5][k];
                glBlendColor(c, c, c, c)
            },
            triangle,
        );
        glDisable(GL_BLEND);
        glEnable(GL_STENCIL_TEST);
        let s = check("glStencilFunc", &["fs state"], |k| glStencilFunc(GL_EQUAL, 1 + k as i32, 0xff), triangle);
        assert!(s["fs state"].contains("reference_value: 2"), "{}", s["fs state"]);
        glDisable(GL_STENCIL_TEST);
        glEnable(GL_DEPTH_TEST);
        check("glDepthFunc", &["fs state"], |k| glDepthFunc([GL_LESS, GL_GREATER][k]), triangle);
        check("glDepthMask", &["fs state"], |k| glDepthMask(k as u8), triangle);
        glDisable(GL_DEPTH_TEST);
        glEnable(GL_POLYGON_OFFSET_FILL);
        let s = check("glPolygonOffset", &["fs state"], |k| glPolygonOffset(1.0 + k as f32, 0.0), triangle);
        assert!(s["fs state"].contains("depth_factor: 2.0"), "{}", s["fs state"]);
        glPolygonOffset(0.0, 0.0);
        glDisable(GL_POLYGON_OFFSET_FILL);
        glEnable(GL_CULL_FACE);
        check("glCullFace", &["fs faces"], |k| glCullFace([GL_BACK, GL_FRONT][k]), triangle);
        glDisable(GL_CULL_FACE);
        unsafe fn lines() {
            glDrawArrays(GL_LINES, 0, 2);
        }
        check("glLineWidth", &["line width"], |k| glLineWidth(1.0 + k as f32), lines);

        /* the indices, from an element buffer */
        let mut eb = [0; 2];
        glGenBuffers(2, eb.as_mut_ptr());
        for (b, v) in eb.into_iter().zip([[0u16, 1, 2], [2, 1, 0]]) {
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, b);
            glBufferData(GL_ELEMENT_ARRAY_BUFFER, 6, v.as_ptr().cast(), GL_STATIC_DRAW);
        }
        unsafe fn elements() {
            glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, null());
        }
        check("other indices", &["indices"], |k| glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, eb[k]), elements);
    }
}

/// Blend constants a descriptor cannot hold (they differ by channel) are the
/// blend shader's, which reads them from the fragment stage's sysvals or has
/// them in its code: the second draw's constants are in one of the two.
#[test]
fn a_blend_shader_s_constant_reaches_the_gpu() {
    let _turn = Turn::take();
    context(2);
    // SAFETY: as above.
    unsafe {
        scene();
        glEnable(GL_BLEND);
        glBlendFunc(GL_CONSTANT_COLOR, GL_ZERO);
        let seen = frame(|| {
            for k in [0, 1, 0] {
                glBlendColor([0.25, 0.75][k], 0.5, 0.5, 1.0);
                triangle();
            }
        });
        let own = |s: &Seen| -> Seen {
            s.iter()
                .filter(|(k, _)| k.starts_with("fs words") || k.starts_with("fs block"))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        };
        assert_ne!(own(&seen[0]), own(&seen[1]));
        assert_eq!(own(&seen[0]), own(&seen[2]));
        assert!(own(&seen[1]).values().any(|v| v.contains(&hex(0.75))), "{:?}", own(&seen[1]));
    }
}

/// Programs drawn in turn, more of them than the back end keeps tables for,
/// and one linked again under the same name between two draws: each draw has
/// its own program's code, words and formats.
#[test]
fn a_draw_has_its_own_program_s_tables() {
    let _turn = Turn::take();
    context(2);
    // SAFETY: as above.
    unsafe {
        scene();
        let programs: Vec<u32> = (0..6)
            .map(|k| {
                let p = program(VS, if k % 2 == 0 { FS } else { FS_OTHER });
                glUniform4f(at(p, "off"), 20.0 + k as f32, 0.0, 0.0, 1.0);
                glUniform4f(at(p, "tint"), 40.0 + k as f32, 0.0, 0.0, 1.0);
                glUniform1fv(at(p, "scale[0]"), 2, [1.0f32, 60.0 + k as f32].as_ptr());
                p
            })
            .collect();
        let order = [0, 1, 0, 1, 2, 3, 4, 5, 0, 5, 1];
        let seen = frame(|| {
            for k in order {
                glUseProgram(programs[k]);
                triangle();
            }
        });
        assert_eq!(seen.len(), order.len());
        for (s, k) in seen.iter().zip(order) {
            for (part, v) in [("vs words", 20.0), ("vs words", 60.0), ("fs words", 40.0)] {
                assert!(s[part].contains(&hex(v + k as f32)), "program {k}: {part} {}", s[part]);
            }
            assert_eq!(s["fs code"], seen[k % 2]["fs code"], "program {k}");
        }
        assert_ne!(seen[0]["fs code"], seen[1]["fs code"]);

        /* linked again: the same name, the other fragment shader */
        let p = program(VS, FS);
        let link = |fs: &str| {
            let mut shaders = [0u32; 2];
            glGetAttachedShaders(p, 2, null_mut(), shaders.as_mut_ptr());
            let text = CString::new(fs).unwrap();
            glShaderSource(shaders[1], 1, &text.as_ptr(), null());
            glCompileShader(shaders[1]);
            glLinkProgram(p);
            glUseProgram(p);
        };
        let s = frame(|| {
            triangle();
            link(FS_OTHER);
            triangle();
            link(FS);
            triangle();
        });
        assert_eq!(s[0]["fs code"], seen[0]["fs code"]);
        assert_eq!(s[1]["fs code"], seen[1]["fs code"]);
        assert_eq!(s[2]["fs code"], seen[0]["fs code"]);
    }
}

/// The scalar type of an ES 3.00 vertex input is its program's: programs
/// whose sources differ in it alone, drawn in turn from one array.
#[cfg(not(feature = "report-es2"))]
#[test]
fn an_input_s_type_is_its_program_s() {
    use yakogl::gl::vertex::{glVertexAttribI4i, glVertexAttribIPointer};
    let _turn = Turn::take();
    context(3);
    let vs = |t: &str| {
        format!(
            "#version 300 es\nin vec4 p;\nin {t}vec4 a;\nout vec4 v;\nvoid main() {{ gl_Position = p; v = vec4(a); }}\n"
        )
    };
    let fs = "#version 300 es\nprecision highp float;\nin vec4 v;\nout vec4 c;\nvoid main() { c = v; }\n";
    // SAFETY: as above.
    unsafe {
        let programs = ["i", "u"].map(|t| program(&vs(t), fs));
        floats(1.0, 64);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 32, null());
        glEnableVertexAttribArray(1);
        let kinds = [GL_INT, GL_UNSIGNED_INT];
        let set = |k: usize| {
            glUseProgram(programs[k]);
            glVertexAttribIPointer(1, 4, kinds[k], 32, 16 as *const c_void);
        };
        let formats = |seen: Vec<Seen>| seen.iter().map(|s| s["vs attribute 1 format"].clone()).collect::<Vec<_>>();
        let want = [Format::RGBA32I, Format::RGBA32UI, Format::RGBA32I].map(|f| format!("{f:?}"));
        let seen = frame(|| {
            for k in [0, 1, 0] {
                set(k);
                triangle();
            }
        });
        assert_eq!(formats(seen), want);

        glUseProgram(programs[0]);
        glDisableVertexAttribArray(1);
        let values = "vs attribute 1 values";
        let s = check("glVertexAttribI4i", &[values], |k| glVertexAttribI4i(1, 7 + k as i32, 0, 0, 1), triangle);
        assert!(s[values].starts_with("00000008 00000000"), "{}", s[values]);
    }
}

/// What GL ES 3.0 adds to a texture's and a sampler's state, changed between
/// two draws of a program: the texture's own, a sampler object's in its place,
/// and the kinds of texture ES 2.0 has not.
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_texture_s_es_3_state_is_the_draw_s_own() {
    use yakogl::gl::es3::{glBindSampler, glGenSamplers, glSamplerParameterf, glSamplerParameteri};
    use yakogl::gl::texture::{glTexImage3D, glTexParameterf};
    const VS3: &str = "#version 300 es\nin vec4 p;\nin vec4 a;\nout vec4 v;\n\
                       void main() { gl_Position = p; v = a; }\n";
    let fs = |kind: &str, look_up: &str| {
        format!(
            "#version 300 es\nprecision highp float;\nin vec4 v;\nuniform highp {kind} t;\nout vec4 c;\n\
             void main() {{ c = vec4({look_up}); }}\n"
        )
    };
    let (image, sampler, texel) = ("fs texture 0", "fs sampler 0", "fs texture 0 texel");
    let _turn = Turn::take();
    context(3);
    // SAFETY: GL ES 3.0's calls on the current context, with live pointers.
    unsafe {
        floats(1.0, 64);
        for l in 0..2 {
            glEnableVertexAttribArray(l);
            glVertexAttribPointer(l, 4, GL_FLOAT, 0, 32, (16 * l as usize) as *const c_void);
        }
        let param = |target: u32, name: u32, v: u32| glTexParameteri(target, name, v as i32);

        /* four levels, each of its own byte */
        program(VS3, &fs("sampler2D", "texture(t, v.xy)"));
        let level = |l: i32, size: i32, v: u8| {
            let texels = vec![v; (4 * size * size) as usize];
            let bytes = texels.as_ptr().cast();
            glTexImage2D(GL_TEXTURE_2D, l, GL_RGBA8 as i32, size, size, 0, GL_RGBA, GL_UNSIGNED_BYTE, bytes);
        };
        texture(8, 8, 0x10);
        for (l, size) in [(0, 8), (1, 4), (2, 2), (3, 1)] {
            level(l, size, 0x10 * (l as u8 + 1));
        }
        param(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR);
        let lod = |name: u32, v: f32| glTexParameterf(GL_TEXTURE_2D, name, v);
        let s = check("the minimum LOD", &[sampler], |k| lod(GL_TEXTURE_MIN_LOD, [0.0, 1.5][k]), triangle);
        assert!(s[sampler].contains("minimum_lod: 1.5"), "{}", s[sampler]);
        let s = check("the maximum LOD", &[sampler], |k| lod(GL_TEXTURE_MAX_LOD, [1000.0, 2.5][k]), triangle);
        assert!(s[sampler].contains("maximum_lod: 2.5"), "{}", s[sampler]);
        lod(GL_TEXTURE_MAX_LOD, 1000.0);
        let base = |k: usize| param(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, k as u32);
        let s = check("the base level", &[image, texel], base, triangle);
        assert_eq!(s[texel], "20202020");
        assert!(s[image].contains("width: 4, height: 4"), "{}", s[image]);
        base(0);
        let s = check("the last level", &[image], |k| param(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, [3, 1][k]), triangle);
        assert!(s[image].contains("levels: 2"), "{}", s[image]);
        param(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, 3);
        for name in [GL_TEXTURE_SWIZZLE_R, GL_TEXTURE_SWIZZLE_G, GL_TEXTURE_SWIZZLE_B, GL_TEXTURE_SWIZZLE_A] {
            check("a swizzle", &[image], |k| param(GL_TEXTURE_2D, name, [GL_ZERO, GL_ONE][k]), triangle);
        }

        /* a sampler object: bound or not, another one, its own state changed */
        let mut objects = [0; 2];
        glGenSamplers(2, objects.as_mut_ptr());
        for (o, wrap) in objects.into_iter().zip([GL_CLAMP_TO_EDGE, GL_MIRRORED_REPEAT]) {
            glSamplerParameteri(o, GL_TEXTURE_WRAP_S, wrap as i32);
        }
        check("a sampler object", &[sampler], |k| glBindSampler(0, [0, objects[0]][k]), triangle);
        check("another sampler object", &[sampler], |k| glBindSampler(0, objects[k]), triangle);
        glBindSampler(0, objects[1]);
        let own = |k: usize| glSamplerParameterf(objects[1], GL_TEXTURE_MIN_LOD, [0.0, 0.5][k]);
        let s = check("a sampler object's LOD", &[sampler], own, triangle);
        assert!(s[sampler].contains("minimum_lod: 0.5"), "{}", s[sampler]);
        let hidden = |k: usize| param(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, [GL_REPEAT, GL_CLAMP_TO_EDGE][k]);
        check("the texture's state under a sampler object", &[], hidden, triangle);
        glBindSampler(0, 0);

        /* the size a shader asks for */
        program(VS3, &fs("sampler2D", "vec2(textureSize(t, 0)), v.xy"));
        let t = [texture(4, 4, 0x11), texture(8, 2, 0x11)];
        let words = ["fs block 1", image, "fs words"];
        let s = check("textureSize", &words, |k| glBindTexture(GL_TEXTURE_2D, t[k]), triangle);
        assert!(s["fs words"].contains("00000008 00000002"), "{}", s["fs words"]);

        /* a depth texture's comparison */
        program(VS3, &fs("sampler2DShadow", "texture(t, v.xyz)"));
        let mut t = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        let (format, depth) = (GL_DEPTH_COMPONENT24 as i32, [0x8000_0000u32; 16]);
        let depth = depth.as_ptr().cast();
        glTexImage2D(GL_TEXTURE_2D, 0, format, 4, 4, 0, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, depth);
        for name in [GL_TEXTURE_MIN_FILTER, GL_TEXTURE_MAG_FILTER] {
            param(GL_TEXTURE_2D, name, GL_NEAREST);
        }
        let mode = |k: usize| {
            param(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_MODE, [GL_COMPARE_REF_TO_TEXTURE, GL_NONE][k]);
        };
        check("the comparison's mode", &[sampler], mode, triangle);
        mode(0);
        for other in [GL_GREATER, GL_ALWAYS, GL_EQUAL] {
            let function = |k: usize| param(GL_TEXTURE_2D, GL_TEXTURE_COMPARE_FUNC, [GL_LEQUAL, other][k]);
            check("the comparison's function", &[sampler], function, triangle);
        }

        /* layers and slices */
        for (target, kind, extent) in
            [(GL_TEXTURE_2D_ARRAY, "sampler2DArray", "array_size: 5"), (GL_TEXTURE_3D, "sampler3D", "depth: 5")]
        {
            program(VS3, &fs(kind, "texture(t, v.xyz)"));
            let t = [3, 5].map(|layers| {
                let mut t = 0;
                glGenTextures(1, &mut t);
                glBindTexture(target, t);
                let texels = vec![0x44u8; 4 * 4 * 4 * layers as usize];
                let bytes = texels.as_ptr().cast();
                glTexImage3D(target, 0, GL_RGBA8 as i32, 4, 4, layers, 0, GL_RGBA, GL_UNSIGNED_BYTE, bytes);
                param(target, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
                t
            });
            let s = check(kind, &[image], |k| glBindTexture(target, t[k]), triangle);
            assert!(s[image].contains(extent), "{}", s[image]);
            let wrap = |k: usize| param(target, GL_TEXTURE_WRAP_R, [GL_REPEAT, GL_CLAMP_TO_EDGE][k]);
            check("the third wrap mode", &[sampler], wrap, triangle);
        }
    }
}

/// A texture's storage replaced between two draws that change nothing else:
/// the second names the new image, and the first still reads its own.
#[test]
fn a_texture_s_new_storage_is_named() {
    let (image, texel) = ("fs texture 0", "fs texture 0 texel");
    let _turn = Turn::take();
    context(2);
    // SAFETY: GL ES 2.0's calls on the current context, with live pointers.
    unsafe {
        scene();
        /* the whole image: new storage in the same frame, of the same size
         * and of another one */
        let give = |w: i32, h: i32, v: u8| {
            let texels = [v; 4 * 8 * 8];
            let bytes = texels.as_ptr().cast();
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as i32, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, bytes);
        };
        let s = check("the same size", &[texel], |k| give(4, 4, [0x51, 0x52][k]), triangle);
        assert_eq!(s[texel], "52525252");
        let s = check("another size", &[image, texel], |k| give([4, 8][k], [4, 2][k], [0x53, 0x54][k]), triangle);
        assert_eq!(s[texel], "54545454");
        assert!(s[image].contains("width: 8, height: 2"), "{}", s[image]);

        /* a part of it: what was drawn is run first, and the next frame's
         * first draw has nothing of the last one's */
        give(4, 4, 0x55);
        let kicks = || mock_g31::with(|m| m.kicks.len());
        let before = kicks();
        triangle();
        assert_eq!(kicks(), before);
        let texels = [0x56u8; 4 * 2 * 2];
        let bytes = texels.as_ptr().cast();
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, 2, 2, GL_RGBA, GL_UNSIGNED_BYTE, bytes);
        assert_eq!(kicks(), before + 1, "the texels are written behind the draw that reads them");
        let s = frame(|| triangle());
        assert_eq!((s.len(), s[0][texel].as_str()), (1, "56565656"));
    }
}

/// An occlusion query that begins, ends or is another one between two draws
/// of a program: each draw names its own query's counter, or none, and the
/// rest of it is as without. A shader that discards updates the depth late
/// under a query, so its Renderer State changes with it, and back.
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_draw_has_its_own_occlusion_query() {
    use yakogl::gl::es3::{glBeginQuery, glEndQuery, glGenQueries};
    const DISCARDS: &str = "precision highp float;\nvarying vec4 v;\nuniform vec4 tint;\nuniform sampler2D t;\n\
                            void main() { if (v.x > 0.5) discard; gl_FragColor = texture2D(t, v.xy) * tint; }\n";
    let _turn = Turn::take();
    context(3);
    // SAFETY: GL ES 3.0's calls on the current context, with live pointers.
    unsafe {
        scene();
        for (fs, late) in [(FS, false), (DISCARDS, true)] {
            program(VS, fs);
            let mut q = [0; 2];
            glGenQueries(2, q.as_mut_ptr());
            /* the query of each draw, and one query over two of them */
            let of = [None, Some(0), None, Some(1), Some(1), None];
            let seen = frame(|| {
                let mut open = None;
                for k in of {
                    if open != k {
                        if open.is_some() {
                            glEndQuery(GL_ANY_SAMPLES_PASSED);
                        }
                        if let Some(k) = k {
                            glBeginQuery(GL_ANY_SAMPLES_PASSED, q[k]);
                        }
                        open = k;
                    }
                    triangle();
                }
            });
            assert_eq!(seen.len(), of.len());
            let query = |k: usize| seen[k]["fs query"].as_str();
            assert_eq!(query(0), "OcclusionMode(0) 0x0");
            assert!(query(1).starts_with("OcclusionMode(1) 0x") && query(3).starts_with("OcclusionMode(1) 0x"));
            assert_ne!(query(1), query(3), "two queries, two counters");
            assert_eq!((query(2), query(4), query(5)), (query(0), query(3), query(0)));
            let rest = |k: usize| {
                let mut s = seen[k].clone();
                s.remove("fs query");
                let state = s.remove("fs state").unwrap();
                (s, state)
            };
            for (k, of) in of.iter().enumerate().skip(1) {
                assert_eq!(rest(k).0, rest(0).0, "draw {k}");
                assert_eq!(rest(k).1 != rest(0).1, late && of.is_some(), "draw {k}: the Renderer State");
            }
            assert_eq!(rest(1).1, rest(3).1);
        }
    }
}

/// The instances of a draw and how far an array moves with them.
#[cfg(not(feature = "report-es2"))]
#[test]
fn the_instances_and_divisors_are_the_draw_s_own() {
    use std::sync::atomic::AtomicI32;
    use yakogl::gl::draw::glDrawArraysInstanced;
    use yakogl::gl::vertex::glVertexAttribDivisor;
    static INSTANCES: AtomicI32 = AtomicI32::new(1);
    unsafe fn instanced() {
        glDrawArraysInstanced(GL_TRIANGLES, 0, 3, INSTANCES.load(Relaxed));
    }
    let _turn = Turn::take();
    context(3);
    // SAFETY: as above.
    unsafe {
        scene();
        let (step, stride, values) = ("vs attribute 1 step", "vs attribute 1 stride", "vs attribute 1 values");
        let count = |of: [i32; 2]| move |k: usize| INSTANCES.store(of[k], Relaxed);
        /* 3 vertices take the place of 4, so `Instance Size` is 4 */
        let s = check("2 and 3 instances", &["instances"], count([2, 3]), instanced);
        assert_eq!((s["instances"].as_str(), s["vertices"].as_str()), ("3", "3"));
        let s = check(
            "one and 3 instances",
            &["fs instance size", "instances", "vs attribute 0 step", step, "vs instance size"],
            count([1, 3]),
            instanced,
        );
        assert_eq!((s["vs instance size"].as_str(), s["fs instance size"].as_str()), ("4", "4"));
        INSTANCES.store(3, Relaxed);
        for of in [[0, 1], [1, 2], [1, 3], [3, 5], [0, 3]] {
            let s = check(
                &format!("glVertexAttribDivisor {of:?}"),
                &[step],
                |k| glVertexAttribDivisor(1, of[k]),
                instanced,
            );
            /* a divisor times 4 that is no power of two takes two records */
            let npot = !of[1].is_power_of_two();
            assert_eq!(s[step].starts_with(&format!("{:?} ", AttributeType::_1D_NPOT_DIVISOR)), npot, "{}", s[step]);
        }
        /* a draw of one instance reads a per-instance array's first element */
        INSTANCES.store(1, Relaxed);
        let s = check("a divisor, one instance", &[stride, values], |k| glVertexAttribDivisor(1, k as u32), instanced);
        assert_eq!(s[stride], "0");
        glVertexAttribDivisor(1, 0);
    }
}

/// The range of an instanced draw with the arrays as they were: how many
/// vertices an instance takes is in every array's record, and a
/// per-instance array of an indexed draw starts before its first element by
/// the smallest index, which the GPU adds.
#[cfg(not(feature = "report-es2"))]
#[test]
fn the_range_of_an_instanced_draw_is_its_own() {
    use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
    use yakogl::gl::draw::{glDrawArraysInstanced, glDrawElementsInstanced};
    use yakogl::gl::vertex::glVertexAttribDivisor;
    static RANGE: [AtomicI32; 2] = [AtomicI32::new(0), AtomicI32::new(3)];
    unsafe fn instanced() {
        glDrawArraysInstanced(GL_TRIANGLES, RANGE[0].load(Relaxed), RANGE[1].load(Relaxed), 2);
    }
    unsafe fn indexed() {
        glDrawElementsInstanced(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, null(), 2);
    }
    let _turn = Turn::take();
    context(3);
    // SAFETY: as above.
    unsafe {
        scene();
        floats(100.0, 128);
        for (l, at) in [(0, 0usize), (1, 48)] {
            glVertexAttribPointer(l, 4, GL_FLOAT, 0, 32, at as *const c_void);
        }
        let steps = ["vs attribute 0 step", "vs attribute 1 step"];
        let values = ["vs attribute 0 values", "vs attribute 1 values"];
        let mut ib = [0; 2];
        glGenBuffers(2, ib.as_mut_ptr());
        for (b, first) in ib.into_iter().zip([0u16, 1]) {
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, b);
            let v = [first, first + 1, first + 2];
            glBufferData(GL_ELEMENT_ARRAY_BUFFER, 6, v.as_ptr().cast(), GL_STATIC_DRAW);
        }
        for divisor in [0, 1] {
            glVertexAttribDivisor(1, divisor);
            /* the GL core moves the per-vertex arrays by the first vertex */
            check(
                &format!("the first vertex, divisor {divisor}"),
                if divisor == 0 { &values } else { &values[..1] },
                |k| RANGE[0].store(k as i32, Relaxed),
                instanced,
            );
            RANGE[0].store(0, Relaxed);
            /* the smallest index is the draw's start, which the GPU adds to
             * the number of an instance too: that array starts one element
             * before its own, 16 bytes into the buffer, its fifth float */
            let s = check(
                &format!("the smallest index, divisor {divisor}"),
                &["indices", "primitive", values[1]][..2 + divisor as usize],
                |k| glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ib[k]),
                indexed,
            );
            let first = if divisor == 0 { 112.0 } else { 104.0 };
            assert!(s[values[1]].starts_with(&hex(first)), "{}", s[values[1]]);
            /* 3 vertices take the place of 4, 9 that of 12 */
            let s = check(
                &format!("the vertex count, divisor {divisor}"),
                &[
                    "fs instance size",
                    "primitive",
                    "vertices",
                    steps[0],
                    values[0],
                    steps[1],
                    values[1],
                    "vs instance size",
                ],
                |k| RANGE[1].store([3, 9][k], Relaxed),
                instanced,
            );
            assert_eq!(s["vs instance size"], "12");
            RANGE[1].store(3, Relaxed);
        }
        glVertexAttribDivisor(1, 0);
    }
}

/// Frames into a linear target, an sRGB one and the linear one again with
/// one blend state and one clear colour: the blend descriptor and the render
/// target are the target's own, fixed-function and blend-shader blends, and
/// the rest of the draw is the same.
#[cfg(not(feature = "report-es2"))]
#[test]
fn an_srgb_target_has_its_own_blend_and_clear() {
    let _turn = Turn::take();
    context(3);
    // SAFETY: as above.
    unsafe {
        scene();
        let mut rb = [0; 2];
        glGenRenderbuffers(2, rb.as_mut_ptr());
        for (r, format) in rb.into_iter().zip([GL_RGBA8, GL_SRGB8_ALPHA8]) {
            glBindRenderbuffer(GL_RENDERBUFFER, r);
            glRenderbufferStorage(GL_RENDERBUFFER, format, 64, 64);
        }
        glClearColor(0.5, 0.25, 0.75, 0.5);
        glEnable(GL_BLEND);
        glBlendColor(0.25, 0.5, 0.75, 1.0);
        for (name, from, to) in
            [("fixed function", GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA), ("a blend shader", GL_CONSTANT_COLOR, GL_ZERO)]
        {
            glBlendFunc(from, to);
            let seen = [0, 1, 0].map(|k: usize| {
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb[k]);
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
                let mut s = frame(|| triangle()).remove(0);
                s.insert("target".into(), render_target());
                s
            });
            let differ: Vec<_> = seen[0].keys().filter(|k| seen[0].get(*k) != seen[1].get(*k)).collect();
            assert_eq!(differ, ["fs blend", "target"], "{name}");
            assert_eq!(seen[0], seen[2], "{name}: the linear target again");
            /* linear 0.5, 0.25, 0.75 stored as they are, and encoded */
            assert!(seen[0]["target"].ends_with("false 80bf4080"), "{}", seen[0]["target"]);
            assert!(seen[1]["target"].ends_with("true 80e189bc"), "{}", seen[1]["target"]);
        }
    }
}

/// Several targets of different formats: a change of the colour mask or of
/// the blend between two draws reaches the descriptor of each target it
/// concerns, and an integer target is masked but never blended. The formats
/// are a blendable one, one more, one held raw in the tile buffer (its blend
/// is always a blend shader's) and an integer one.
#[cfg(not(feature = "report-es2"))]
#[test]
fn each_target_has_its_own_blend() {
    use yakogl::gl::framebuffer::glDrawBuffers;
    const FS4: &str = "#version 300 es\nprecision highp float;\nin vec4 v;\nuniform vec4 tint;\n\
                       uniform sampler2D t;\nlayout(location = 0) out vec4 o0;\nlayout(location = 1) out vec4 o1;\n\
                       layout(location = 2) out vec4 o2;\nlayout(location = 3) out highp uvec4 o3;\n\
                       void main() { o0 = texture(t, v.xy) * tint; o1 = tint; o2 = v; o3 = uvec4(v); }\n";
    let _turn = Turn::take();
    context(3);
    TARGETS.store(4, Relaxed);
    // SAFETY: as above.
    unsafe {
        scene();
        let vs = VS.replace("attribute", "in").replace("varying", "out");
        let p = program(&format!("#version 300 es\n{vs}"), FS4);
        glUniform1fv(at(p, "scale[0]"), 2, [3.0f32, 5.0].as_ptr());
        glUniform4f(at(p, "tint"), 0.125, 0.375, 0.625, 0.875);
        let (mut rb, points) = ([0; 4], [0, 1, 2, 3].map(|i| GL_COLOR_ATTACHMENT0 + i));
        glGenRenderbuffers(4, rb.as_mut_ptr());
        for ((r, a), format) in rb.into_iter().zip(points).zip([GL_RGBA8, GL_RGB10_A2, GL_RGBA16F, GL_RGBA8UI]) {
            glBindRenderbuffer(GL_RENDERBUFFER, r);
            glRenderbufferStorage(GL_RENDERBUFFER, format, 64, 64);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, a, GL_RENDERBUFFER, r);
        }
        glDrawBuffers(4, points.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        let all = ["fs blend", "fs blend 1", "fs blend 2", "fs blend 3", "fs state"];
        /* the state too: a draw that leaves a channel out kills no pixel below it */
        check("glColorMask", &all, |k| glColorMask(1, k as u8 ^ 1, 1, 1), triangle);
        glColorMask(1, 1, 1, 1);
        glEnable(GL_BLEND);
        let factors = [GL_ONE, GL_ONE_MINUS_SRC_ALPHA];
        check("glBlendFunc", &all[..3], |k| glBlendFunc(GL_SRC_ALPHA, factors[k]), triangle);
    }
}

/// Two draws that differ in the second target alone. The blend function
/// changes nothing for an integer target, nor the colour mask for a GL_NONE
/// draw buffer; the draw's descriptors are its own all the same
/// (jm::repeat keeps those of the draw before for one with every target's
/// state).
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_change_of_the_second_target_alone_is_the_draw_s_own() {
    use yakogl::gl::framebuffer::glDrawBuffers;
    const FS2: &str = "#version 300 es\nprecision highp float;\nin vec4 v;\nuniform vec4 tint;\n\
                       uniform sampler2D t;\nlayout(location = 0) out highp uvec4 o0;\n\
                       layout(location = 1) out vec4 o1;\n\
                       void main() { o0 = uvec4(v); o1 = texture(t, v.xy) * tint; }\n";
    let _turn = Turn::take();
    context(3);
    TARGETS.store(2, Relaxed);
    // SAFETY: as above.
    unsafe {
        scene();
        let vs = VS.replace("attribute", "in").replace("varying", "out");
        let p = program(&format!("#version 300 es\n{vs}"), FS2);
        glUniform1fv(at(p, "scale[0]"), 2, [3.0f32, 5.0].as_ptr());
        glUniform4f(at(p, "tint"), 0.125, 0.375, 0.625, 0.875);
        let (mut rb, points) = ([0; 2], [0, 1].map(|i| GL_COLOR_ATTACHMENT0 + i));
        glGenRenderbuffers(2, rb.as_mut_ptr());
        for ((r, a), format) in rb.into_iter().zip(points).zip([GL_RGBA8UI, GL_RGBA8]) {
            glBindRenderbuffer(GL_RENDERBUFFER, r);
            glRenderbufferStorage(GL_RENDERBUFFER, format, 64, 64);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, a, GL_RENDERBUFFER, r);
        }
        glDrawBuffers(2, points.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glEnable(GL_BLEND);
        let factors = [GL_ONE, GL_ONE_MINUS_SRC_ALPHA];
        check("glBlendFunc", &["fs blend 1"], |k| glBlendFunc(GL_SRC_ALPHA, factors[k]), triangle);
        glDisable(GL_BLEND);
        glDrawBuffers(2, [GL_NONE, points[1]].as_ptr());
        /* the state too: a draw that leaves a channel out kills no pixel below it */
        check("glColorMask", &["fs blend 1", "fs state"], |k| glColorMask(1, k as u8 ^ 1, 1, 1), triangle);
    }
}

/// Frames into an RGBA8 target, one of another format and the RGBA8 one
/// again with one blend state: the blend and the target are the format's.
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_target_s_format_has_its_own_blend() {
    let _turn = Turn::take();
    context(3);
    // SAFETY: as above.
    unsafe {
        scene();
        glEnable(GL_BLEND);
        glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
        for format in [GL_RGB10_A2, GL_R16F, GL_RG16F, GL_RGBA16F] {
            let mut rb = [0; 2];
            glGenRenderbuffers(2, rb.as_mut_ptr());
            for (r, format) in rb.into_iter().zip([GL_RGBA8, format]) {
                glBindRenderbuffer(GL_RENDERBUFFER, r);
                glRenderbufferStorage(GL_RENDERBUFFER, format, 64, 64);
            }
            let seen = [0, 1, 0].map(|k: usize| {
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb[k]);
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
                let mut s = frame(|| triangle()).remove(0);
                s.insert("target".into(), render_target());
                s
            });
            let differ: Vec<_> = seen[0].keys().filter(|k| seen[0].get(*k) != seen[1].get(*k)).collect();
            assert_eq!(differ, ["fs blend", "target"], "{format:#x}");
            assert_eq!(seen[0], seen[2], "{format:#x}: the RGBA8 target again");
        }
    }
}

/// The last frame's colour target: its formats, its sRGB bit and its clear
/// colour's word.
#[cfg(not(feature = "report-es2"))]
fn render_target() -> String {
    use yakogl::mali::genxml::v7::{FragmentJob, FragmentJobPayload, RgbRenderTarget};
    mock_g31::with(|m| {
        let mut mem = Memory::new();
        for (gpu, bytes, _) in &m.bufs {
            mem.add(*gpu, bytes.to_vec());
        }
        let r = Reader(mem);
        let job = m.kicks.last().unwrap().fragment;
        let f = FragmentJobPayload::unpack(r.array(job + FragmentJob::PAYLOAD_OFFSET as u64)).unwrap();
        /* the parameters and the padding, then the depth/stencil's extension
         * (tag bit 1), then the target */
        let at = (f.framebuffer & !63) + 128 + if f.framebuffer & 2 != 0 { 64 } else { 0 };
        let t = RgbRenderTarget::unpack(r.array(at)).unwrap();
        format!("{:?} {:?} {} {:08x}", t.internal_format, t.writeback_format, t.srgb, t.clear.color_0)
    })
}

/// Many draws of one program, each with its own viewport and uniform: a
/// frame holds as many as its descriptors have room for, however large their
/// varyings are, and the first draw of the frame after it names nothing of
/// the frame before.
#[test]
fn a_frame_of_many_draws_ends_with_its_descriptors() {
    let _turn = Turn::take();
    context(2);
    const VERTICES: i32 = 66;
    // SAFETY: GL ES 2.0's calls on the current context, with live pointers.
    unsafe {
        let p = scene();
        let off = at(p, "off");
        floats(100.0, 8 * VERTICES as usize);
        for l in 0..2 {
            glVertexAttribPointer(l, 4, GL_FLOAT, 0, 32, (16 * l as usize) as *const c_void);
        }
        let draw = |k: usize| {
            glViewport(k as i32 % 16, 0, 16, 16);
            glUniform4f(off, k as f32, 0.0, 0.0, 1.0);
            glDrawArrays(GL_TRIANGLES, 0, VERTICES);
        };
        /* 2 MiB of varyings in one frame (`frame` asserts that it is one) */
        const DRAWS: usize = 900;
        let seen = frame(|| (0..DRAWS).for_each(draw));
        assert_eq!(seen.len(), DRAWS);
        let same = |s: &Seen, k: usize, first: &Seen| {
            assert!(s["vs words"].contains(&hex(k as f32)), "draw {k}: {}", s["vs words"]);
            assert!(s["fs viewport"].contains(&format!("scissor_minimum_x: {},", k % 16)), "{}", s["fs viewport"]);
            for (part, v) in s.iter().filter(|(p, _)| !p.starts_with("vs words") && !p.starts_with("vs block")) {
                assert!(part == "fs viewport" || first[part] == *v, "draw {k}: {part}");
            }
        };
        for (k, s) in seen.iter().enumerate() {
            same(s, k, &seen[0]);
        }

        /* more than the descriptors have room for: the last frame's draws */
        const MORE: usize = 4000;
        let before = mock_g31::with(|m| m.kicks.len());
        (0..MORE).for_each(draw);
        glFlush();
        assert_eq!(glGetError(), GL_NO_ERROR);
        assert_eq!(yakogl::backend::yakogl_draws_refused(), 0);
        let last = mock_g31::with(|m| {
            assert!(m.kicks.len() > before + 1, "more than one frame");
            let mut mem = Memory::new();
            for (gpu, bytes, _) in &m.bufs {
                mem.add(*gpu, bytes.to_vec());
            }
            Reader(mem).draws(m.kicks[m.kicks.len() - 1].vertex_tiler)
        });
        /* the frame that goes on from an image loads it with a job of its own */
        let own: Vec<&Seen> = last.iter().filter(|s| s.get("vertices") == seen[0].get("vertices")).collect();
        assert!(!own.is_empty() && own.len() < MORE);
        for (i, s) in own.iter().enumerate() {
            same(s, MORE - own.len() + i, &seen[0]);
        }
    }
}

/// A draw whose descriptors and uniforms are more than the back end composes
/// at once (`STAGE_BYTES`, src/mali/backend.rs): both stages' uniform arrays
/// indexed by an input, so that they stay in uniform buffers, and a texture
/// a unit. The fragment stage's array grows by 64 bytes from one program to
/// the next, so that the room ends at one block of the draw after another.
/// Other values change the uniform blocks and no other byte; a descriptor's
/// unused bits, which the reader refuses when set, are zero.
#[test]
fn a_draw_larger_than_the_stage_is_whole() {
    const UNITS: usize = 8;
    let _turn = Turn::take();
    context(2);
    // SAFETY: as above.
    unsafe {
        scene();
        for i in 0..UNITS as u32 {
            glActiveTexture(GL_TEXTURE0 + i);
            texture(4, 4, 0x11 * (i as u8 + 1));
        }
        for vec4s in (4..200).step_by(4) {
            let vs = "attribute vec4 p;\nattribute vec4 a;\nuniform vec4 far[380];\nvarying vec4 v;\n\
                      void main() { gl_Position = p + far[int(a.x)]; v = a; }\n";
            let fs = format!(
                "precision highp float;\nvarying vec4 v;\nuniform vec4 near[{vec4s}];\nuniform sampler2D t[{UNITS}];\n\
                 void main() {{ gl_FragColor = near[int(v.x)]{}; }}\n",
                (0..UNITS).map(|i| format!(" + texture2D(t[{i}], v.xy)")).collect::<String>()
            );
            let p = program(vs, &fs);
            for i in 0..UNITS {
                glUniform1i(at(p, &format!("t[{i}]")), i as i32);
            }
            let places = [(at(p, "far[0]"), 380), (at(p, "near[0]"), vec4s)];
            let s = check(
                &format!("a fragment array of {vec4s}"),
                &["fs block 0", "vs block 0"],
                |k| {
                    for (l, n) in places {
                        let v: Vec<f32> = (0..4 * n).map(|i| [-1.5, -2.5][k] - i as f32).collect();
                        glUniform4fv(l, n, v.as_ptr());
                    }
                },
                triangle,
            );
            for (block, n) in [("vs block 0", 380), ("fs block 0", vec4s)] {
                let want: Vec<String> = (0..4 * n).map(|i| hex(-2.5 - i as f32)).collect();
                assert!(s[block].starts_with(&want.join(" ")), "{block} of {vec4s}");
            }
            glDeleteProgram(p);
        }
    }
}

/// What the GL core handed the back end for a draw: whether attribute 1 is a
/// converted copy, whether the indices are, and both GPU addresses.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Handed {
    converted: bool,
    indices_copied: bool,
    array: u64,
    indices: u64,
}

static HANDED: Mutex<Vec<Handed>> = Mutex::new(Vec::new());
/// The arrays the draws had converted, of every attribute.
static CONVERTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// The installed back end's own `draw`.
static DRAW: Mutex<Option<unsafe extern "C" fn(*const yakogl::backend::GlesDraw) -> i32>> = Mutex::new(None);

unsafe extern "C" fn handed(d: *const yakogl::backend::GlesDraw) -> i32 {
    let draw = &*d;
    let all = &draw.attribs[..usize::from(draw.num_attribs)];
    CONVERTED.fetch_add(all.iter().filter(|a| !a.cpu.is_null()).count(), std::sync::atomic::Ordering::Relaxed);
    let a = all.iter().find(|a| a.vi_reg == 1).expect("attribute 1");
    HANDED.lock().unwrap().push(Handed {
        converted: !a.cpu.is_null(),
        indices_copied: !draw.index_cpu.is_null(),
        array: a.buffer_gpu,
        indices: draw.index_buf_gpu,
    });
    let own = DRAW.lock().unwrap().expect("the back end's draw");
    own(d)
}

/// The back end's table with [`handed`] before its `draw`, while this lives.
struct Watch(*const yakogl::backend::YakoglBackend);

impl Watch {
    fn start() -> Watch {
        // SAFETY: the library is single-threaded here (`Turn`); the table is a
        // leaked copy of the installed one.
        unsafe {
            let own = yakogl::backend::g_backend;
            let mut table = own.read();
            *DRAW.lock().unwrap() = table.draw;
            table.draw = Some(handed);
            yakogl::backend::g_backend = Box::leak(Box::new(table));
            Watch(own)
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: as in `start`; the table that was installed.
        unsafe { yakogl::backend::g_backend = self.0 };
    }
}

/// The GPU address of buffer object `b`.
fn address(b: u32) -> u64 {
    let group = yakogl::gl::context::current().expect("a context").group;
    yakogl::gl::buffer_table::live(group, b).expect("a buffer").mem.gpu
}

/// A `glVertexAttribPointer` or `glVertexAttribIPointer` array of attribute 1
/// from the 64 floats `array` names, drawn twice with the indices of
/// `elements`: what the GL core handed over and what the GPU gets.
unsafe fn with_array(set: impl Fn()) -> (Vec<Seen>, Vec<Handed>) {
    HANDED.lock().unwrap().clear();
    /* a repeated draw is not handed over */
    yakogl::gl::draw::draw_repeats(false);
    let seen = frame(|| {
        set();
        for _ in 0..2 {
            glDrawElements(GL_TRIANGLES, 3, GL_UNSIGNED_SHORT, null());
        }
    });
    yakogl::gl::draw::draw_repeats(true);
    (seen, std::mem::take(&mut *HANDED.lock().unwrap()))
}

/// Three indices, bound.
unsafe fn elements() -> u32 {
    let mut b = 0;
    glGenBuffers(1, &mut b);
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, b);
    glBufferData(GL_ELEMENT_ARRAY_BUFFER, 6, [2u16, 0, 1].as_ptr().cast(), GL_STATIC_DRAW);
    b
}

/// The draws of [`with_array`] read the array and the indices where they
/// lie, as `n` components of `format` (a one-component one), `stride` bytes
/// apart, the order RGB1 below four.
fn in_place(what: &str, (seen, handed): (Vec<Seen>, Vec<Handed>), from: [u32; 2], format: u32, n: i32, stride: i32) {
    let want = Handed { converted: false, indices_copied: false, array: address(from[0]), indices: address(from[1]) };
    assert_eq!(handed, [want; 2], "{what}");
    for s in seen {
        assert_eq!(s["vs attribute 1 format"], format!("{:?}", Format(format)), "{what}");
        /* the component order RGB1 is 16, RGBA 0 */
        assert_eq!(s["vs attribute 1 order"], ["16", "0"][usize::from(n == 4)], "{what}");
        assert_eq!(s["vs attribute 1 stride"], stride.to_string(), "{what}");
    }
}

/// The draws of [`with_array`] read a converted copy of `format`, whose
/// components from the array's `n` on are `fill`'s.
fn converted(what: &str, (seen, handed): (Vec<Seen>, Vec<Handed>), format: Format, n: i32, fill: [String; 4]) {
    assert!(handed.len() == 2 && handed.iter().all(|h| h.converted), "{what}: {handed:?}");
    for s in seen {
        assert_eq!(s["vs attribute 1 format"], format!("{format:?}"), "{what}");
        for row in s["vs attribute 1 values"].split(' ').collect::<Vec<_>>().chunks(4) {
            assert_eq!(row[n as usize..], fill[n as usize..], "{what}");
        }
    }
}

/// An array of one to four components under a `vec4` is read where it lies,
/// at every such draw, and so are the indices: the record has the array's own
/// format in the component order RGB1, whose missing components are GL's
/// (0, 0, 1). The formats are those of Mesa's records (26.2.1 run as a G31
/// for each type and count, pan_format.c:356-548; pan_format.h:305-306 for
/// R001 and RG01 on arch 7). An array whose components do not lie at
/// multiples of their size is converted, as Mesa's u_vbuf does it.
#[test]
fn an_array_is_fetched_where_it_lies_in_its_own_format() {
    let _turn = Turn::take();
    context(2);
    // SAFETY: as above.
    unsafe {
        scene();
        let from = [floats(1.0, 64), elements()];
        let _watch = Watch::start();
        for (kind, normalized, size, step, one) in [
            (GL_FLOAT, 0, 4, 8, Format::R32F),
            (GL_FIXED, 0, 4, 1, Format::R32_FIXED),
            (GL_BYTE, 0, 1, 8, Format::R8I),
            (GL_BYTE, 1, 1, 8, Format::R8_SNORM),
            (GL_UNSIGNED_BYTE, 0, 1, 8, Format::R8UI),
            (GL_UNSIGNED_BYTE, 1, 1, 8, Format::R8_UNORM),
            (GL_SHORT, 0, 2, 8, Format::R16I),
            (GL_SHORT, 1, 2, 8, Format::R16_SNORM),
            (GL_UNSIGNED_SHORT, 0, 2, 8, Format::R16UI),
            (GL_UNSIGNED_SHORT, 1, 2, 8, Format::R16_UNORM),
        ] {
            for n in 1..=4 {
                let what = format!("{n} of type {kind:#x}, normalized {normalized}");
                let draws = |stride: i32, offset: usize| {
                    with_array(|| glVertexAttribPointer(1, n, kind, normalized, stride, offset as *const c_void))
                };
                let format = one.0 + step * (n as u32 - 1);
                in_place(&what, draws(0, 4), from, format, n, n * size);
                let stride = n * size + 3 * size;
                in_place(&what, draws(stride, 5 * size as usize), from, format, n, stride);
                if size > 1 {
                    let fill = [0.0, 0.0, 0.0, 1.0].map(hex);
                    converted(&what, draws(20, 1), Format::RGBA32F, n, fill.clone());
                    converted(&what, draws(21, 0), Format::RGBA32F, n, fill);
                }
            }
        }
    }
}

/// ES 3.0's arrays: half floats and 8 and 16-bit integers under an integer
/// input are read where they lie. The packed types and the 32-bit integers
/// under a float input are converted, and so is an integer array narrower
/// than its input, `w` the integer 1.
#[cfg(not(feature = "report-es2"))]
#[test]
fn es_3_arrays_are_fetched_where_they_lie() {
    use yakogl::gl::vertex::glVertexAttribIPointer;
    let _turn = Turn::take();
    context(3);
    // SAFETY: as above.
    unsafe {
        scene();
        let from = [floats(1.0, 64), elements()];
        let _watch = Watch::start();
        let floats = |n: i32, kind: u32, normalized: u8| {
            with_array(|| glVertexAttribPointer(1, n, kind, normalized, 12, 4 as *const c_void))
        };
        let fill = [0.0, 0.0, 0.0, 1.0].map(hex);
        for n in 1..=4 {
            in_place("half floats", floats(n, GL_HALF_FLOAT, 0), from, Format::R16F.0 + 8 * (n as u32 - 1), n, 12);
            for (kind, normalized) in [(GL_INT, 0), (GL_INT, 1), (GL_UNSIGNED_INT, 0), (GL_UNSIGNED_INT, 1)] {
                converted("32-bit integers", floats(n, kind, normalized), Format::RGBA32F, n, fill.clone());
            }
        }
        for kind in [GL_INT_2_10_10_10_REV, GL_UNSIGNED_INT_2_10_10_10_REV] {
            converted("a packed type", floats(4, kind, 0), Format::RGBA32F, 4, fill.clone());
        }
        let fs = "#version 300 es\nprecision highp float;\nin vec4 v;\nout vec4 c;\nvoid main() { c = v; }\n";
        for (t, wide, kinds) in [
            ("i", Format::RGBA32I, [(GL_BYTE, Format::R8I), (GL_SHORT, Format::R16I), (GL_INT, Format::R32I)]),
            (
                "u",
                Format::RGBA32UI,
                [
                    (GL_UNSIGNED_BYTE, Format::R8UI),
                    (GL_UNSIGNED_SHORT, Format::R16UI),
                    (GL_UNSIGNED_INT, Format::R32UI),
                ],
            ),
        ] {
            program(
                &format!(
                    "#version 300 es\nin vec4 p;\nin {t}vec4 a;\nout vec4 v;\nvoid main() {{ gl_Position = p; v = vec4(a); }}\n"
                ),
                fs,
            );
            for (kind, one) in kinds {
                let ints = |n: i32| with_array(|| glVertexAttribIPointer(1, n, kind, 16, 4 as *const c_void));
                in_place("integers", ints(4), from, one.0 + 24, 4, 16);
                for n in 1..=3 {
                    let fill = ["00000000", "00000000", "00000000", "00000001"].map(String::from);
                    converted("narrow integers", ints(n), wide, n, fill);
                }
            }
        }
    }
}

/// A coloured rectangle as Qt Quick draws it, two floats and four ubytes a
/// corner in one buffer, both under a `vec4`, one draw a rectangle: no draw
/// has an array converted or an index read.
#[test]
fn an_interleaved_position_and_colour_cost_no_conversion() {
    let _turn = Turn::take();
    context(2);
    // SAFETY: as above.
    unsafe {
        scene();
        let from = [floats(1.0, 64), elements()];
        let _watch = Watch::start();
        CONVERTED.store(0, std::sync::atomic::Ordering::Relaxed);
        for k in 0..4 {
            let at = 12 * k;
            let drawn = with_array(|| {
                glVertexAttribPointer(0, 2, GL_FLOAT, 0, 12, at as *const c_void);
                glVertexAttribPointer(1, 4, GL_UNSIGNED_BYTE, 1, 12, (at + 8) as *const c_void);
            });
            for s in &drawn.0 {
                assert_eq!(s["vs attribute 0 format"], format!("{:?}", Format::RG32F));
            }
            assert_eq!(CONVERTED.swap(0, std::sync::atomic::Ordering::Relaxed), 0, "no array of any attribute");
            in_place("a rectangle", drawn, from, Format::RGBA8_UNORM.0, 4, 12);
        }
    }
}
