// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! One decoder for two frames: a job-manager (arch 7) frame read from GPU
//! memory as `path: value` lines, every field of every descriptor the job
//! chains reach, unpacked by the generated `genxml::v7` unpackers. It reads
//! Mesa's frame (the memory pandecode dumped on the `--gpu g31` drm-shim,
//! [`Memory::from_pandecode`], or the committed excerpt of it,
//! [`Excerpt`]) and the library's arch-7 builder's (src/mali/jm/, its
//! arenas) the same way, so tests/jm_ref.rs can compare them field by field
//! (README.md, "jm against Mesa").
//!
//! What the lines hold:
//!
//! - a descriptor's fields, by the names of the generated structs, each
//!   path the chain's and job's place, the pointer that was followed and the
//!   field (`c0/j1/fragment_draw/state/rsd/properties/depth_source`);
//! - an address as `@<path>`, the path of the first field that held the
//!   same address in the walk (`@c0/j1/vertex_draw/thread_storage`), or `0`:
//!   two frames whose buffers sit at other places print the same, and a
//!   field that names the same block as another names it on both sides
//!   alike or the line differs;
//! - small data blocks as words: a uniform buffer's and the push uniforms'
//!   32-bit words, an index buffer's indices, the first 16 bytes of the
//!   sample position table.
//!
//! What it follows (Mesa 26.2.1, v7.xml and the readers of
//! src/panfrost/genxml/decode_jm.c and decode.c): the chain by each
//! header's `Next`; an Indexed Vertex job's two Draw descriptors, a
//! vertex (compute) job's and a tiler job's one; a Draw's Renderer State
//! (and, for a fragment Draw, the Blend descriptor of each render target
//! after it), attributes and their buffers, varyings and theirs, uniform
//! buffers and their contents, push uniforms, samplers, textures and their
//! surfaces, viewport and local storage; a tiling job's tiler context and
//! heap and its indices; a fragment job's framebuffer descriptor, its ZS/CRC
//! extension and render targets, and the pre- and post-frame Draw
//! descriptors it names. Every read is remembered ([`Memory::touched`]),
//! which is what an excerpt keeps.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

use yakogl_mali_genxml::pack::PackError;
use yakogl_mali_genxml::v7::{
    Attribute, AttributeBuffer, AttributeType, Blend, BlendMode, ComputeJob, ComputeJobParameters, Draw, FragmentJob,
    FragmentJobPayload, FramebufferParameters, IndexType, IndexedVertexJob, Invocation, JobHeader, JobType,
    LocalStorage, MessageType, PointSizeArrayFormat, PrePostFrameShaderMode, Primitive, PrimitiveSize, RendererState,
    RgbRenderTarget, SFormat, Sampler, SurfaceWithStride, Texture, TextureDimension, TilerContext, TilerHeap, TilerJob,
    TilerPointer, UniformBuffer, Viewport, ZsCrcExtension,
};

/// GPU memory: regions at their addresses, and the byte ranges read.
#[derive(Debug, Default)]
pub struct Memory {
    regions: Vec<(u64, Vec<u8>)>,
    /// Bytes whose value is not defined: an excerpt's `..`, bytes Mesa
    /// left as they were (they differed between runs, [`Excerpt::rows`]).
    undefined: BTreeSet<u64>,
    touched: RefCell<BTreeSet<(u64, usize)>>,
}

impl Memory {
    pub fn new() -> Memory {
        Memory::default()
    }

    /// Adds `bytes` at `gpu`.
    pub fn add(&mut self, gpu: u64, bytes: Vec<u8>) {
        self.regions.push((gpu, bytes));
    }

    /// `len` bytes at `gpu`, inside one region, remembered as read.
    pub fn read(&self, gpu: u64, len: usize) -> Option<&[u8]> {
        for (base, b) in &self.regions {
            if gpu >= *base && gpu + len as u64 <= base + b.len() as u64 {
                self.touched.borrow_mut().insert((gpu, len));
                let off = (gpu - base) as usize;
                return Some(&b[off..off + len]);
            }
        }
        None
    }

    /// `N` bytes at `gpu`; `None` when missing or when one of them is
    /// not defined (the caller prints the raw words, [`Walk::raw`]).
    fn array<const N: usize>(&self, gpu: u64) -> Option<[u8; N]> {
        let b = self.read(gpu, N)?;
        if self.undefined.range(gpu..gpu + N as u64).next().is_some() {
            return None;
        }
        Some(b.try_into().expect("N bytes"))
    }

    /// Whether any of `len` bytes at `gpu` is not defined.
    pub fn is_undefined(&self, gpu: u64, len: usize) -> bool {
        self.undefined.range(gpu..gpu + len as u64).next().is_some()
    }

    /// The byte ranges read so far, (address, length).
    pub fn touched(&self) -> Vec<(u64, usize)> {
        self.touched.borrow().iter().copied().collect()
    }

    /// The memory pandecode printed after each submitted chain
    /// (`PAN_MESA_DEBUG=trace,dump`): one [`Memory`] and chain head per
    /// `pandecode_jc`, in the order of the trace. A chain's head is the
    /// first `Job Header (<va>):` after the previous dump; its memory is the
    /// `Buffer: memory_<va> gpu <va>` hexdumps that follow its decode
    /// (pandecode's `pandecode_dump_mappings`: 16-byte rows, a `*` row
    /// repeating the row before it up to the next row printed, the last row
    /// the buffer's last).
    pub fn from_pandecode(trace: &str) -> Result<Vec<(u64, Memory)>, String> {
        let mut chains: Vec<(u64, Memory)> = Vec::new();
        let mut in_dump = false;
        let mut cur: Option<(u64, Vec<u8>, bool)> = None;
        let flush = |cur: &mut Option<(u64, Vec<u8>, bool)>, chains: &mut Vec<(u64, Memory)>| {
            if let Some((base, bytes, _)) = cur.take() {
                if let Some(last) = chains.last_mut() {
                    last.1.add(base, bytes);
                }
            }
        };
        for line in trace.lines() {
            if let Some(rest) = line.strip_prefix("Job Header (") {
                if in_dump || chains.is_empty() {
                    flush(&mut cur, &mut chains);
                    let va = rest.trim_end_matches("):");
                    let va = u64::from_str_radix(va, 16).map_err(|e| format!("job header {va}: {e}"))?;
                    chains.push((va, Memory::new()));
                    in_dump = false;
                }
                continue;
            }
            if let Some(rest) = line.strip_prefix("Buffer: memory_") {
                flush(&mut cur, &mut chains);
                let va = rest.split_whitespace().last().ok_or("a buffer line without its address")?;
                let va = u64::from_str_radix(va, 16).map_err(|e| format!("buffer {va}: {e}"))?;
                cur = Some((va, Vec::new(), false));
                in_dump = true;
                continue;
            }
            let Some((_, bytes, repeat)) = cur.as_mut() else { continue };
            let t = line.trim_end();
            if t == "*" {
                *repeat = true;
                continue;
            }
            let mut parts = t.split_whitespace();
            let Some(off) = parts.next() else { continue };
            let Ok(off) = usize::from_str_radix(off, 16) else { continue };
            if off % 16 != 0 || off < bytes.len() && !*repeat {
                continue;
            }
            let row: Vec<u8> = parts.filter_map(|h| u8::from_str_radix(h, 16).ok()).collect();
            if row.len() != 16 {
                continue;
            }
            if *repeat {
                let prev: Vec<u8> = bytes[bytes.len().saturating_sub(16)..].to_vec();
                while bytes.len() < off {
                    bytes.extend_from_slice(&prev);
                }
                *repeat = false;
            }
            if bytes.len() == off {
                bytes.extend_from_slice(&row);
            }
        }
        flush(&mut cur, &mut chains);
        if chains.is_empty() {
            return Err("no job chain in the trace".into());
        }
        Ok(chains)
    }
}

/// The committed form of a frame's memory: for each chain its head and the
/// 16-byte rows of its memory the walk read (tests/jm_ref/*.mem).
///
/// ```text
/// # comment
/// chain <index> <head, hex>
/// row <chain index> <address, hex> <32 hex digits>
/// ```
pub struct Excerpt;

impl Excerpt {
    /// The rows of `mem` that cover `touched`, for chain `chain`; an
    /// aligned 32-bit word in which another run's memory of the same chain
    /// (`others`) has another byte, or none, is not defined: `..` for all
    /// four. The word, not the byte: what was on the stack may be half of a
    /// pointer, whose upper bytes differ between runs only now and then
    /// (0x55 or 0x56), so three runs that agree on them do not make them
    /// Mesa's. Mesa leaves
    /// some bytes as they were, for instance the components of a sysval
    /// slot it does not write (its slots are built on the stack,
    /// `alloca`, Mesa 26.2.1 pan_cmdstream.c:1517-1519).
    pub fn rows(chain: usize, mem: &Memory, others: &[&Memory], touched: &[(u64, usize)]) -> Vec<String> {
        let mut rows = BTreeSet::new();
        for &(gpu, len) in touched {
            let mut r = gpu & !15;
            while r < gpu + len as u64 {
                rows.insert(r);
                r += 16;
            }
        }
        rows.into_iter()
            .filter_map(|r| {
                let b = mem.read(r, 16)?;
                let hex: String = (0..16)
                    .step_by(4)
                    .map(|k| {
                        let (at, word) = (r + k as u64, &b[k..k + 4]);
                        let same = others.iter().all(|o| o.read(at, 4) == Some(word));
                        if same && !mem.is_undefined(at, 4) {
                            word.iter().map(|x| format!("{x:02x}")).collect()
                        } else {
                            "..".repeat(4)
                        }
                    })
                    .collect();
                Some(format!("row {chain} {r:x} {hex}"))
            })
            .collect()
    }

    /// The chains of an excerpt: each head and its memory.
    pub fn parse(text: &str) -> Result<Vec<(u64, Memory)>, String> {
        let mut heads: BTreeMap<usize, u64> = BTreeMap::new();
        let mut rows: BTreeMap<usize, BTreeMap<u64, Vec<u8>>> = BTreeMap::new();
        let mut undefined: BTreeMap<usize, BTreeSet<u64>> = BTreeMap::new();
        for (n, line) in text.lines().enumerate() {
            let w: Vec<&str> = line.split_whitespace().collect();
            let bad = || format!("excerpt line {}: {line:?}", n + 1);
            match w.as_slice() {
                [] => {}
                [c, ..] if c.starts_with('#') => {}
                ["chain", i, head] => {
                    heads.insert(i.parse().map_err(|_| bad())?, u64::from_str_radix(head, 16).map_err(|_| bad())?);
                }
                ["row", i, va, hex] if hex.len() == 32 => {
                    let va = u64::from_str_radix(va, 16).map_err(|_| bad())?;
                    let mut bytes = Vec::new();
                    for k in 0..16 {
                        let h = &hex[2 * k..2 * k + 2];
                        if h == ".." {
                            undefined.entry(i.parse().map_err(|_| bad())?).or_default().insert(va + k as u64);
                            bytes.push(0);
                        } else {
                            bytes.push(u8::from_str_radix(h, 16).map_err(|_| bad())?);
                        }
                    }
                    rows.entry(i.parse().map_err(|_| bad())?).or_default().insert(va, bytes);
                }
                _ => return Err(bad()),
            }
        }
        let mut out = Vec::new();
        for (i, head) in heads {
            let mut mem = Memory::new();
            mem.undefined = undefined.remove(&i).unwrap_or_default();
            /* consecutive rows become one region */
            let mut run: Option<(u64, Vec<u8>)> = None;
            for (va, b) in rows.remove(&i).unwrap_or_default() {
                match run.as_mut() {
                    Some((base, bytes)) if *base + bytes.len() as u64 == va => bytes.extend_from_slice(&b),
                    _ => {
                        if let Some((base, bytes)) = run.take() {
                            mem.add(base, bytes);
                        }
                        run = Some((va, b));
                    }
                }
            }
            if let Some((base, bytes)) = run {
                mem.add(base, bytes);
            }
            out.push((head, mem));
        }
        Ok(out)
    }
}

/// The value of a word one of whose bytes is not defined.
pub const UNDEFINED: &str = "undefined";

/// The leaf names whose values are GPU addresses: printed as `@<path>`.
const ADDRESS_FIELDS: [&str; 33] = [
    "next",
    "fault_pointer",
    "position",
    "uniform_buffers",
    "textures",
    "samplers",
    "push_uniforms",
    "state",
    "attribute_buffers",
    "attributes",
    "varying_buffers",
    "varyings",
    "viewport",
    "occlusion",
    "thread_storage",
    "indices",
    "size_array",
    "shader",
    "secondary_shader",
    "pointer",
    "surfaces",
    "sample_locations",
    "frame_shader_dcds",
    "tiler",
    "base",
    "bottom",
    "top",
    "heap",
    "polygon_list",
    "tls_base_pointer",
    "wls_base_pointer",
    "framebuffer",
    "address",
];

/// The flattened fields of a value's `Debug` form: `(path, value)`, nested
/// structs joined by `/`, a tuple struct (`Format(91)`) one value.
fn flatten(debug: &str) -> Vec<(String, String)> {
    struct P<'a> {
        s: &'a [u8],
        i: usize,
    }
    impl P<'_> {
        fn ws(&mut self) {
            while self.i < self.s.len() && self.s[self.i] == b' ' {
                self.i += 1;
            }
        }
        fn ident(&mut self) -> String {
            self.ws();
            let st = self.i;
            while self.i < self.s.len() && (self.s[self.i].is_ascii_alphanumeric() || self.s[self.i] == b'_') {
                self.i += 1;
            }
            String::from_utf8_lossy(&self.s[st..self.i]).into_owned()
        }
        /// An atom or a tuple struct, as text; a struct is flattened into
        /// `out` under `path`.
        fn value(&mut self, path: &str, out: &mut Vec<(String, String)>) -> Option<String> {
            self.ws();
            let st = self.i;
            let name = self.ident();
            self.ws();
            if self.i < self.s.len() && self.s[self.i] == b'{' {
                self.i += 1;
                loop {
                    self.ws();
                    if self.s[self.i] == b'}' {
                        self.i += 1;
                        return None;
                    }
                    let f = self.ident();
                    self.ws();
                    self.i += 1; /* ':' */
                    let p = if path.is_empty() { f.clone() } else { format!("{path}/{f}") };
                    if let Some(v) = self.value(&p, out) {
                        out.push((p, v));
                    }
                    self.ws();
                    if self.s[self.i] == b',' {
                        self.i += 1;
                    }
                }
            }
            if !name.is_empty() && self.i < self.s.len() && self.s[self.i] == b'(' {
                let mut depth = 0;
                while self.i < self.s.len() {
                    match self.s[self.i] {
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                self.i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    self.i += 1;
                }
                return Some(String::from_utf8_lossy(&self.s[st..self.i]).into_owned());
            }
            /* an atom: up to the next separator */
            self.i = st;
            while self.i < self.s.len() && !matches!(self.s[self.i], b',' | b'}' | b')' | b']') {
                self.i += 1;
            }
            Some(String::from_utf8_lossy(&self.s[st..self.i]).trim().to_string())
        }
    }
    let mut out = Vec::new();
    let mut p = P { s: debug.as_bytes(), i: 0 };
    if let Some(v) = p.value("", &mut out) {
        out.push((String::new(), v));
    }
    out
}

/// A Renderer State's fields, with the union arms its stage and message
/// types pick.
pub fn unpack_renderer_state(b: &[u8; 64], stage: Stage) -> Result<RendererState, PackError> {
    let mut arms: Vec<String> = Vec::new();
    match stage {
        Stage::Vertex => {
            for f in ["PC", "Position result address lo", "Position result address hi", "Vertex ID", "Instance ID"] {
                arms.push(format!("Preload.Vertex.{f}"));
                arms.push(format!("Secondary preload.Vertex.{f}"));
            }
            arms.push("Secondary shader".into());
        }
        Stage::Fragment => {
            for f in ["PC", "Coverage", "Primitive ID", "Primitive flags", "Fragment position", "Sample mask/ID"] {
                arms.push(format!("Preload.Fragment.{f}"));
            }
            for (k, bit) in [(1, 480), (2, 496)] {
                arms.push(format!("Message Preload {k}.Type"));
                let ty = u32::from(b[bit / 8]) & 0xf;
                let fields: &[&str] = match MessageType(ty) {
                    MessageType::LD_VAR => &["LD_VAR.Varying Index", "LD_VAR.Register Format", "LD_VAR.Num Components"],
                    MessageType::VAR_TEX => &[
                        "VAR_TEX.Varying Index",
                        "VAR_TEX.Texture Index",
                        "VAR_TEX.Register Format",
                        "VAR_TEX.Skip",
                        "VAR_TEX.Zero LOD",
                    ],
                    _ => &[],
                };
                arms.extend(fields.iter().map(|f| format!("Message Preload {k}.{f}")));
            }
        }
    }
    let arms: Vec<&str> = arms.iter().map(String::as_str).collect();
    RendererState::unpack_as(b, &arms)
}

/// The walk: its lines and the first path of each address.
struct Walk<'m> {
    mem: &'m Memory,
    lines: Vec<String>,
    labels: BTreeMap<u64, String>,
    /// Render targets a fragment Renderer State has Blend descriptors for.
    rt_count: u32,
}

/// The stage a draw descriptor is of.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Vertex,
    Fragment,
}

impl Walk<'_> {
    fn line(&mut self, path: &str, value: impl std::fmt::Display) {
        self.lines.push(format!("{path}: {value}"));
    }

    fn addr(&mut self, path: &str, a: u64) -> String {
        if a == 0 {
            return "0".into();
        }
        format!("@{}", self.labels.entry(a).or_insert_with(|| path.to_string()))
    }

    /// Every field of `v` under `path`, addresses as labels.
    fn fields<T: Debug>(&mut self, path: &str, v: &T) {
        for (p, val) in flatten(&format!("{v:?}")) {
            let full = if p.is_empty() { path.to_string() } else { format!("{path}/{p}") };
            let leaf = p.rsplit('/').next().unwrap_or("");
            if ADDRESS_FIELDS.contains(&leaf) {
                if let Ok(a) = val.parse::<u64>() {
                    let l = self.addr(&full, a);
                    self.line(&full, l);
                    continue;
                }
            }
            self.line(&full, val);
        }
    }

    /// A descriptor that does not unpack (a bit no field owns, an unknown
    /// enum value, missing memory): its raw words, so the two sides still
    /// compare.
    fn raw(&mut self, path: &str, gpu: u64, len: usize, why: &str) {
        if self.mem.read(gpu, len).is_some() && self.mem.is_undefined(gpu, len) {
            self.line(&format!("{path}/why"), "bytes not defined");
        } else {
            self.line(&format!("{path}/why"), why);
        }
        self.words(&format!("{path}/raw"), gpu, len);
    }

    /// 32-bit words, one line each (`path/<n>`); a word with a byte that
    /// is not defined is `undefined`.
    fn words(&mut self, path: &str, gpu: u64, len: usize) {
        if len == 0 {
            return;
        }
        match self.mem.read(gpu, len) {
            Some(b) => {
                let b = b.to_vec();
                for (n, w) in b.chunks(4).enumerate() {
                    let at = gpu + 4 * n as u64;
                    if self.mem.is_undefined(at, w.len()) {
                        self.line(&format!("{path}/{n}"), UNDEFINED);
                    } else {
                        let v = w.iter().rev().fold(0u32, |a, x| a << 8 | u32::from(*x));
                        self.line(&format!("{path}/{n}"), format!("{v:08x}"));
                    }
                }
            }
            None => self.line(&format!("{path}/missing"), format!("{len} bytes")),
        }
    }

    fn chain(&mut self, c: usize, head: u64) {
        let mut at = head;
        let mut n = 0;
        /* the whole chain: a job's index has 16 bits, and a chain that is
         * longer goes round */
        while at != 0 && n < u16::MAX {
            n += 1;
            let path = format!("c{c}/j{n}");
            let Some(h) = self.mem.array::<32>(at) else {
                self.raw(&path, at, 32, "no job header");
                return;
            };
            let header = match JobHeader::unpack(&h) {
                Ok(h) => h,
                Err(e) => {
                    self.raw(&format!("{path}/header"), at, 32, &e.to_string());
                    return;
                }
            };
            let _ = self.addr(&path, at);
            self.fields(&format!("{path}/header"), &header);
            match header.type_ {
                JobType::INDEXED_VERTEX => {
                    self.tiling(&path, at, IndexedVertexJob::INVOCATION_OFFSET, IndexedVertexJob::PRIMITIVE_OFFSET);
                    self.draw(
                        &format!("{path}/fragment_draw"),
                        at + IndexedVertexJob::FRAGMENT_DRAW_OFFSET as u64,
                        Stage::Fragment,
                    );
                    self.draw(
                        &format!("{path}/vertex_draw"),
                        at + IndexedVertexJob::VERTEX_DRAW_OFFSET as u64,
                        Stage::Vertex,
                    );
                }
                JobType::TILER => {
                    self.tiling(&path, at, TilerJob::INVOCATION_OFFSET, TilerJob::PRIMITIVE_OFFSET);
                    self.draw(&format!("{path}/draw"), at + TilerJob::DRAW_OFFSET as u64, Stage::Fragment);
                }
                JobType::VERTEX | JobType::COMPUTE => {
                    self.invocation(&path, at + ComputeJob::INVOCATION_OFFSET as u64);
                    match self
                        .mem
                        .array::<24>(at + ComputeJob::PARAMETERS_OFFSET as u64)
                        .map(|b| ComputeJobParameters::unpack(&b))
                    {
                        Some(Ok(p)) => self.fields(&format!("{path}/parameters"), &p),
                        _ => self.raw(
                            &format!("{path}/parameters"),
                            at + ComputeJob::PARAMETERS_OFFSET as u64,
                            24,
                            "unpack",
                        ),
                    }
                    self.draw(&format!("{path}/draw"), at + ComputeJob::DRAW_OFFSET as u64, Stage::Vertex);
                }
                JobType::FRAGMENT => self.fragment(&path, at + FragmentJob::PAYLOAD_OFFSET as u64),
                _ => self.raw(&format!("{path}/payload"), at + 32, 32, "a job type this walk does not read"),
            }
            at = header.next;
        }
    }

    fn invocation(&mut self, path: &str, gpu: u64) {
        match self.mem.array::<8>(gpu).map(|b| Invocation::unpack(&b)) {
            Some(Ok(i)) => self.fields(&format!("{path}/invocation"), &i),
            _ => self.raw(&format!("{path}/invocation"), gpu, 8, "unpack"),
        }
    }

    /// The invocation, primitive, primitive size and tiler of a tiling job
    /// (`Tiler Job` and `Indexed Vertex Job` place them alike).
    fn tiling(&mut self, path: &str, job: u64, inv: usize, prim: usize) {
        self.invocation(path, job + inv as u64);
        let pp = format!("{path}/primitive");
        let Some(Ok(p)) = self.mem.array::<24>(job + prim as u64).map(|b| Primitive::unpack(&b)) else {
            self.raw(&pp, job + prim as u64, 24, "unpack");
            return;
        };
        self.fields(&pp, &p);
        let size = match p.index_type {
            IndexType::UINT8 => 1,
            IndexType::UINT16 => 2,
            IndexType::UINT32 => 4,
            _ => 0,
        };
        if size != 0 && p.indices != 0 {
            let n = p.index_count as usize;
            match self.mem.read(p.indices, n * size) {
                Some(b) => {
                    let v: Vec<String> = b
                        .chunks(size)
                        .map(|c| c.iter().rev().fold(0u32, |a, x| a << 8 | u32::from(*x)).to_string())
                        .collect();
                    self.line(&format!("{pp}/indices/values"), v.join(" "));
                }
                None => self.line(&format!("{pp}/indices/missing"), format!("{} bytes", n * size)),
            }
        }
        /* Primitive Size: a union of the fixed size and the array's address
         * (v7.xml), which the primitive's point size array format picks */
        let ps = job + IndexedVertexJob::PRIMITIVE_SIZE_OFFSET as u64;
        let arm: &[&str] =
            if p.point_size_array_format == PointSizeArrayFormat::NONE { &["Fixed Sized"] } else { &["Size Array"] };
        match self.mem.array::<8>(ps).map(|b| PrimitiveSize::unpack_as(&b, arm)) {
            Some(Ok(s)) => self.fields(&format!("{path}/primitive_size"), &s),
            _ => self.raw(&format!("{path}/primitive_size"), ps, 8, "unpack"),
        }
        let tp = job + IndexedVertexJob::TILER_OFFSET as u64;
        let Some(Ok(t)) = self.mem.array::<8>(tp).map(|b| TilerPointer::unpack(&b)) else {
            self.raw(&format!("{path}/tiler"), tp, 8, "unpack");
            return;
        };
        self.fields(&format!("{path}/tiler"), &t);
        self.tiler_context(&format!("{path}/tiler/context"), t.address);
    }

    fn tiler_context(&mut self, path: &str, gpu: u64) {
        if gpu == 0 {
            return;
        }
        match self.mem.array::<192>(gpu).map(|b| TilerContext::unpack(&b)) {
            Some(Ok(t)) => {
                self.fields(path, &t);
                match self.mem.array::<32>(t.heap).map(|b| TilerHeap::unpack(&b)) {
                    Some(Ok(h)) => self.fields(&format!("{path}/heap/desc"), &h),
                    _ => self.raw(&format!("{path}/heap/desc"), t.heap, 32, "unpack"),
                }
            }
            _ => self.raw(path, gpu, 192, "unpack"),
        }
    }

    /// A Draw descriptor and what it points at.
    fn draw(&mut self, path: &str, gpu: u64, stage: Stage) {
        let Some(Ok(d)) = self.mem.array::<128>(gpu).map(|b| Draw::unpack(&b)) else {
            self.raw(path, gpu, 128, "unpack");
            return;
        };
        self.fields(path, &d);
        let Some(rsd) = self.renderer_state(&format!("{path}/state"), d.state, stage) else { return };
        if d.attributes != 0 {
            self.records(&format!("{path}/attributes"), d.attributes, d.attribute_buffers, rsd.shader.attribute_count);
        }
        if d.varyings != 0 {
            self.records(&format!("{path}/varyings"), d.varyings, d.varying_buffers, rsd.shader.varying_count);
        }
        if d.uniform_buffers != 0 {
            for i in 0..rsd.properties.uniform_buffer_count {
                let p = format!("{path}/uniform_buffers/{i}");
                let at = d.uniform_buffers + u64::from(i) * UniformBuffer::LENGTH as u64;
                match self.mem.array::<8>(at).map(|b| UniformBuffer::unpack(&b)) {
                    Some(Ok(u)) => {
                        self.fields(&p, &u);
                        if u.pointer != 0 {
                            self.words(&format!("{p}/words"), u.pointer, 16 * u.entries as usize);
                        }
                    }
                    _ => self.raw(&p, at, 8, "unpack"),
                }
            }
        }
        if d.push_uniforms != 0 {
            self.words(&format!("{path}/push_uniforms/words"), d.push_uniforms, 8 * rsd.preload.uniform_count as usize);
        }
        if d.samplers != 0 {
            for i in 0..rsd.shader.sampler_count.max(1) {
                let p = format!("{path}/samplers/{i}");
                let at = d.samplers + u64::from(i) * Sampler::LENGTH as u64;
                match self.mem.array::<32>(at).map(|b| Sampler::unpack(&b)) {
                    Some(Ok(s)) => self.fields(&p, &s),
                    _ => self.raw(&p, at, 32, "unpack"),
                }
            }
        }
        if d.textures != 0 {
            for i in 0..rsd.shader.texture_count {
                self.texture(&format!("{path}/textures/{i}"), d.textures + u64::from(i) * Texture::LENGTH as u64);
            }
        }
        if d.viewport != 0 {
            match self.mem.array::<32>(d.viewport).map(|b| Viewport::unpack(&b)) {
                Some(Ok(v)) => self.fields(&format!("{path}/viewport/desc"), &v),
                _ => self.raw(&format!("{path}/viewport/desc"), d.viewport, 32, "unpack"),
            }
        }
        if d.thread_storage != 0 {
            match self.mem.array::<32>(d.thread_storage).map(|b| LocalStorage::unpack(&b)) {
                Some(Ok(l)) => self.fields(&format!("{path}/thread_storage/desc"), &l),
                _ => self.raw(&format!("{path}/thread_storage/desc"), d.thread_storage, 32, "unpack"),
            }
        }
    }

    /// A Renderer State, with the union arms its stage and message types
    /// pick; a fragment one's Blend descriptors after it.
    fn renderer_state(&mut self, path: &str, gpu: u64, stage: Stage) -> Option<RendererState> {
        let b = self.mem.array::<64>(gpu)?;
        let rsd = match unpack_renderer_state(&b, stage) {
            Ok(r) => r,
            Err(e) => {
                self.raw(&format!("{path}/rsd"), gpu, 64, &e.to_string());
                return None;
            }
        };
        self.fields(&format!("{path}/rsd"), &rsd);
        if stage == Stage::Fragment {
            for rt in 0..self.rt_count {
                self.blend(&format!("{path}/blend/{rt}"), gpu + 64 + 16 * u64::from(rt), rsd.shader.shader);
            }
        }
        Some(rsd)
    }

    /// `program`: the fragment program's address. A blend shader's return
    /// address lies in the program, so its line is the offset there.
    fn blend(&mut self, path: &str, gpu: u64, program: u64) {
        let Some(b) = self.mem.array::<16>(gpu) else {
            self.raw(path, gpu, 16, "missing");
            return;
        };
        let mode = BlendMode(u32::from(b[8]) & 3);
        let arms: &[&str] = match mode {
            BlendMode::SHADER => &["Internal.Shader.Return Value", "Internal.Shader.PC"],
            BlendMode::OFF => &[],
            _ => &[
                "Internal.Fixed-Function.Num Comps",
                "Internal.Fixed-Function.Alpha Zero NOP",
                "Internal.Fixed-Function.Alpha One Store",
                "Internal.Fixed-Function.RT",
                "Internal.Fixed-Function.Conversion.Memory Format",
                "Internal.Fixed-Function.Conversion.Raw",
                "Internal.Fixed-Function.Conversion.Register Format",
            ],
        };
        match Blend::unpack_as(&b, arms) {
            Ok(mut bl) => {
                let ret = &mut bl.internal.shader.return_value;
                if *ret != 0 {
                    *ret = ret.wrapping_sub(program as u32);
                }
                self.fields(path, &bl);
            }
            Err(e) => self.raw(path, gpu, 16, &e.to_string()),
        }
    }

    /// `n` attribute (or varying) records at `records` and the buffers
    /// they name at `buffers`, the buffers up to the largest index and one
    /// more (Bifrost's prefetch stop, which Mesa and the builder write).
    fn records(&mut self, path: &str, records: u64, buffers: u64, n: u32) {
        let mut top = 0;
        for i in 0..n {
            let p = format!("{path}/{i}");
            let at = records + u64::from(i) * Attribute::LENGTH as u64;
            match self.mem.array::<8>(at).map(|b| Attribute::unpack(&b)) {
                Some(Ok(a)) => {
                    top = top.max(a.buffer_index + 1);
                    self.fields(&p, &a);
                }
                _ => self.raw(&p, at, 8, "unpack"),
            }
        }
        if buffers == 0 {
            return;
        }
        let mut i = 0;
        while i <= top {
            let p = format!("{path}/buffers/{i}");
            let at = buffers + u64::from(i) * AttributeBuffer::LENGTH as u64;
            let Some(b) = self.mem.array::<16>(at) else {
                self.raw(&p, at, 16, "missing");
                return;
            };
            let ty = AttributeType(u32::from(b[0]) & 0x3f);
            let arm: &[&str] = match ty {
                AttributeType::_1D_MODULUS => &["Divisor"],
                AttributeType::_1D_POT_DIVISOR => &["Divisor R"],
                AttributeType::_1D_NPOT_DIVISOR => &["Divisor P", "Divisor R"],
                _ => &[],
            };
            match AttributeBuffer::unpack_as(&b, arm) {
                Ok(a) => self.fields(&p, &a),
                Err(e) => self.raw(&p, at, 16, &e.to_string()),
            }
            /* an NPOT divisor or a 3D buffer takes a continuation record */
            if ty == AttributeType::_1D_NPOT_DIVISOR
                || ty == AttributeType::_3D_LINEAR
                || ty == AttributeType::_3D_INTERLEAVED
            {
                i += 1;
                self.raw(&format!("{path}/buffers/{i}/continuation"), at + 16, 16, "continuation");
            }
            i += 1;
        }
    }

    fn texture(&mut self, path: &str, gpu: u64) {
        let Some(Ok(t)) = self.mem.array::<32>(gpu).map(|b| Texture::unpack(&b)) else {
            self.raw(path, gpu, 32, "unpack");
            return;
        };
        self.fields(path, &t);
        /* one surface a level, face and layer (Mesa's `pan_texture_num_
         * elements` for one sample) */
        let faces = if t.dimension == TextureDimension::CUBE { 6 } else { 1 };
        let n = t.levels * faces * t.array_size.max(1);
        for s in 0..n.min(256) {
            let p = format!("{path}/surfaces/{s}");
            let at = t.surfaces + u64::from(s) * SurfaceWithStride::LENGTH as u64;
            match self.mem.array::<16>(at).map(|b| SurfaceWithStride::unpack(&b)) {
                Some(Ok(sw)) => self.fields(&p, &sw),
                _ => self.raw(&p, at, 16, "unpack"),
            }
        }
    }

    fn fragment(&mut self, path: &str, gpu: u64) {
        let Some(Ok(f)) = self.mem.array::<32>(gpu).map(|b| FragmentJobPayload::unpack(&b)) else {
            self.raw(&format!("{path}/payload"), gpu, 32, "unpack");
            return;
        };
        let pp = format!("{path}/payload");
        self.fields(&pp, &f);
        let tag = f.framebuffer & 63;
        let fbd = f.framebuffer & !63;
        let has_ext = tag & 2 != 0;
        let fp = format!("{pp}/fbd");
        let Some(Ok(p)) = self.mem.array::<64>(fbd).map(|b| FramebufferParameters::unpack(&b)) else {
            self.raw(&fp, fbd, 64, "unpack");
            return;
        };
        self.fields(&format!("{fp}/parameters"), &p);
        self.line(&format!("{pp}/framebuffer/tag"), tag);
        if p.sample_locations != 0 {
            self.words(&format!("{fp}/parameters/sample_locations/first16"), p.sample_locations, 16);
        }
        self.tiler_context(&format!("{fp}/parameters/tiler/context"), p.tiler);
        self.rt_count = p.render_target_count;
        let mut at = fbd + 128;
        if has_ext {
            /* ZS and S.Clean Tile Write Enable name one bit (v7.xml); S's
             * Write Format 0, which Mesa leaves for a buffer without a
             * separate stencil, is no value v7.xml names, so it is unpacked
             * as S8 and printed as the 0 it is */
            let arms = [
                "ZS.Write Format",
                "ZS.Block Format",
                "ZS.MSAA",
                "ZS.Clean Tile Write Enable",
                "ZS.Base",
                "ZS.Row Stride",
                "S.Base",
            ];
            let ext = self.mem.array::<64>(at).map(|mut b| {
                let unset = b[14] & 0xf == 0;
                if unset {
                    b[14] |= 1;
                }
                ZsCrcExtension::unpack_as(&b, &arms).map(|mut z| {
                    if unset {
                        z.s.write_format = SFormat(0);
                    }
                    z
                })
            });
            match ext {
                Some(Ok(z)) => self.fields(&format!("{fp}/zs_crc"), &z),
                Some(Err(e)) => self.raw(&format!("{fp}/zs_crc"), at, 64, &e.to_string()),
                None => self.raw(&format!("{fp}/zs_crc"), at, 64, "missing"),
            }
            at += 64;
        }
        for rt in 0..p.render_target_count {
            let rp = format!("{fp}/rt/{rt}");
            let ra = at + 64 * u64::from(rt);
            match self.mem.array::<64>(ra).map(|b| RgbRenderTarget::unpack(&b)) {
                Some(Ok(r)) => self.fields(&rp, &r),
                _ => self.raw(&rp, ra, 64, "unpack"),
            }
        }
        /* the pre- and post-frame Draw descriptors (`Frame Shader DCDs`:
         * pre frame 0, pre frame 1, post frame, pan_desc.c) */
        let modes = [p.pre_frame_0, p.pre_frame_1, p.post_frame];
        for (k, m) in modes.iter().enumerate() {
            if *m != PrePostFrameShaderMode::NEVER && p.frame_shader_dcds != 0 {
                self.draw(
                    &format!("{fp}/frame_shader_dcds/{k}"),
                    p.frame_shader_dcds + 128 * k as u64,
                    Stage::Fragment,
                );
            }
        }
    }
}

/// The render targets of the fragment job at `head`, if it is one.
fn fragment_targets(head: u64, mem: &Memory) -> Option<u32> {
    let h = JobHeader::unpack(&mem.array::<32>(head)?).ok()?;
    let f = FragmentJobPayload::unpack(&mem.array::<32>(head + FragmentJob::PAYLOAD_OFFSET as u64)?).ok();
    let f = f.filter(|_| h.type_ == JobType::FRAGMENT)?;
    let p = FramebufferParameters::unpack(&mem.array::<64>(f.framebuffer & !63)?).ok()?;
    Some(p.render_target_count)
}

/// The lines of a frame: chain `i` of `chains` walked in its own memory
/// (the memory pandecode printed after it, or the builder's arenas).
pub fn walk(chains: &[(u64, &Memory)]) -> Vec<String> {
    walk_addresses(chains).0
}

/// [`walk`]'s lines, and every address a field held with the path of the
/// first field that did: also those nothing is read at (a program, a render
/// target, the heap, the varyings).
pub fn walk_addresses(chains: &[(u64, &Memory)]) -> (Vec<String>, BTreeMap<u64, String>) {
    let mut lines = Vec::new();
    let mut labels = BTreeMap::new();
    for (c, (head, mem)) in chains.iter().enumerate() {
        /* a draw has a Blend a target of its frame, whose framebuffer the
         * next fragment job names */
        let rt_count = chains[c..].iter().find_map(|(h, m)| fragment_targets(*h, m)).unwrap_or(1);
        let mut w = Walk { mem, lines: Vec::new(), labels: std::mem::take(&mut labels), rt_count };
        w.chain(c, *head);
        lines.append(&mut w.lines);
        labels = w.labels;
    }
    (lines, labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatten_reads_nested_structs_and_tuple_structs() {
        let f = flatten("A { x: 1, b: B { t: JobType(5), f: -0.5 }, c: true }");
        assert_eq!(
            f,
            vec![
                ("x".to_string(), "1".to_string()),
                ("b/t".to_string(), "JobType(5)".to_string()),
                ("b/f".to_string(), "-0.5".to_string()),
                ("c".to_string(), "true".to_string()),
            ]
        );
    }

    #[test]
    fn pandecode_dumps_are_read_with_their_repeats() {
        let t = "Job Header (f0000040):\n  Index: 1\nBuffer: memory_f0000000 gpu f0000000\n\n\
                 000000  01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \n\
                 000010  02 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \n*\n\
                 000040  03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \n\n\
                 Job Header (f0000080):\nBuffer: memory_f0001000 gpu f0001000\n\
                 000000  04 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 \n";
        let c = Memory::from_pandecode(t).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].0, 0xf000_0040);
        assert_eq!(c[0].1.read(0xf000_0030, 1), Some(&[2u8][..]));
        assert_eq!(c[0].1.read(0xf000_0040, 1), Some(&[3u8][..]));
        assert_eq!(c[0].1.read(0xf000_0050, 1), None);
        assert_eq!(c[1].1.read(0xf000_1000, 1), Some(&[4u8][..]));
    }

    #[test]
    fn excerpts_round_trip() {
        let mut m = Memory::new();
        m.add(0x1000, (0..64).collect());
        let mut other = Memory::new();
        let mut b: Vec<u8> = (0..64).collect();
        b[0x25] = 0xee;
        other.add(0x1000, b);
        let rows = Excerpt::rows(0, &m, &[&other], &[(0x1004, 4), (0x1020, 20)]);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1], "row 0 1020 20212223........28292a2b2c2d2e2f");
        let text = format!("# x\nchain 0 1000\n{}\n", rows.join("\n"));
        let back = Excerpt::parse(&text).unwrap();
        assert_eq!(back[0].0, 0x1000);
        assert_eq!(back[0].1.read(0x1020, 32).unwrap()[0], 0x20);
        assert_eq!(back[0].1.read(0x1010, 1), None);
        assert!(back[0].1.is_undefined(0x1025, 1));
        assert!(back[0].1.is_undefined(0x1024, 1));
        assert!(!back[0].1.is_undefined(0x1023, 1));
        assert!(!back[0].1.is_undefined(0x1028, 1));
    }
}
