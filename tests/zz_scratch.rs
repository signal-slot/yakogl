// scratch, not committed
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
#[allow(dead_code)]
mod mali_ref;

#[test]
fn programs() {
    let dir = std::env::var("PROG_DIR").unwrap();
    let list = std::env::var("PROG_LIST").unwrap();
    for line in std::fs::read_to_string(list).unwrap().lines() {
        let mut it = line.split_whitespace();
        let (id, case) = (it.next().unwrap(), it.next().unwrap_or(""));
        let vs = std::fs::read_to_string(format!("{dir}/{id}.vert")).unwrap();
        let fs = std::fs::read_to_string(format!("{dir}/{id}.frag")).unwrap();
        let r = std::panic::catch_unwind(|| mali_ref::compile_pair(&vs, &fs));
        match r {
            Ok(Ok(_)) => println!("OK\t{id}\t{case}"),
            Ok(Err(e)) => println!("REF\t{id}\t{case}\t{e}"),
            Err(_) => println!("PANIC\t{id}\t{case}"),
        }
    }
}

#[test]
fn refs() {
    let list = std::env::var("REF_LIST").unwrap();
    for name in list.split(',') {
        match std::panic::catch_unwind(|| mali_ref::outcome(name)) {
            Ok(Ok(d)) if d.is_empty() => println!("EQUAL\t{name}"),
            Ok(Ok(d)) => println!("DIFF\t{name}\t{}", d.join("\n\t")),
            Ok(Err(e)) => println!("REF\t{name}\t{e}"),
            Err(_) => println!("PANIC\t{name}"),
        }
    }
}

#[test]
fn tmpref() {
    let dir = std::env::var("REF_DIR").unwrap();
    for name in std::env::var("REF_LIST").unwrap().split(',') {
        let read = |ext: &str| std::fs::read_to_string(format!("{dir}/{name}.{ext}")).unwrap();
        let r = mali_ref::Reference { name: name.to_string(), vs: read("vert"), fs: read("frag"), json: read("expect.json"), uniform_values: true };
        match std::panic::catch_unwind(|| mali_ref::compile_pair(&r.vs, &r.fs).map(|p| mali_ref::differences(&r, &p))) {
            Ok(Ok(d)) if d.is_empty() => println!("EQUAL\t{name}"),
            Ok(Ok(d)) => println!("DIFF\t{name}\t{}", d.join("\n\t")),
            Ok(Err(e)) => println!("REF\t{name}\t{e}"),
            Err(_) => println!("PANIC\t{name}"),
        }
    }
}

#[test]
fn allrefs() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| dir.join(format!("{n}.vert")).is_file() && dir.join(format!("{n}.frag")).is_file())
        .collect();
    names.sort();
    let mut out = String::new();
    for name in &names {
        let res = std::panic::catch_unwind(|| {
            let mut r = mali_ref::Reference::load(name);
            r.uniform_values = name.starts_with("deqp_");
            mali_ref::compile_pair(&r.vs, &r.fs).map(|p| mali_ref::differences(&r, &p))
        });
        let line = match res {
            Ok(Ok(d)) if d.is_empty() => format!("EQUAL\t{name}"),
            Ok(Ok(d)) => format!("DIFF\t{name}\t{}", d[0].lines().next().unwrap_or("")),
            Ok(Err(e)) => format!("REF\t{name}\t{}", e.lines().next().unwrap_or("")),
            Err(_) => format!("PANIC\t{name}"),
        };
        out.push_str(&line);
        out.push('\n');
    }
    std::fs::write(std::env::var("ALL_OUT").unwrap(), out).unwrap();
}
