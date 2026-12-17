// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A name the GL core keeps whole on the C heap, beside a fixed C name field
//! that holds only its first 31 bytes (issue #29187).
//!
//! glBindAttribLocation's names (`GlAttribBind::name`), a relinked
//! program's active attributes (`ShcAttribBinding::name`) and the inputs a
//! vertex shader gives `layout(location)` are kept in 32-byte fields. A
//! field keeps the last byte for the NUL (`util::set_name`), so a name of
//! 31 bytes or more does not fit it whole: such a name is kept here too,
//! and every comparison and query reads the whole name, never the field.
//! GLSL ES 1.00 sets no limit on a name, GLSL ES 3.00 one of 1,024
//! characters (section 3.8).

use crate::util;

/// A heap copy of a name (`util::malloc`): a `u32` length, then the bytes.
/// [`HeapName::NONE`] holds none. The owner frees it ([`HeapName::free`]);
/// a copy of the value is a second view of the same block, not a second
/// block.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HeapName(*mut u8);

impl HeapName {
    pub const NONE: HeapName = HeapName(core::ptr::null_mut());

    /// A copy of `name`; None when the heap has no room.
    pub fn new(name: &[u8]) -> Option<HeapName> {
        let len = u32::try_from(name.len()).ok()?;
        // SAFETY: a plain heap block, freed by `free`.
        let p = unsafe { util::malloc(4 + name.len()) } as *mut u8;
        if p.is_null() {
            return None;
        }
        // SAFETY: `p` holds 4 + name.len() bytes; the length is written
        // unaligned, the bytes after it.
        unsafe {
            p.cast::<[u8; 4]>().write(len.to_le_bytes());
            core::ptr::copy_nonoverlapping(name.as_ptr(), p.add(4), name.len());
        }
        Some(HeapName(p))
    }

    pub fn is_none(&self) -> bool {
        self.0.is_null()
    }

    /// The name; empty for [`HeapName::NONE`].
    pub fn bytes(&self) -> &[u8] {
        if self.0.is_null() {
            return &[];
        }
        // SAFETY: a live block `new` wrote: its length, then that many bytes.
        unsafe {
            let len = u32::from_le_bytes(self.0.cast::<[u8; 4]>().read()) as usize;
            core::slice::from_raw_parts(self.0.add(4), len)
        }
    }

    /// Give the block back; the value is [`HeapName::NONE`] after.
    pub fn free(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a block `new` took from util::malloc, freed once: the
            // pointer is cleared here.
            unsafe { util::free(self.0 as *mut core::ffi::c_void) };
            self.0 = core::ptr::null_mut();
        }
    }
}

/// Whether a 32-byte name field cannot hold `name` whole: it holds 31 bytes
/// and a NUL (`util::set_name`).
pub fn exceeds_field(name: &[u8], field_len: usize) -> bool {
    name.len() + 1 >= field_len
}

/// `name` as a fixed field holds it (the C view) and, when the field cannot
/// hold it whole, a heap copy: Err(()) when the heap has no room.
pub fn keep(field: &mut [core::ffi::c_char], name: &[u8]) -> Result<HeapName, ()> {
    util::set_name(field, name);
    if exceeds_field(name, field.len()) {
        HeapName::new(name).ok_or(())
    } else {
        Ok(HeapName::NONE)
    }
}

/// The whole name of a field kept with [`keep`]: the heap copy when there is
/// one, else the field, which then holds the name whole.
pub fn whole<'a>(field: &'a [core::ffi::c_char], long: &'a HeapName) -> &'a [u8] {
    if long.is_none() {
        util::name_bytes(field)
    } else {
        long.bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_fills_its_field_is_kept_whole_on_the_heap() {
        let mut field = [0 as core::ffi::c_char; 32];
        let short = keep(&mut field, &[b'a'; 30]).expect("heap");
        assert!(short.is_none(), "30 bytes fit the field whole");
        assert_eq!(whole(&field, &short), &[b'a'; 30][..]);
        let name = [b'b'; 40];
        let mut long = keep(&mut field, &name).expect("heap");
        assert_eq!(util::name_bytes(&field).len(), 31, "the field keeps 31 bytes");
        assert_eq!(whole(&field, &long), &name[..], "the heap copy is whole");
        long.free();
        assert!(long.is_none());
    }
}
