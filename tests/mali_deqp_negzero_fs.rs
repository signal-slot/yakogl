#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;
#[test]
fn probe() {
    for n in ["deqp_constres_nzb_allfeat_fragment_5", "deqp_negzero_fs_allfeat_fragment_85"] {
        let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
        let vs = std::fs::read_to_string(d.join(format!("{n}.vert"))).unwrap();
        let fs = std::fs::read_to_string(d.join(format!("{n}.frag"))).unwrap();
        match mali_ref::compile_pair(&vs, &fs) { Ok(_) => println!("{n}: compiles"), Err(e) => println!("{n}: {e}") }
    }
}
