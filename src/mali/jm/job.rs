// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The job chain of a job-manager frame: `struct pan_jc` and
//! `pan_jc_add_job` (Mesa 26.2.1 src/panfrost/lib/pan_jc.h:93-212) for
//! arch 6 and later (no Midgard write-value job, no injection). Jobs run in
//! the order their dependencies allow; a header's `Next` only lists them.
//!
//! This is the chain of tools/mali/panfrost/src/frame.rs (branch
//! work/zero2w-first-triangle), whose frame passed on the board, over the
//! back end's arena.

use super::super::arena::{Arena, Block};
use super::super::frame::FrameError;
use super::super::genxml::v7::{JobHeader, JobType};

/// `job_uses_tiling` (pan_jc.h:113-127) for arch 7: the tiler and the
/// indexed-vertex (IDVS) job.
pub fn job_uses_tiling(t: JobType) -> bool {
    t == JobType::INDEXED_VERTEX || t == JobType::TILER
}

/// One job chain.
#[derive(Clone, Copy, Debug, Default)]
pub struct Chain {
    /// The first job's address, the chain head the kick takes; 0 while
    /// empty.
    pub first_job: u64,
    /// `job_index`: the last index given out (indices start at 1).
    pub job_index: u16,
    /// `tiler_dep`: the index of the last tiling job, which the next one
    /// waits for (the tiler is not re-entrant, pan_jc.h:93-98).
    pub tiler_dep: u16,
    prev_job: Option<Block>,
}

impl Chain {
    /// Packs the header of the job in `job` (its other sections are
    /// written already, or later), links the previous job's `Next` to it
    /// and returns the job's index (`pan_jc_add_job`, pan_jc.h:149-212).
    /// `local_dep` is the index this job waits for (0: none).
    pub fn add_job(
        &mut self,
        arena: &mut Arena,
        job: Block,
        job_type: JobType,
        barrier: bool,
        local_dep: u16,
    ) -> Result<u16, FrameError> {
        let global_dep = if job_uses_tiling(job_type) { self.tiler_dep } else { 0 };
        self.job_index += 1;
        let index = self.job_index;
        let header = JobHeader {
            type_: job_type,
            barrier,
            index: u32::from(index),
            dependency_1: u32::from(local_dep),
            dependency_2: u32::from(global_dep),
            ..JobHeader::default()
        };
        arena.write(job, 0, &header.pack()?)?;
        if job_uses_tiling(job_type) {
            self.tiler_dep = index;
        }
        match self.prev_job {
            /* pan_jc.h:193-200: the previous header's `Next`, words 6-7 */
            Some(prev) => arena.write(prev, 24, &job.gpu.to_le_bytes())?,
            None => self.first_job = job.gpu,
        }
        self.prev_job = Some(job);
        Ok(index)
    }
}
