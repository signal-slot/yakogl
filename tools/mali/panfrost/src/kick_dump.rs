// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A kick's frame printed as it is submitted, for a board run that faults
//! (`PF_KICK_DUMP`): the chains walked by [`crate::jm_walk`] (every field of
//! every descriptor the jobs reach, an address as the path that first named
//! it) and then every byte range the walk read, in hex at its GPU address,
//! so a fault pointer or a kernel line's address can be found in it. The
//! panfrost OSAL ([`crate::osal`]) and the G31 mock ([`crate::mock_g31`])
//! both print it before the kick reaches the GPU (the mock: in place of
//! it).
//!
//! `PF_KICK_DUMP=all` dumps every kick, `PF_KICK_DUMP=14,15` the kicks of
//! those numbers (the OSAL's count from 1, as `pf_gltest: job fault: kick
//! N` names them). Each line starts `pf_kick N: `.

use yakogl::osal::mali::OsalMaliJobKick;

use crate::jm_walk::{walk, Memory};

/// Whether kick `n` (from 1) is to be dumped.
pub fn wanted(n: i64) -> bool {
    match std::env::var("PF_KICK_DUMP") {
        Ok(v) => v == "all" || v.split(',').any(|w| w.trim().parse::<i64>().ok() == Some(n)),
        Err(_) => false,
    }
}

/// The kick `n`'s chains in `mem`, walked, then its bytes.
pub fn print(n: i64, k: &OsalMaliJobKick, mem: &Memory) {
    println!("pf_kick {n}: vertex/tiler {:#x} fragment {:#x}", k.vertex_tiler, k.fragment);
    let heads: Vec<(u64, &Memory)> =
        [k.vertex_tiler, k.fragment].into_iter().filter(|&h| h != 0).map(|h| (h, mem)).collect();
    for l in walk(&heads) {
        println!("pf_kick {n}: {l}");
    }
    for (at, len) in mem.touched() {
        let Some(b) = mem.read(at, len) else { continue };
        for (i, row) in b.chunks(16).enumerate() {
            let hex: Vec<String> = row.iter().map(|x| format!("{x:02x}")).collect();
            println!("pf_kick {n}: mem {:#x} {}", at + 16 * i as u64, hex.join(" "));
        }
    }
}
