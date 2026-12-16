// scratch, not committed
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;
#[test]
fn sweep() {
    let dir = std::env::var("SWEEP_DIR").unwrap();
    let pat = std::env::var("SWEEP_PAT").unwrap_or_default();
    let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| {
        let p = e.unwrap().path();
        (p.extension().is_some_and(|x| x == "frag")).then(|| p.with_extension(""))
    }).collect();
    names.sort();
    for n in names {
        let f = std::fs::read_to_string(n.with_extension("frag")).unwrap();
        if !pat.is_empty() && !f.contains(&pat) { continue; }
        let Ok(v) = std::fs::read_to_string(n.with_extension("vert")) else { continue };
        let r = match mali_ref::compile_pair(&v, &f) { Ok(p) => { use std::hash::{Hash,Hasher}; let mut h = std::collections::hash_map::DefaultHasher::new(); p.vs.code.hash(&mut h); p.fs.code.hash(&mut h); format!("ok {:016x}", h.finish()) }, Err(e) => e.lines().next().unwrap_or("").to_string() };
        println!("SWEEP {} => {}", n.file_name().unwrap().to_string_lossy(), r);
    }
}
