// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! layout(location) scan.

use super::*;

fn scan(src: &str) -> std::vec::Vec<(String, u8)> {
    let c = CString::new(src).unwrap();
    let e = ExplicitAttribs::scan(c.as_ptr());
    (0..e.count).map(|i| (String::from_utf8_lossy(e.name(i)).into_owned(), e.location[i])).collect()
}

#[test]
fn scan_reads_qualified_inputs_of_an_es300_source() {
    if crate::REPORT_ES2 {
        return;
    }
    let src = "#version 300 es\n\
        // layout(location = 9) in vec4 hidden;\n\
        /* layout(location = 8) in vec4 hidden2; */\n\
        layout(location = 3) in highp vec4 a_0;\n\
        layout (location=0) in mat3 m;\n\
        layout(location = 2, component = 0) flat in ivec2 i_0;\n\
        in vec4 plain;\n\
        layout(location = 1) out vec4 not_an_input;\n";
    assert_eq!(scan(src), [("a_0".into(), 3), ("m".into(), 0), ("i_0".into(), 2)]);
}

#[test]
fn scan_reads_nothing_from_other_versions() {
    let q = "layout(location = 1) in vec4 a;\n";
    assert!(scan(&format!("#version 450\n{q}")).is_empty());
    assert!(scan(&format!("#version 100\n{q}")).is_empty());
    assert!(scan(q).is_empty());
}

/// With the in-process preprocessor the scan reads what it keeps: the
/// live group of a conditional, and a location a macro writes.
#[test]
#[cfg(feature = "shaderc-online")]
fn scan_reads_the_preprocessed_source() {
    if crate::REPORT_ES2 {
        return;
    }
    let src = "#version 300 es\n\
        #define LOC 6\n\
        #ifdef NOT_DEFINED\n\
        layout(location = 1) in vec4 a_0;\n\
        #else\n\
        layout(location = 2) in vec4 a_0;\n\
        #endif\n\
        layout(location = LOC) in vec4 a_1;\n";
    assert_eq!(scan(src), [("a_0".into(), 2), ("a_1".into(), 6)]);
}

/// The fragment output check reads the live group only: one location in
/// each alternative group passes, two in the live one fail.
#[test]
#[cfg(feature = "shaderc-online")]
fn output_check_reads_the_live_group() {
    if crate::REPORT_ES2 {
        return;
    }
    let check = |outs: &str| {
        let src =
            CString::new(format!("#version 300 es\nprecision mediump float;\n{outs}\nvoid main() {{}}\n")).unwrap();
        let mut log = [0u8; INFO_LOG_SIZE];
        let r = check_fragment_output_locations(src.as_ptr(), &mut log);
        (r, String::from_utf8_lossy(log_text(&log)).into_owned())
    };
    let alternatives = "#ifdef DUAL_SOURCE_BLENDING\n\
        layout(location=0,index=0) out vec4 c;layout(location=0,index=1) out vec4 c1;\n\
        #else\n\
        layout(location=0) out vec4 c;\n\
        #endif";
    assert_eq!(check(alternatives).0, Ok(()));
    let (r, log) = check("#if 1\nlayout(location = 0) out vec4 a;\nlayout(location = 0) out vec4 b;\n#endif");
    assert_eq!(r, Err(()));
    assert_eq!(log, "link error: fragment outputs at location 0 and 0 overlap: one location, two outputs");
}
