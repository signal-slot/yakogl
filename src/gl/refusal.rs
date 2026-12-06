// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The console line of a compile or a link the library refused.
//!
//! A compile or a link fails for one of two reasons. The shader or the
//! program is wrong: a GL compile or link error, which the back end answers
//! with `-EINVAL` and the GL front end with its own `link error: ...` text.
//! Or it is valid and the library cannot build it: a refusal, which the back
//! end answers with any other errno (`-ENOTSUP` not implemented, `-ENOMEM`
//! or `-ENOSPC` no room, `-ENOENT` not in the offline table). The info log
//! says why in words either way; only the errno tells the two apart, and the
//! words of a refusal need not say "refused" (#25312: "a Mali link whose
//! stages place a varying at different offsets is not lowered yet").
//!
//! Every refusal, of a compile or of a link, on every back end, goes to the
//! console through [`log_refusal`], in one form:
//!
//! ```text
//! yakogl-refusal: compile errno=<n> shader=<name> stage=<vertex|fragment> bytes=<n>: <info log>
//! yakogl-refusal: link errno=<n> program=<name>: <info log>
//! ```
//!
//! Before its first compile or link line (a refusal's, or an error's), an
//! image says that it prints refusals in this form, once (per log epoch:
//! once per boot on a board; a compile or link that works prints nothing):
//!
//! ```text
//! yakogl-refusal: form=1
//! ```
//!
//! ([`announce_form`]), so a reader tells a console of this library from one
//! of an image built before the form by the console alone, even when nothing
//! was refused. The line has no `compile` or `link` word: it is no refusal.
//!
//! The prefix is printed by this module only, and the fields come before
//! the text, so a line cut at the console's line length keeps them. A
//! newline in the info log is written as `\n`: the text cannot start a line
//! of its own. A compile or link error keeps its own line,
//! `glCompileShader(<name>): <log> [<stage> stage, <n> bytes]` or
//! `glLinkProgram(<name>): <log>`, which a reader of refusals does not take.

use core::fmt;

use super::types::GLuint;
use crate::shaderc::SHC_STAGE_VERTEX;

/// The line's prefix (the board slicers match it).
pub const PREFIX: &str = "yakogl-refusal:";

/// The line [`announce_form`] prints: the version of the form.
pub const FORM_LINE: &str = "yakogl-refusal: form=1";

/// The log epoch [`announce_form`] last printed in (0: never).
static ANNOUNCED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// Print `yakogl-refusal: form=1` once per log epoch, before the first
/// compile or link line: every place that prints one calls it first.
pub fn announce_form() {
    if crate::osal::ops().and_then(|o| o.log).is_none() {
        return;
    }
    let epoch = crate::osal::log_epoch();
    if ANNOUNCED.swap(epoch, core::sync::atomic::Ordering::Relaxed) != epoch {
        crate::glog!("{FORM_LINE}");
    }
}

/// Whether a back end's return code is a refusal: a failure (< 0) other than
/// `-EINVAL`, which says the input is wrong.
pub fn is_refusal(rc: i32) -> bool {
    rc < 0 && rc != -crate::util::EINVAL
}

/// What was refused.
#[derive(Clone, Copy, Debug)]
pub enum Refused {
    /// glCompileShader of `shader`: its stage and its source's length.
    Compile { shader: GLuint, stage: u32, bytes: usize },
    /// glLinkProgram of `program`.
    Link { program: GLuint },
}

/// The info log on one line: a newline as `\n`, a carriage return as `\r`.
struct OneLine<'a>(&'a [u8]);

impl fmt::Display for OneLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for part in self.0.split_inclusive(|&b| b == b'\n' || b == b'\r') {
            match part.split_last() {
                Some((b'\n', text)) => write!(f, "{}\\n", crate::util::Bytes(text))?,
                Some((b'\r', text)) => write!(f, "{}\\r", crate::util::Bytes(text))?,
                _ => write!(f, "{}", crate::util::Bytes(part))?,
            }
        }
        Ok(())
    }
}

/// The line [`log_refusal`] prints, without the console's line limit.
pub struct Line<'a> {
    pub what: Refused,
    pub errno: i32,
    pub log: &'a [u8],
}

impl fmt::Display for Line<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.what {
            Refused::Compile { shader, stage, bytes } => write!(
                f,
                "{PREFIX} compile errno={} shader={} stage={} bytes={}: ",
                self.errno,
                shader,
                if stage == SHC_STAGE_VERTEX { "vertex" } else { "fragment" },
                bytes
            )?,
            Refused::Link { program } => write!(f, "{PREFIX} link errno={} program={}: ", self.errno, program)?,
        }
        write!(f, "{}", OneLine(self.log))
    }
}

/// Print the refusal of `what` with the back end's `errno` and the info log
/// `log`: the one place a refusal reaches the console.
pub fn log_refusal(what: Refused, errno: i32, log: &[u8]) {
    if crate::osal::ops().and_then(|o| o.log).is_none() {
        return;
    }
    crate::glog!("{}", Line { what, errno, log });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaderc::SHC_STAGE_FRAGMENT;
    use std::format;

    #[test]
    fn a_compile_refusal_has_its_fields_before_the_text() {
        let l = Line {
            what: Refused::Compile { shader: 5, stage: SHC_STAGE_FRAGMENT, bytes: 1028 },
            errno: -134,
            log: b"online shaderc: the code generator refused this fragment shader: Mali(x)",
        };
        assert_eq!(
            format!("{l}"),
            "yakogl-refusal: compile errno=-134 shader=5 stage=fragment bytes=1028: \
             online shaderc: the code generator refused this fragment shader: Mali(x)"
        );
    }

    #[test]
    fn a_link_refusal_keeps_a_text_without_the_word_refused() {
        let l = Line {
            what: Refused::Link { program: 2 },
            errno: -95,
            log: b"online shaderc: a Mali link whose stages place a varying at different offsets is not lowered yet ('f')",
        };
        assert_eq!(
            format!("{l}"),
            "yakogl-refusal: link errno=-95 program=2: online shaderc: a Mali link whose stages place a varying \
             at different offsets is not lowered yet ('f')"
        );
    }

    #[test]
    fn a_multi_line_log_stays_on_one_line() {
        let l = Line { what: Refused::Link { program: 1 }, errno: -12, log: b"one\ntwo\r\nthree" };
        assert_eq!(format!("{l}"), "yakogl-refusal: link errno=-12 program=1: one\\ntwo\\r\\nthree");
    }

    #[test]
    fn only_a_failure_other_than_einval_is_a_refusal() {
        use crate::util::{EINVAL, ENOENT, ENOMEM, ENOSPC, ENOTSUP};
        assert!(!is_refusal(0));
        assert!(!is_refusal(1), "compile_vs_linked's 'nothing built'");
        assert!(!is_refusal(-EINVAL));
        for e in [ENOTSUP, ENOMEM, ENOSPC, ENOENT] {
            assert!(is_refusal(-e), "-{e}");
        }
    }
}
