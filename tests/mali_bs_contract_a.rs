#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;
#[test]
fn probe() {
    for id in ["85ef42e088bbde61", "530972205b12770e"] {
        let vs = std::fs::read_to_string(format!("/home/orion/connected-deps/deqp-es2-programs-da11eb6b/programs/{id}.vert")).unwrap();
        let fs = std::fs::read_to_string(format!("/home/orion/connected-deps/deqp-es2-programs-da11eb6b/programs/{id}.frag")).unwrap();
        match mali_ref::compile_pair(&vs, &fs) {
            Ok(_) => println!("{id}: ok"),
            Err(e) => println!("{id}: {e}"),
        }
    }
}
