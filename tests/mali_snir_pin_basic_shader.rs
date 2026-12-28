// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`, issue #11251) on
//! dEQP-GLES2 `functional.fragment_ops.interaction.basic_shader.*` programs:
//! the 88 of the group's 100 random shader pairs that `mali_snir_pin_fragops`
//! does not pin. Each compiles to Mesa's words and is pinned here.
//!
//! The fixtures are `tests/fixtures/mali_snir_pin_basic_shader/<name>.{vert,frag,
//! expect.json}`: each pair verbatim from the DEQP_ES2_PROGRAMS harvest
//! (tools/cts/deps.toml; the program is named in each `.license`), the
//! `expect.json` drawn with `tools/mali/deqp_ref.sh <vert> <frag>
//! tests/fixtures/mali_snir_pin_basic_shader/<name> --instrument shim`.
//! `tests/mali_ref` does the compare.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_pin_basic_shader
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use std::path::PathBuf;

/// Fixture `name` of `tests/fixtures/mali_snir_pin_basic_shader/`.
fn load(name: &str) -> mali_ref::Reference {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mali_snir_pin_basic_shader");
    let read = |ext: &str| {
        let p = dir.join(format!("{name}.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    };
    mali_ref::Reference {
        name: name.to_string(),
        vs: read("vert"),
        fs: read("frag"),
        json: read("expect.json"),
        uniform_values: true,
    }
}

/// The shader NIR path's own verdict on the program: `ok` or its refusal.
fn path_verdict(vs: &str, fs: &str) -> String {
    use yakogl::shaderc::online::mali::snir::{product, PassError};
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 16 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    match product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a) {
        Ok(_) => String::from("ok"),
        Err(PassError::Refused { pass, shape }) => format!("{pass}: {shape}"),
        Err(PassError::Mali(e)) => format!("{e:?}"),
    }
}

/// The shader NIR path takes the program, and through the back end's entry
/// points it is Mesa's words in every region.
fn gives_mesas_words(name: &str) {
    let r = load(name);
    assert_eq!(path_verdict(&r.vs, &r.fs), "ok", "the shader NIR path takes the program");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("the pair is refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "differs from its reference:\n{}", d.join("\n"));
}

#[test]
fn basic_shader_0() {
    gives_mesas_words("basic_shader_0");
}

#[test]
fn basic_shader_2() {
    gives_mesas_words("basic_shader_2");
}

#[test]
fn basic_shader_3() {
    gives_mesas_words("basic_shader_3");
}

#[test]
fn basic_shader_4() {
    gives_mesas_words("basic_shader_4");
}

#[test]
fn basic_shader_5() {
    gives_mesas_words("basic_shader_5");
}

#[test]
fn basic_shader_6() {
    gives_mesas_words("basic_shader_6");
}

#[test]
fn basic_shader_7() {
    gives_mesas_words("basic_shader_7");
}

#[test]
fn basic_shader_8() {
    gives_mesas_words("basic_shader_8");
}

#[test]
fn basic_shader_10() {
    gives_mesas_words("basic_shader_10");
}

#[test]
fn basic_shader_11() {
    gives_mesas_words("basic_shader_11");
}

#[test]
fn basic_shader_12() {
    gives_mesas_words("basic_shader_12");
}

#[test]
fn basic_shader_13() {
    gives_mesas_words("basic_shader_13");
}

#[test]
fn basic_shader_14() {
    gives_mesas_words("basic_shader_14");
}

#[test]
fn basic_shader_15() {
    gives_mesas_words("basic_shader_15");
}

#[test]
fn basic_shader_16() {
    gives_mesas_words("basic_shader_16");
}

#[test]
fn basic_shader_18() {
    gives_mesas_words("basic_shader_18");
}

#[test]
fn basic_shader_19() {
    gives_mesas_words("basic_shader_19");
}

#[test]
fn basic_shader_20() {
    gives_mesas_words("basic_shader_20");
}

#[test]
fn basic_shader_21() {
    gives_mesas_words("basic_shader_21");
}

#[test]
fn basic_shader_22() {
    gives_mesas_words("basic_shader_22");
}

#[test]
fn basic_shader_23() {
    gives_mesas_words("basic_shader_23");
}

#[test]
fn basic_shader_24() {
    gives_mesas_words("basic_shader_24");
}

#[test]
fn basic_shader_26() {
    gives_mesas_words("basic_shader_26");
}

#[test]
fn basic_shader_27() {
    gives_mesas_words("basic_shader_27");
}

#[test]
fn basic_shader_28() {
    gives_mesas_words("basic_shader_28");
}

#[test]
fn basic_shader_29() {
    gives_mesas_words("basic_shader_29");
}

#[test]
fn basic_shader_30() {
    gives_mesas_words("basic_shader_30");
}

#[test]
fn basic_shader_31() {
    gives_mesas_words("basic_shader_31");
}

#[test]
fn basic_shader_32() {
    gives_mesas_words("basic_shader_32");
}

#[test]
fn basic_shader_34() {
    gives_mesas_words("basic_shader_34");
}

#[test]
fn basic_shader_35() {
    gives_mesas_words("basic_shader_35");
}

#[test]
fn basic_shader_36() {
    gives_mesas_words("basic_shader_36");
}

#[test]
fn basic_shader_37() {
    gives_mesas_words("basic_shader_37");
}

#[test]
fn basic_shader_38() {
    gives_mesas_words("basic_shader_38");
}

#[test]
fn basic_shader_39() {
    gives_mesas_words("basic_shader_39");
}

#[test]
fn basic_shader_40() {
    gives_mesas_words("basic_shader_40");
}

#[test]
fn basic_shader_42() {
    gives_mesas_words("basic_shader_42");
}

#[test]
fn basic_shader_43() {
    gives_mesas_words("basic_shader_43");
}

#[test]
fn basic_shader_44() {
    gives_mesas_words("basic_shader_44");
}

#[test]
fn basic_shader_45() {
    gives_mesas_words("basic_shader_45");
}

#[test]
fn basic_shader_46() {
    gives_mesas_words("basic_shader_46");
}

#[test]
fn basic_shader_47() {
    gives_mesas_words("basic_shader_47");
}

#[test]
fn basic_shader_48() {
    gives_mesas_words("basic_shader_48");
}

#[test]
fn basic_shader_50() {
    gives_mesas_words("basic_shader_50");
}

#[test]
fn basic_shader_51() {
    gives_mesas_words("basic_shader_51");
}

#[test]
fn basic_shader_52() {
    gives_mesas_words("basic_shader_52");
}

#[test]
fn basic_shader_53() {
    gives_mesas_words("basic_shader_53");
}

#[test]
fn basic_shader_54() {
    gives_mesas_words("basic_shader_54");
}

#[test]
fn basic_shader_55() {
    gives_mesas_words("basic_shader_55");
}

#[test]
fn basic_shader_56() {
    gives_mesas_words("basic_shader_56");
}

#[test]
fn basic_shader_58() {
    gives_mesas_words("basic_shader_58");
}

#[test]
fn basic_shader_59() {
    gives_mesas_words("basic_shader_59");
}

#[test]
fn basic_shader_60() {
    gives_mesas_words("basic_shader_60");
}

#[test]
fn basic_shader_61() {
    gives_mesas_words("basic_shader_61");
}

#[test]
fn basic_shader_62() {
    gives_mesas_words("basic_shader_62");
}

#[test]
fn basic_shader_63() {
    gives_mesas_words("basic_shader_63");
}

#[test]
fn basic_shader_64() {
    gives_mesas_words("basic_shader_64");
}

#[test]
fn basic_shader_66() {
    gives_mesas_words("basic_shader_66");
}

#[test]
fn basic_shader_67() {
    gives_mesas_words("basic_shader_67");
}

#[test]
fn basic_shader_68() {
    gives_mesas_words("basic_shader_68");
}

#[test]
fn basic_shader_69() {
    gives_mesas_words("basic_shader_69");
}

#[test]
fn basic_shader_70() {
    gives_mesas_words("basic_shader_70");
}

#[test]
fn basic_shader_71() {
    gives_mesas_words("basic_shader_71");
}

#[test]
fn basic_shader_72() {
    gives_mesas_words("basic_shader_72");
}

#[test]
fn basic_shader_74() {
    gives_mesas_words("basic_shader_74");
}

#[test]
fn basic_shader_75() {
    gives_mesas_words("basic_shader_75");
}

#[test]
fn basic_shader_76() {
    gives_mesas_words("basic_shader_76");
}

#[test]
fn basic_shader_77() {
    gives_mesas_words("basic_shader_77");
}

#[test]
fn basic_shader_78() {
    gives_mesas_words("basic_shader_78");
}

#[test]
fn basic_shader_79() {
    gives_mesas_words("basic_shader_79");
}

#[test]
fn basic_shader_80() {
    gives_mesas_words("basic_shader_80");
}

#[test]
fn basic_shader_81() {
    gives_mesas_words("basic_shader_81");
}

#[test]
fn basic_shader_83() {
    gives_mesas_words("basic_shader_83");
}

#[test]
fn basic_shader_84() {
    gives_mesas_words("basic_shader_84");
}

#[test]
fn basic_shader_85() {
    gives_mesas_words("basic_shader_85");
}

#[test]
fn basic_shader_86() {
    gives_mesas_words("basic_shader_86");
}

#[test]
fn basic_shader_87() {
    gives_mesas_words("basic_shader_87");
}

#[test]
fn basic_shader_88() {
    gives_mesas_words("basic_shader_88");
}

#[test]
fn basic_shader_89() {
    gives_mesas_words("basic_shader_89");
}

#[test]
fn basic_shader_90() {
    gives_mesas_words("basic_shader_90");
}

#[test]
fn basic_shader_92() {
    gives_mesas_words("basic_shader_92");
}

#[test]
fn basic_shader_93() {
    gives_mesas_words("basic_shader_93");
}

#[test]
fn basic_shader_94() {
    gives_mesas_words("basic_shader_94");
}

#[test]
fn basic_shader_95() {
    gives_mesas_words("basic_shader_95");
}

#[test]
fn basic_shader_96() {
    gives_mesas_words("basic_shader_96");
}

#[test]
fn basic_shader_97() {
    gives_mesas_words("basic_shader_97");
}

#[test]
fn basic_shader_98() {
    gives_mesas_words("basic_shader_98");
}

#[test]
fn basic_shader_99() {
    gives_mesas_words("basic_shader_99");
}
