// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! One console line per shader compile, after the image called
//! `gl_debug_set_compile_log(1)`. Off by default: nothing is printed and
//! nothing is timed. A switch the image sets, as `gl_debug_set_cube_dump`,
//! because the console is where an application's own compile lines go
//! (`yakogl-refusal:`, the shader harvest), and a reader of those does not
//! expect one more line per compile.
//!
//! ```text
//! yakogl-compile: kind=app what=glCompileShader stage=fragment rc=0 us=9412 keep=1037312/1044480
//! ```
//!
//! - `kind`: `app` for a compile the application asked for (a shader
//!   object, a link's), `variant` for one a draw asked for;
//! - `what`: the entry point, or the variant's kind (`blend`,
//!   `sampler-state`, `vertex-input`, `uniform-value`: only the last two
//!   are given back for an application's compile, `gl::draw::with_keep_room`);
//! - `rc`: the back end's return (0, or a negative errno);
//! - `us`: the wall time of the call, in microseconds (the OSAL clock;
//!   `-` where it has none);
//! - `keep`: the compiler's keep region in use after the call, of its
//!   size (`-` without the in-process compiler).
//!
//! Issue #29236: the board's first sign that variants filled the keep
//! region was a refusal of the application's own shader; these lines show
//! which compile took the room and when.

use crate::shaderc::SHC_STAGE_VERTEX;
use core::sync::atomic::{AtomicBool, Ordering};

/// [`gl_debug_set_compile_log`]'s switch.
static ON: AtomicBool = AtomicBool::new(false);

/// Debug: print one `yakogl-compile:` line per shader compile (the
/// module's documentation) when `on` is non-zero; 0 turns it off again.
#[no_mangle]
pub extern "C" fn gl_debug_set_compile_log(on: i32) {
    ON.store(on != 0, Ordering::Relaxed);
}

/// Who asked for the compile.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// The application's own shader (glCompileShader, a link).
    App,
    /// A variant a draw asked for.
    Variant,
}

/// A compile being timed: [`start`] before the back end call, [`Note::done`]
/// after it. `None` while the switch is off.
pub(crate) struct Note(Option<Option<u64>>);

/// Start timing a compile, when the switch is on.
pub(crate) fn start() -> Note {
    Note(ON.load(Ordering::Relaxed).then(crate::osal::clock_ns))
}

impl Note {
    /// Print the compile's line (see the module), when the switch was on
    /// at [`start`].
    pub(crate) fn done(self, kind: Kind, what: &str, stage: u32, rc: i32) {
        use core::fmt::Write as _;
        let Some(t0) = self.0 else {
            return;
        };
        let kind = match kind {
            Kind::App => "app",
            Kind::Variant => "variant",
        };
        let stage = if stage == SHC_STAGE_VERTEX { "vertex" } else { "fragment" };
        let mut us = crate::util::FmtBuf::<24>::new();
        match (t0, crate::osal::clock_ns()) {
            (Some(a), Some(b)) => {
                let _ = write!(us, "{}", b.saturating_sub(a) / 1000);
            }
            _ => {
                let _ = us.write_str("-");
            }
        }
        let mut keep = crate::util::FmtBuf::<32>::new();
        #[cfg(feature = "shaderc-online")]
        {
            use crate::shaderc::online::store;
            let _ = write!(keep, "{}/{}", store::keep_in_use(), store::keep_size());
        }
        #[cfg(not(feature = "shaderc-online"))]
        {
            let _ = keep.write_str("-");
        }
        glog!(
            "yakogl-compile: kind={} what={} stage={} rc={} us={} keep={}",
            kind,
            what,
            stage,
            rc,
            crate::util::Bytes(us.as_bytes()),
            crate::util::Bytes(keep.as_bytes())
        );
    }
}

/// Unit tests: the switch off (testutil::TestGl, through
/// `shader::reset_for_tests`).
#[cfg(any(test, feature = "testutil"))]
pub(crate) fn reset_for_tests() {
    ON.store(false, Ordering::Relaxed);
}
