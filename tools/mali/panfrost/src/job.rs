// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The job-manager descriptors `pf_probe` hand-packs: the Job Header and the
//! Write Value job of Mesa 26.2.1's `src/panfrost/genxml/v7.xml` (MIT; read
//! from the release tarball, not vendored). No descriptor generator is used:
//! each field's word and bit are written out below with the XML line that
//! places it, and the host test pins the bytes against Mesa's own packer
//! (job_ref.c, job_ref.sh, job_ref.expected).
//!
//! The words below are 32-bit, little-endian, numbered as genxml numbers
//! them (`start="w:b"` is bit `b` of word `w`).

/// `enum Job Type` (v7.xml:37-49): the one value this crate packs.
pub const JOB_TYPE_WRITE_VALUE: u32 = 2;

/// `enum Write Value Type` (v7.xml:1368-1376).
pub const WRITE_VALUE_TYPE_IMMEDIATE_64: u32 = 7;

/// `MALI_JOB_HEADER_LENGTH`: the header is eight words (v7.xml:1334-1350).
pub const JOB_HEADER_BYTES: usize = 32;
/// `aggregate Write Value Job` (v7.xml:1396-1399): the header at 0, the
/// payload at 32; the payload's last field ends at word 5 of the payload,
/// so the job is 56 bytes. The aggregate is 64-byte aligned.
pub const WRITE_VALUE_JOB_BYTES: usize = 56;
pub const JOB_ALIGN: u64 = 64;

/// `struct Job Header` (v7.xml:1334-1350): the fields a job chain sets. The
/// GPU writes `Exception Status`, `First Incomplete Task` and `Fault
/// Pointer` (words 0-3); they are packed as zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobHeader {
    /// `Type`, 7 bits at 4:1.
    pub job_type: u32,
    /// `Barrier`, 4:8.
    pub barrier: bool,
    /// `Index`, 16 bits at 4:16: the job's number in its chain, which the
    /// dependency fields of later jobs name. Mesa numbers from 1
    /// (`pan_jc_add_job`, src/panfrost/lib/pan_jc.h:158: `++jc->job_index`).
    pub index: u16,
    /// `Dependency 1`, 16 bits at 5:0; `Dependency 2`, 16 bits at 5:16.
    pub dependency_1: u16,
    pub dependency_2: u16,
    /// `Next`, 64 bits at 6:0: the next job's GPU address, 0 to end.
    pub next: u64,
}

impl JobHeader {
    /// The header's eight words.
    pub fn pack(&self) -> [u32; 8] {
        let mut w = [0u32; 8];
        // 4:0 `Is 64b`, default true (v7.xml:1338); 4:1 `Type`, 7 bits
        // (v7.xml:1339); 4:8 `Barrier` (v7.xml:1340); 4:16 `Index`
        // (v7.xml:1346). `Invalidate Cache` 4:9, `Suppress Prefetch` 4:11,
        // `Enable Texture Mapper` 4:12 and the two `Relax Dependency` bits
        // 4:14, 4:15 stay 0.
        w[4] = 1 | ((self.job_type & 0x7f) << 1) | (u32::from(self.barrier) << 8) | (u32::from(self.index) << 16);
        // 5:0 `Dependency 1`, 5:16 `Dependency 2` (v7.xml:1347-1348).
        w[5] = u32::from(self.dependency_1) | (u32::from(self.dependency_2) << 16);
        // 6:0 `Next`, 64 bits (v7.xml:1349).
        w[6] = self.next as u32;
        w[7] = (self.next >> 32) as u32;
        w
    }
}

/// `aggregate Write Value Job` (v7.xml:1396-1399) with `struct Write Value
/// Job Payload` (v7.xml:1378-1382), Immediate 64 form: the GPU stores
/// `value` at `address`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteValueJob {
    pub index: u16,
    pub dependency_1: u16,
    pub dependency_2: u16,
    pub next: u64,
    /// Where the value goes: 8-byte aligned (Immediate 64).
    pub address: u64,
    pub value: u64,
}

impl WriteValueJob {
    /// The job's 56 bytes.
    pub fn pack(&self) -> [u8; WRITE_VALUE_JOB_BYTES] {
        let mut w = [0u32; WRITE_VALUE_JOB_BYTES / 4];
        let h = JobHeader {
            job_type: JOB_TYPE_WRITE_VALUE,
            barrier: false,
            index: self.index,
            dependency_1: self.dependency_1,
            dependency_2: self.dependency_2,
            next: self.next,
        }
        .pack();
        w[..8].copy_from_slice(&h);
        // The payload section at byte 32 = word 8 (v7.xml:1398).
        let p = 8;
        // payload 0:0 `Address`, 64 bits (v7.xml:1379).
        w[p] = self.address as u32;
        w[p + 1] = (self.address >> 32) as u32;
        // payload 2:0 `Type`, 32 bits (v7.xml:1380). Word 3 is unused.
        w[p + 2] = WRITE_VALUE_TYPE_IMMEDIATE_64;
        // payload 4:0 `Immediate Value`, 64 bits (v7.xml:1381).
        w[p + 4] = self.value as u32;
        w[p + 5] = (self.value >> 32) as u32;
        let mut out = [0u8; WRITE_VALUE_JOB_BYTES];
        for (o, v) in out.as_chunks_mut::<4>().0.iter_mut().zip(w) {
            *o = v.to_le_bytes();
        }
        out
    }
}

/// The words the GPU writes back into a finished job's header: `Exception
/// Status` (0:0) and `First Incomplete Task` (1:0), raw.
pub fn header_status(job: &[u8]) -> (u32, u32) {
    let w = |i: usize| u32::from_le_bytes(job[4 * i..4 * i + 4].try_into().expect("four bytes"));
    (w(0), w(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// job_ref.expected: Mesa 26.2.1's packer (gen_pack.py on v7.xml) for
    /// the cases job_ref.c packs (job_ref.sh rebuilds it).
    const REF: &str = include_str!("../job_ref.expected");

    fn mesa(case: &str) -> Vec<u8> {
        let line = REF
            .lines()
            .find_map(|l| l.strip_prefix(&format!("case {case} ")))
            .unwrap_or_else(|| panic!("job_ref.expected has no case {case}"));
        (0..line.len()).step_by(2).map(|i| u8::from_str_radix(&line[i..i + 2], 16).expect("hex")).collect()
    }

    #[test]
    fn write_value_job_is_mesas_bytes() {
        // job_ref.c's case `wv`: index 1, no dependency, no next; the
        // address above 4 GiB and the value with every byte different, so a
        // swapped or truncated half shows.
        let j = WriteValueJob {
            index: 1,
            dependency_1: 0,
            dependency_2: 0,
            next: 0,
            address: 0x0000_0001_0234_5640,
            value: 0x5941_4b4f_474c_0731,
        };
        assert_eq!(j.pack().to_vec(), mesa("wv"));
    }

    #[test]
    fn chained_write_value_job_is_mesas_bytes() {
        // job_ref.c's case `wv_chain`: index 2 after job 1, a barrier-free
        // dependency on it and a next pointer, every field nonzero.
        let j = WriteValueJob {
            index: 2,
            dependency_1: 1,
            dependency_2: 0x1234,
            next: 0x0000_00ab_cdef_0040,
            address: 0x0000_0000_fedc_ba98,
            value: 0x0123_4567_89ab_cdef,
        };
        assert_eq!(j.pack().to_vec(), mesa("wv_chain"));
    }

    #[test]
    fn header_alone_is_mesas_bytes() {
        // job_ref.c's case `hdr`: a header with the barrier set.
        let h = JobHeader {
            job_type: JOB_TYPE_WRITE_VALUE,
            barrier: true,
            index: 0xbeef,
            dependency_1: 3,
            dependency_2: 4,
            next: 0x0000_7fff_0000_1000,
        };
        let bytes: Vec<u8> = h.pack().iter().flat_map(|w| w.to_le_bytes()).collect();
        assert_eq!(bytes, mesa("hdr"));
        assert_eq!(bytes.len(), JOB_HEADER_BYTES);
    }

    #[test]
    fn status_words_read_back() {
        let mut b = [0u8; WRITE_VALUE_JOB_BYTES];
        b[0] = 1;
        b[4..8].copy_from_slice(&0x55u32.to_le_bytes());
        assert_eq!(header_status(&b), (1, 0x55));
    }
}
