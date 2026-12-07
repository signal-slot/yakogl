// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The constant folds that call the C library (`fmax`, `fmin`, `ldexp`,
//! `ldexpf`, `frexp`, `fma`, `fmaf`) and the round-toward-zero conversion,
//! held by measurement instead of by a citation of a C library's source.
//!
//! The Mali folds (`snir::fold::eval`) must give the bits of Mesa 26.2.1's
//! x86-64 build, which calls the host's C library. The helpers they use
//! (snir/fold_helpers.rs) are written from ISO C Annex F and IEEE 754-2019;
//! where those leave a choice (which NaN comes out, the sign of a zero
//! from `fmax(+0, -0)`), they follow what the reference host's C library
//! (glibc 2.44 on x86-64 with FMA) returns. This test:
//!
//! - folds each opcode on edge values and a fixed pseudo-random sample, and
//!   compares the bits with the same computation made by the host: the C
//!   library's functions, looked up in libm.so.6 at run time (so the
//!   program's own symbols cannot stand in for them), and the SSE
//!   instructions (cvtss2sd, cvtsd2ss, mulsd) for the conversions and the
//!   product around them;
//! - pins the choices the standards leave open with the bits Mesa's fold or
//!   the reference host's C library gave when they were measured, so they
//!   hold on any host.
//!
//! On a host whose C library is not the reference one, the comparison
//! leaves out the inputs where the result is such a choice (a NaN operand,
//! a pair of zeros for `fmax` and `fmin`) and says so; the pinned table
//! still holds them.
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "gpu-mali", target_arch = "x86_64", target_os = "linux", target_env = "gnu"))]

use core::arch::x86_64::{_mm_cvtsd_f64, _mm_cvtsd_ss, _mm_cvtss_f32, _mm_cvtss_sd, _mm_set_sd, _mm_set_ss};
use core::ffi::{c_char, c_void, CStr};
use yakogl::shaderc::online::mali::snir::fold::eval;
use yakogl::shaderc::online::mali::snir::opcodes::NirOp;

extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn gnu_get_libc_version() -> *const c_char;
}

const RTLD_NOW: i32 = 2;

/// The host C library's functions, from libm.so.6 itself.
struct Libm {
    fmax: extern "C" fn(f64, f64) -> f64,
    fmin: extern "C" fn(f64, f64) -> f64,
    ldexp: extern "C" fn(f64, i32) -> f64,
    ldexpf: extern "C" fn(f32, i32) -> f32,
    frexp: extern "C" fn(f64, *mut i32) -> f64,
    fma: extern "C" fn(f64, f64, f64) -> f64,
    fmaf: extern "C" fn(f32, f32, f32) -> f32,
}

fn libm() -> Libm {
    // SAFETY: dlopen and dlsym are given NUL-terminated names; each symbol
    // found is the C function of the signature it is transmuted to.
    unsafe {
        let h = dlopen(c"libm.so.6".as_ptr(), RTLD_NOW);
        assert!(!h.is_null(), "dlopen libm.so.6");
        let f = |name: &CStr| {
            let p = dlsym(h, name.as_ptr());
            assert!(!p.is_null(), "dlsym {name:?}");
            p
        };
        Libm {
            fmax: core::mem::transmute::<*mut c_void, extern "C" fn(f64, f64) -> f64>(f(c"fmax")),
            fmin: core::mem::transmute::<*mut c_void, extern "C" fn(f64, f64) -> f64>(f(c"fmin")),
            ldexp: core::mem::transmute::<*mut c_void, extern "C" fn(f64, i32) -> f64>(f(c"ldexp")),
            ldexpf: core::mem::transmute::<*mut c_void, extern "C" fn(f32, i32) -> f32>(f(c"ldexpf")),
            frexp: core::mem::transmute::<*mut c_void, extern "C" fn(f64, *mut i32) -> f64>(f(c"frexp")),
            fma: core::mem::transmute::<*mut c_void, extern "C" fn(f64, f64, f64) -> f64>(f(c"fma")),
            fmaf: core::mem::transmute::<*mut c_void, extern "C" fn(f32, f32, f32) -> f32>(f(c"fmaf")),
        }
    }
}

/// glibc 2.44 on a CPU with FMA: the host the folds' choices were measured on.
fn reference_host() -> bool {
    // SAFETY: gnu_get_libc_version returns a static NUL-terminated string.
    let version = unsafe { CStr::from_ptr(gnu_get_libc_version()) };
    version.to_bytes() == b"2.44" && std::arch::is_x86_feature_detected!("fma")
}

/* the SSE instructions Mesa's build compiles its conversions and products to */

fn cvtss2sd(x: u32) -> u64 {
    // SAFETY: SSE2 is part of x86-64.
    unsafe { _mm_cvtsd_f64(_mm_cvtss_sd(_mm_set_sd(0.0), _mm_set_ss(f32::from_bits(x)))).to_bits() }
}

fn cvtsd2ss(x: u64) -> u32 {
    // SAFETY: SSE2 is part of x86-64.
    unsafe { _mm_cvtss_f32(_mm_cvtsd_ss(_mm_set_ss(0.0), _mm_set_sd(f64::from_bits(x)))).to_bits() }
}

/// mulsd with `a` as the first operand (an intrinsic would let the
/// compiler swap the operands, and the NaN that comes out with them).
fn mulsd(a: u64, b: u64) -> u64 {
    let out: f64;
    // SAFETY: one SSE2 instruction on two registers.
    unsafe {
        core::arch::asm!(
            "mulsd {a}, {b}",
            a = inout(xmm_reg) f64::from_bits(a) => out,
            b = in(xmm_reg) f64::from_bits(b),
            options(pure, nomem, nostack),
        );
    }
    out.to_bits()
}

/// cvtsd2ss with MXCSR's rounding control set to toward zero.
fn cvtsd2ss_rz(x: u64) -> u32 {
    let out: u32;
    // SAFETY: the block saves MXCSR on the stack, sets its rounding field,
    // converts, and restores it; it leaves rsp as it found it.
    unsafe {
        core::arch::asm!(
            "sub rsp, 8",
            "stmxcsr [rsp]",
            "mov {t:e}, [rsp]",
            "or {t:e}, 0x6000",
            "mov [rsp + 4], {t:e}",
            "ldmxcsr [rsp + 4]",
            "cvtsd2ss {v}, {v}",
            "ldmxcsr [rsp]",
            "add rsp, 8",
            "movd {o:e}, {v}",
            v = inout(xmm_reg) f64::from_bits(x) => _,
            t = out(reg) _,
            o = out(reg) out,
        );
    }
    out
}

/// A binary32 value as `get_float_source` of a 32-bit source reads it
/// (widened and narrowed: a signalling NaN is quieted).
fn src32(x: u32) -> u32 {
    cvtsd2ss(cvtss2sd(x))
}

fn is_nan32(x: u32) -> bool {
    x & 0x7fff_ffff > 0x7f80_0000
}

fn is_nan64(x: u64) -> bool {
    x & 0x7fff_ffff_ffff_ffff > 0x7ff0_0000_0000_0000
}

fn is_zero64(x: u64) -> bool {
    x & 0x7fff_ffff_ffff_ffff == 0
}

fn is_normal32(x: u32) -> bool {
    let e = (x >> 23) & 0xff;
    e != 0 && e != 0xff
}

fn is_normal64(x: u64) -> bool {
    let e = (x >> 52) & 0x7ff;
    e != 0 && e != 0x7ff
}

/// One component of `op` at `bit_size` on `srcs`: the destination bits.
fn fold(op: NirOp, bit_size: u32, srcs: &[u64]) -> u64 {
    let mut src = [[0u64; 16]; 3];
    for (s, &v) in src.iter_mut().zip(srcs) {
        s[0] = v;
    }
    let mut dst = [0u64; 16];
    let poison = eval(op, 1, bit_size, &src[..srcs.len()], &mut dst);
    assert_eq!(poison, Some(0), "{} {bit_size} {srcs:x?}: not folded", op.name());
    dst[0]
}

#[rustfmt::skip]
const EDGES32: [u32; 28] = [
    0x0000_0000, 0x0000_0001, 0x0000_0002, 0x007f_ffff, 0x0040_0000, 0x0080_0000, 0x0080_0001, 0x3f00_0000, 0x3f80_0000,
    0x3f80_0001, 0x3f7f_ffff, 0x4000_0000, 0x3fc0_0000, 0x7f7f_ffff, 0x7f00_0000, 0x7f80_0000, 0x7fc0_0000, 0x7fc0_0123,
    0x7fff_ffff, 0x7f80_0001, 0x7fa3_4567, 0x3380_0000, 0x3300_0000, 0x4b80_0000, 0x0c00_0000, 0x2000_0000, 0x5f00_0000,
    0x3eaa_aaab,
];

#[rustfmt::skip]
const EDGES64: [u64; 32] = [
    0x0000_0000_0000_0000, 0x0000_0000_0000_0001, 0x000f_ffff_ffff_ffff, 0x0008_0000_0000_0000, 0x0010_0000_0000_0000,
    0x0010_0000_0000_0001, 0x3fe0_0000_0000_0000, 0x3ff0_0000_0000_0000, 0x3ff0_0000_0000_0001, 0x3fef_ffff_ffff_ffff,
    0x4000_0000_0000_0000, 0x3ff8_0000_0000_0000, 0x7fef_ffff_ffff_ffff, 0x7fe0_0000_0000_0000, 0x7ff0_0000_0000_0000,
    0x7ff8_0000_0000_0000, 0x7ff8_0000_0000_0123, 0x7fff_ffff_ffff_ffff, 0x7ff0_0000_0000_0001, 0x7ff4_5678_9abc_def0,
    0x3ca0_0000_0000_0000, 0x3c90_0000_0000_0000, 0x4340_0000_0000_0000, 0x43e0_0000_0000_0000, 0x41e0_0000_0000_0000,
    0x47ef_ffff_e000_0000, 0x47ef_ffff_f000_0000, 0x36a0_0000_0000_0000, 0x3690_0000_0000_0000, 0x3800_0000_0000_0000,
    0x380f_ffff_ffff_ffff, 0x3fd5_5555_5555_5555,
];

/// A fixed xorshift64 sequence.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// Uniform bits, an edge value (either sign, low bits flipped or not),
    /// or a value near 1.
    fn f32(&mut self) -> u32 {
        let k = self.next();
        let sign = ((k >> 40) as u32 & 1) << 31;
        let edge = EDGES32[(k >> 8) as usize % EDGES32.len()] | sign;
        match k % 4 {
            0 => self.next() as u32,
            1 => edge ^ (self.next() as u32 & 0xf),
            2 => sign | (self.next() as u32 & 0x7f_ffff) | (97 + (self.next() % 60) as u32) << 23,
            _ => edge,
        }
    }

    fn f64(&mut self) -> u64 {
        let k = self.next();
        let sign = ((k >> 40) & 1) << 63;
        let edge = EDGES64[(k >> 8) as usize % EDGES64.len()] | sign;
        match k % 4 {
            0 => self.next(),
            1 => edge ^ (self.next() & 0xf),
            2 => sign | (self.next() & 0x000f_ffff_ffff_ffff) | (963 + self.next() % 120) << 52,
            _ => edge,
        }
    }

    /// An exponent for ldexp: mostly where results under- and overflow,
    /// sometimes the ends of the int range.
    fn exponent(&mut self) -> i32 {
        match self.next() % 16 {
            0 => i32::MIN,
            1 => i32::MAX,
            _ => (self.next() % 4400) as i32 - 2200,
        }
    }
}

const SAMPLE: usize = 200_000;

/// The comparison: `want` is the host's bits, or None where the host's
/// result is a choice and the host is not the reference one.
struct Check {
    reference: bool,
    compared: usize,
    left_out: usize,
    wrong: Vec<String>,
}

impl Check {
    fn case(&mut self, what: &str, open_choice: bool, got: u64, want: u64) {
        if open_choice && !self.reference {
            self.left_out += 1;
            return;
        }
        self.compared += 1;
        if got != want && self.wrong.len() < 40 {
            self.wrong.push(format!("{what}: fold {got:#x}, host {want:#x}"));
        }
    }
}

#[test]
fn the_folds_give_the_host_c_library_s_bits() {
    let m = libm();
    let mut c = Check { reference: reference_host(), compared: 0, left_out: 0, wrong: Vec::new() };
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let s32: Vec<u32> = EDGES32.iter().flat_map(|&e| [e, e | 1 << 31]).chain((0..SAMPLE).map(|_| rng.f32())).collect();
    let s64: Vec<u64> = EDGES64.iter().flat_map(|&e| [e, e | 1 << 63]).chain((0..SAMPLE).map(|_| rng.f64())).collect();

    /* fmax and fmin: fclamp_pos and fsat_signed, 32 bits (through double) and 64 */
    for &x in &s32 {
        let w = cvtss2sd(src32(x));
        /* the choices: a NaN, and fmax of a zero with 0 */
        let (nan, zero) = (is_nan32(x), is_zero64(w));
        let clamp = cvtsd2ss((m.fmax)(f64::from_bits(w), 0.0).to_bits());
        c.case(&format!("fclamp_pos 32 {x:#x}"), nan || zero, fold(NirOp::FclampPos, 32, &[x.into()]), clamp.into());
        let sat = cvtsd2ss((m.fmin)((m.fmax)(f64::from_bits(w), -1.0), 1.0).to_bits());
        c.case(&format!("fsat_signed 32 {x:#x}"), nan, fold(NirOp::FsatSigned, 32, &[x.into()]), sat.into());
    }
    for &x in &s64 {
        let (nan, zero) = (is_nan64(x), is_zero64(x));
        let clamp = (m.fmax)(f64::from_bits(x), 0.0).to_bits();
        c.case(&format!("fclamp_pos 64 {x:#x}"), nan || zero, fold(NirOp::FclampPos, 64, &[x]), clamp);
        let sat = (m.fmin)((m.fmax)(f64::from_bits(x), -1.0), 1.0).to_bits();
        c.case(&format!("fsat_signed 64 {x:#x}"), nan, fold(NirOp::FsatSigned, 64, &[x]), sat);
    }

    /* ldexp: a result that is not normal is flushed to a zero of the source's sign */
    for &x in &s32 {
        let n = rng.exponent();
        let a = src32(x);
        let r = cvtsd2ss(cvtss2sd((m.ldexpf)(f32::from_bits(a), n).to_bits()));
        let want = if is_normal32(r) { r } else { a & 0x8000_0000 };
        c.case(
            &format!("ldexp 32 {x:#x} {n}"),
            false,
            fold(NirOp::Ldexp, 32, &[x.into(), n as u32 as u64]),
            want.into(),
        );
    }
    for &x in &s64 {
        let n = rng.exponent();
        let r = (m.ldexp)(f64::from_bits(x), n).to_bits();
        let want = if is_normal64(r) { r } else { x & 1 << 63 };
        c.case(&format!("ldexp 64 {x:#x} {n}"), false, fold(NirOp::Ldexp, 64, &[x, n as u32 as u64]), want);
    }

    /* frexp: the significand and the exponent */
    for &x in &s32 {
        let mut e = 0i32;
        let sig = (m.frexp)(f64::from_bits(cvtss2sd(src32(x))), &mut e).to_bits();
        let open = is_nan32(x);
        c.case(&format!("frexp_sig 32 {x:#x}"), open, fold(NirOp::FrexpSig, 32, &[x.into()]), cvtsd2ss(sig).into());
        c.case(&format!("frexp_exp 32 {x:#x}"), open, fold(NirOp::FrexpExp, 32, &[x.into()]), u64::from(e as u32));
    }
    for &x in &s64 {
        let mut e = 0i32;
        let sig = (m.frexp)(f64::from_bits(x), &mut e).to_bits();
        let open = is_nan64(x);
        c.case(&format!("frexp_sig 64 {x:#x}"), open, fold(NirOp::FrexpSig, 64, &[x]), sig);
        c.case(&format!("frexp_exp 64 {x:#x}"), open, fold(NirOp::FrexpExp, 64, &[x]), u64::from(e as u32));
    }

    /* fma: random triples, a third of them with an addend near -(x * y) */
    for i in 0..SAMPLE {
        let (a, b) = (s32[i % s32.len()], rng.f32());
        let z = match rng.next() % 3 {
            0 => rng.f32(),
            1 => (-(f32::from_bits(a) * f32::from_bits(b))).to_bits() ^ (rng.next() as u32 & 0xff),
            _ => s32[rng.next() as usize % s32.len()],
        };
        /* Mesa's build calls fmaf(src0, src1, src2) as written at 32 bits */
        let want = (m.fmaf)(f32::from_bits(src32(a)), f32::from_bits(src32(b)), f32::from_bits(src32(z))).to_bits();
        let open = is_nan32(a) || is_nan32(b) || is_nan32(z);
        c.case(
            &format!("ffma 32 {a:#x} {b:#x} {z:#x}"),
            open,
            fold(NirOp::Ffma, 32, &[a.into(), b.into(), z.into()]),
            want.into(),
        );
    }
    for i in 0..SAMPLE {
        let (a, b) = (s64[i % s64.len()], rng.f64());
        let z = match rng.next() % 3 {
            0 => rng.f64(),
            1 => (-(f64::from_bits(a) * f64::from_bits(b))).to_bits() ^ (rng.next() & 0xff),
            _ => s64[rng.next() as usize % s64.len()],
        };
        let want = (m.fma)(f64::from_bits(a), f64::from_bits(b), f64::from_bits(z)).to_bits();
        let open = is_nan64(a) || is_nan64(b) || is_nan64(z);
        c.case(&format!("ffma 64 {a:#x} {b:#x} {z:#x}"), open, fold(NirOp::Ffma, 64, &[a, b, z]), want);
    }

    /* fmul_rtz: the double product rounded toward zero; a NaN product is
     * Mesa's 0x7f800001 with its sign (the pinned table and
     * tools/mali/testdata/nir_fold_vectors.txt hold it) */
    for &a in &s32 {
        let b = rng.f32();
        let p = mulsd(cvtss2sd(src32(a)), cvtss2sd(src32(b)));
        let want = if is_nan64(p) { ((p >> 63) as u32) << 31 | 0x7f80_0001 } else { cvtsd2ss_rz(p) };
        c.case(
            &format!("fmul_rtz 32 {a:#x} {b:#x}"),
            false,
            fold(NirOp::FmulRtz, 32, &[a.into(), b.into()]),
            want.into(),
        );
    }

    eprintln!(
        "mali_fold_libc: {} cases compared with the host, {} left out (the host is {}the reference)",
        c.compared,
        c.left_out,
        if c.reference { "" } else { "not " }
    );
    for w in &c.wrong {
        eprintln!("{w}");
    }
    assert!(c.wrong.is_empty(), "the folds differ from the host C library");
}

/// The results the standards leave to the implementation, as measured:
/// "Mesa" is Mesa 26.2.1's `nir_eval_const_opcode` on the reference host,
/// "libm" the reference host's C library called with the same operands.
#[test]
fn the_open_choices_are_the_reference_host_s() {
    #[rustfmt::skip]
    let cases: [(NirOp, u32, &[u64], u64, &str); 17] = [
        /* fma: a NaN factor before a NaN addend, quieted; of two NaN
         * factors, the second argument's of the C library call, which is
         * src1 where Mesa's build calls fma(src0, src1, src2) as written
         * (ffma 32 and 64) and src0 where it swaps them (ffma 16,
         * f16dot2_fadd), issue #25377 */
        (NirOp::Ffma, 64, &[0x7ff8_0001_0000_0000, 0x3ff0_0000_0000_0000, 0x7ff0_0003_0000_0000], 0x7ff8_0001_0000_0000, "Mesa: quiet x, signalling z give x"),
        (NirOp::Ffma, 64, &[0x3ff0_0000_0000_0000, 0x3ff0_0000_0000_0000, 0x7ff0_0003_0000_0000], 0x7ff8_0003_0000_0000, "Mesa: z alone, quieted"),
        (NirOp::Ffma, 32, &[0x3f80_0000, 0x7fc0_0200, 0x7fc0_0300], 0x7fc0_0200, "Mesa: y before z"),
        (NirOp::Ffma, 32, &[0x7fc1_2345, 0xff81_2345, 0x3f80_0000], 0xffc1_2345, "Mesa: two NaN factors give y"),
        (NirOp::Ffma, 64, &[0x7ff8_0000_1234_5678, 0xfff0_0001_2345_6789, 0x3ff0_0000_0000_0000], 0xfff8_0001_2345_6789, "Mesa: two NaN factors give y"),
        (NirOp::Ffma, 16, &[0x7e01, 0x7e02, 0x3c00], 0x7e01, "Mesa: two quiet NaN factors give x"),
        (NirOp::F16dot2Fadd, 32, &[0x7e01, 0x7c02, 0x3f80_0000], 0x7fc0_2000, "Mesa: quiet x, signalling y give x"),
        (NirOp::Ffma, 64, &[0, 0x7ff0_0000_0000_0000, 0x3ff0_0000_0000_0000], 0xfff8_0000_0000_0000, "libm: 0 * inf is the default NaN"),
        (NirOp::Ffma, 64, &[0, 0x7ff0_0000_0000_0000, 0x7ff8_0000_0000_0333], 0x7ff8_0000_0000_0333, "libm: 0 * inf + NaN gives that NaN"),
        /* fmax and fmin: zeros, and a NaN */
        (NirOp::FclampPos, 64, &[0x8000_0000_0000_0000], 0, "Mesa: fmax(-0, +0) is +0"),
        (NirOp::FclampPos, 64, &[0x7ff0_0000_0000_0001], 0x7ff8_0000_0000_0001, "Mesa: fmax(sNaN, 0) is the NaN quieted"),
        (NirOp::FclampPos, 64, &[0x7ff8_0000_1234_5678], 0, "Mesa: fmax(qNaN, 0) is 0"),
        /* frexp of a NaN and an infinity: as it is (quieted), exponent 0 */
        (NirOp::FrexpSig, 64, &[0x7ff0_0000_0000_0789], 0x7ff8_0000_0000_0789, "libm: frexp(sNaN) quiets it"),
        (NirOp::FrexpExp, 64, &[0xfff0_0000_0000_0000], 0, "libm: frexp(-inf) has exponent 0"),
        /* fmul_rtz: a NaN, an overflow */
        (NirOp::FmulRtz, 32, &[0x7fc1_2345, 0], 0x7f80_0001, "Mesa: a NaN is 0x7f800001"),
        (NirOp::FmulRtz, 32, &[0, 0x7f80_0000], 0xff80_0001, "Mesa: 0 * inf is the default NaN, negative"),
        (NirOp::FmulRtz, 32, &[0x7f7f_ffff, 0x4000_0000], 0x7f7f_ffff, "IEEE 754: toward zero, no overflow to inf"),
    ];
    for (op, bits, srcs, want, why) in cases {
        assert_eq!(fold(op, bits, srcs), want, "{} {bits} {srcs:x?}: {why}", op.name());
    }
}
