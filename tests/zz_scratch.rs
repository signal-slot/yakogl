// scratch, never committed
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
#![allow(dead_code)]
mod mali_ref;
use yakogl::shaderc::online::mali::isa;
fn reference_words(json: &str) -> Vec<u64> {
    let at = json.find("\"fs.fragment\":").expect("the fragment region");
    let r = &json[at..];
    let r = &r[r.find("\"words\":").expect("its words")..];
    let (open, close) = (r.find('[').expect("a list"), r.find(']').expect("its end"));
    r[open + 1..close].split(',').filter_map(|x| u64::from_str_radix(x.trim().trim_matches('"'), 16).ok()).collect()
}
fn dis(w: u64) -> String { let mut t = String::new(); isa::describe_word(w, &mut t).unwrap(); t }
#[test]
fn show() {
    let name = std::env::var("N").unwrap();
    let r = mali_ref::Reference::load(&name);
    let theirs = reference_words(&r.json);
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(pair) => {
            let ours = pair.fs.code.clone();
            for i in 0..ours.len().max(theirs.len()) {
                let a = ours.get(i).map(|&w| dis(w)).unwrap_or_default();
                let b = theirs.get(i).map(|&w| dis(w)).unwrap_or_default();
                println!("{i:3} {} {a:58} | {b}", if a == b { ' ' } else { '*' });
            }
            for d in mali_ref::differences(&r, &pair) { println!("DIFF {}", d.lines().take(3).collect::<Vec<_>>().join(" / ")); }
        }
        Err(e) => {
            println!("REFUSED {e}");
            for (i, &w) in theirs.iter().enumerate() { println!("{i:3} {}", dis(w)); }
        }
    }
}
