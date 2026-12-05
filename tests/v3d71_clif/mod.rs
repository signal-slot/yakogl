// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.

//! The Mesa 7.1 CLIF reader and the Texture Shader State field lookup shared
//! by tests/v3d71_cube.rs and tests/v3d71_gl_cube.rs (a directory module, so
//! cargo does not build it as a test of its own).

#![allow(dead_code)]

use std::collections::HashMap;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

pub fn read(rel: &str) -> String {
    std::fs::read_to_string(format!("{ROOT}/{rel}")).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

pub fn hexs(s: &str) -> u32 {
    u32::from_str_radix(s.trim_start_matches("0x"), 16).unwrap()
}

/// `name_0xBASE+0xOFF` -> BASE + OFF
pub fn at(s: &str) -> u32 {
    let (nb, off) = s.split_once('+').unwrap();
    hexs(nb.rsplit_once("_0x").unwrap().1) + hexs(off)
}

pub struct Job {
    pub mem: HashMap<u32, u32>,
    /// the fragment uniform streams (P0, P1 of sampler 0)
    pub streams: Vec<Vec<u32>>,
}

/// The jobs of a Mesa clif: the binary words of each job's buffers and its
/// fragment uniform streams (as tools/v3d/pi5/src/texstate71.py reads them).
pub fn jobs(clif: &str) -> Vec<Job> {
    let mut out = Vec::new();
    let mut mem: HashMap<u32, u32> = HashMap::new();
    let mut recs: Vec<u32> = Vec::new();
    let mut unif: Vec<u32> = Vec::new();
    let mut addr: Option<u32> = None;
    let finish = |mem: HashMap<u32, u32>, recs: Vec<u32>, unif: Vec<u32>| {
        let mut streams = Vec::new();
        for fs in recs {
            let end = unif.iter().copied().filter(|&a| a > fs).min();
            let mut s = Vec::new();
            let mut a = fs;
            while let Some(&w) = mem.get(&a) {
                if end.is_some_and(|e| a >= e) {
                    break;
                }
                s.push(w);
                a += 4;
            }
            streams.push(s);
        }
        Job { mem, streams }
    };
    for raw in clif.lines() {
        let Some(l) = raw.strip_prefix("MESA: info: ") else { continue };
        if l == "@wait_render_all_cores" {
            out.push(finish(std::mem::take(&mut mem), std::mem::take(&mut recs), std::mem::take(&mut unif)));
            continue;
        }
        if let Some(r) = l.strip_prefix("@format binary /* [") {
            addr = Some(at(r.split(']').next().unwrap()));
            continue;
        }
        if let Some(r) = l.strip_prefix("@format blank ") {
            if let Some(inner) = r.split('[').nth(1) {
                let inner = inner.split(']').next().unwrap();
                let (lo, hi) = inner.split_once("..").unwrap();
                let (lo, hi) = (at(lo), at(&format!("{}+{hi}", inner.split('+').next().unwrap())));
                let mut a = lo & !3;
                while a <= hi {
                    mem.entry(a).or_insert(0);
                    a += 4;
                }
            }
            addr = None;
            continue;
        }
        if l.starts_with('@') {
            addr = None;
            continue;
        }
        let t = l.trim();
        if let Some(a) = addr.as_mut() {
            if t.starts_with("0x") && t.split_whitespace().all(|w| w.len() == 10 && w.starts_with("0x")) {
                for w in t.split_whitespace() {
                    mem.insert(*a, hexs(w));
                    *a += 4;
                }
                continue;
            }
        }
        if let Some(p) = t.find("Shader Uniforms Address: */ [") {
            let kind = t[..p].trim_start_matches("/*").trim();
            let a = hexs(t.rsplit("/* 0x").next().unwrap().split(' ').next().unwrap());
            unif.push(a);
            if kind.ends_with("Fragment") {
                recs.push(a);
            }
        }
    }
    out
}

/// One draw of the reference: its texture and sampler records and its memory.
pub struct Draw {
    pub tex: [u32; 6],
    pub smp: [u32; 6],
    pub mem: HashMap<u32, u32>,
}

/// The draws of Mesa's gl_cube reference.
pub fn draws() -> Vec<Draw> {
    draws_from("tools/v3d/pi5/gl_cube.clif")
}

/// The draws of a Mesa 7.1 CLIF reference (path from the repository root):
/// one per fragment uniform stream (P0, P1) of each job.
pub fn draws_from(file: &str) -> Vec<Draw> {
    let mut v = Vec::new();
    for job in jobs(&read(file)) {
        for s in &job.streams {
            assert_eq!(s.len(), 2, "the stream is P0, P1");
            let (ta, sa) = (s[0] & !0xf, s[1] & !7);
            v.push(Draw {
                tex: std::array::from_fn(|k| job.mem[&(ta + 4 * k as u32)]),
                smp: std::array::from_fn(|k| job.mem[&(sa + 4 * k as u32)]),
                mem: job.mem.clone(),
            });
        }
    }
    v
}

/// Bits `start..start + size` (size <= 32) of a record's words.
pub fn bits(w: &[u32], start: u32, size: u32) -> u32 {
    (0..size).fold(0, |v, k| {
        let b = start + k;
        v | ((w[(b / 32) as usize] >> (b % 32)) & 1) << k
    })
}

/// (start, size) of a field of the 7.1 "Texture Shader State" struct.
pub fn tex_field(xml: &str, name: &str) -> (u32, u32) {
    let open = "<struct name=\"Texture Shader State\"";
    let mut from = 0;
    while let Some(i) = xml[from..].find(open) {
        let s = from + i;
        let e = s + xml[s..].find("</struct>").unwrap();
        let block = &xml[s..e];
        if block[..block.find('>').unwrap()].contains("min_ver=\"71\"") {
            let key = format!("<field name=\"{name}\" ");
            let i = block.find(&key).unwrap_or_else(|| panic!("no field {name}"));
            let line = &block[i..i + block[i..].find('>').unwrap()];
            let num = |attr: &str| -> u32 {
                let k = format!("{attr}=\"");
                let j = line.find(&k).unwrap() + k.len();
                line[j..j + line[j..].find('"').unwrap()].parse().unwrap()
            };
            return (num("start"), num("size"));
        }
        from = e;
    }
    panic!("no 7.1 Texture Shader State");
}
