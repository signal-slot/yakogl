// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The device, its buffers, syncobjs, submit and the waits, over panfrost's
//! uAPI.
//!
//! The ioctl sequence is Mesa 26.2.1's (MIT): GET_PARAM per parameter
//! (`panfrost_query_raw`, src/panfrost/lib/kmod/panfrost_kmod.c:79-94),
//! CREATE_BO with NOEXEC for every buffer that holds no shader code and HEAP
//! for the growable tiler heap (`to_panfrost_bo_flags`,
//! panfrost_kmod.c:291-313), MMAP_BO then mmap (panfrost_kmod.c:415-427),
//! WAIT_BO (panfrost_kmod.c:429-445), MADVISE (panfrost_kmod.c:481-505) and
//! SUBMIT with an out syncobj and the list of every buffer the chain
//! references (`jm_submit_jc`, src/gallium/drivers/panfrost/pan_jm.c:67-160).
//! The kernel facts below are Linux v6.18's panfrost driver, cited by file
//! and line only (it is GPL-2.0; nothing of it is copied).
//!
//! **Addresses are the kernel's.** panfrost has one GPU address space per
//! open file and no bind: CREATE_BO maps the whole buffer at an address the
//! kernel picks and returns (`offset`, panfrost_drm.h:156-163; Linux v6.18
//! panfrost_drv.c:145-147, panfrost_gem.c:168-182), and Mesa's kmod refuses
//! any caller-chosen address (panfrost_kmod.c:521-621). So the only way to
//! get a [`GpuAddr`] here is from a live [`Bo`]: [`Bo::gpu`] and
//! [`Bo::at`]. Descriptors that hold GPU addresses are therefore packed
//! after the buffers they point at exist, and SUBMIT's `jc` is a
//! [`GpuAddr`], not an integer.

use crate::uapi::*;
use std::ffi::CString;
use std::fmt;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::{Duration, Instant};

/// What went wrong, and in which call.
#[derive(Debug)]
pub enum Error {
    /// An ioctl or system call failed. `what` names it and its arguments.
    Os { what: String, err: io::Error },
    /// A request this crate refuses before the kernel sees it.
    Refused(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Os { what, err } => write!(f, "{what}: {err}"),
            Error::Refused(s) => write!(f, "refused: {s}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// `ioctl(fd, req, arg)`, retried on EINTR and EAGAIN as libdrm's
/// `drmIoctl` does.
fn ioctl<T>(fd: i32, req: u32, arg: &mut T, what: impl FnOnce() -> String) -> Result<()> {
    loop {
        // SAFETY: `arg` is a live, exclusively borrowed #[repr(C)] struct of
        // the size `req` encodes (pinned by uapi::tests); pointers inside it
        // point at buffers the caller keeps alive for the call.
        let r = unsafe { libc::ioctl(fd, req as _, arg as *mut T) };
        if r >= 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        match err.raw_os_error() {
            Some(libc::EINTR) | Some(libc::EAGAIN) => continue,
            _ => return Err(Error::Os { what: what(), err }),
        }
    }
}

/// CLOCK_MONOTONIC now plus `timeout`, in nanoseconds: the absolute
/// deadline WAIT_BO and SYNCOBJ_WAIT take.
fn deadline(timeout: Duration) -> Result<i64> {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `now` is a valid timespec to write.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) } != 0 {
        return Err(Error::Os { what: "clock_gettime".into(), err: io::Error::last_os_error() });
    }
    i64::try_from(timeout.as_nanos())
        .ok()
        .and_then(|t| (now.tv_sec * 1_000_000_000 + now.tv_nsec).checked_add(t))
        .ok_or_else(|| Error::Refused(format!("wait timeout {timeout:?} overflows the 64-bit nanosecond deadline")))
}

/// The result of a wait that did not fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waited {
    /// Done; the wait call took this long.
    Done(Duration),
    /// Not done within the timeout.
    TimedOut,
}

/// The DRM driver's name and version (`DRM_IOCTL_VERSION`).
#[derive(Debug, Clone)]
pub struct DriverVersion {
    pub name: String,
    pub major: i32,
    pub minor: i32,
    pub patch: i32,
    pub date: String,
    pub desc: String,
}

impl DriverVersion {
    pub fn at_least(&self, major: i32, minor: i32) -> bool {
        (self.major, self.minor) >= (major, minor)
    }
}

/// The render node a tool opens when none is named: `YAKOGL_MALI_DEV`, else
/// this.
pub const DEFAULT_PATH: &str = "/dev/dri/renderD128";

pub fn default_path() -> String {
    std::env::var("YAKOGL_MALI_DEV").unwrap_or_else(|_| DEFAULT_PATH.into())
}

/// An open panfrost render node.
pub struct Device {
    fd: OwnedFd,
    pub path: String,
    pub driver: DriverVersion,
}

impl Device {
    /// Open `path`, check that the driver is panfrost at uAPI 1.1 or later:
    /// 1.1 added the HEAP and NOEXEC flags of CREATE_BO (Linux v6.18
    /// panfrost_drv.c:695-697), which this crate always passes, and Mesa
    /// refuses an older driver too (panfrost_kmod.c:261-265).
    pub fn open(path: &str) -> Result<Device> {
        let c = CString::new(path).map_err(|_| Error::Refused(format!("path {path:?} holds a NUL")))?;
        // SAFETY: `c` is a NUL-terminated string that outlives the call.
        let raw = unsafe { libc::open(c.as_ptr(), libc::O_RDWR | libc::O_CLOEXEC) };
        if raw < 0 {
            return Err(Error::Os { what: format!("open {path}"), err: io::Error::last_os_error() });
        }
        // SAFETY: `raw` is a file descriptor this process just opened and
        // owns alone.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let driver = Self::version(fd.as_raw_fd())?;
        if driver.name != "panfrost" {
            return Err(Error::Refused(format!("{path} is driven by {:?}, not panfrost", driver.name)));
        }
        if !driver.at_least(1, 1) {
            return Err(Error::Refused(format!(
                "{path}: panfrost {}.{} has no NOEXEC/HEAP buffer flags (1.1 added them)",
                driver.major, driver.minor
            )));
        }
        Ok(Device { fd, path: path.into(), driver })
    }

    fn version(fd: i32) -> Result<DriverVersion> {
        let mut name = [0u8; 64];
        let mut date = [0u8; 64];
        let mut desc = [0u8; 256];
        let mut v = DrmVersion {
            version_major: 0,
            version_minor: 0,
            version_patchlevel: 0,
            name_len: name.len(),
            name: name.as_mut_ptr(),
            date_len: date.len(),
            date: date.as_mut_ptr(),
            desc_len: desc.len(),
            desc: desc.as_mut_ptr(),
        };
        ioctl(fd, DRM_IOCTL_VERSION, &mut v, || "DRM_IOCTL_VERSION".into())?;
        let s = |buf: &[u8], len: usize| String::from_utf8_lossy(&buf[..len.min(buf.len())]).into_owned();
        Ok(DriverVersion {
            name: s(&name, v.name_len),
            major: v.version_major,
            minor: v.version_minor,
            patch: v.version_patchlevel,
            date: s(&date, v.date_len),
            desc: s(&desc, v.desc_len),
        })
    }

    fn ioctl<T>(&self, req: u32, arg: &mut T, what: impl FnOnce() -> String) -> Result<()> {
        ioctl(self.fd.as_raw_fd(), req, arg, what)
    }

    /// GET_PARAM `param`. `None` when the driver does not know the
    /// parameter: it answers EINVAL for any number outside its switch
    /// (Linux v6.18 panfrost_drv.c:112-113), which is how a parameter newer
    /// than the kernel shows (v6.18 has no ALLOWED_JM_CTX_PRIORITIES or
    /// SELECTED_COHERENCY). Absent, not zero.
    pub fn param(&self, param: u32) -> Result<Option<u64>> {
        let mut p = DrmPanfrostGetParam { param, pad: 0, value: 0 };
        let name = PARAMS.get(param as usize).copied().unwrap_or("?");
        match self.ioctl(DRM_IOCTL_PANFROST_GET_PARAM, &mut p, || format!("DRM_IOCTL_PANFROST_GET_PARAM {name}")) {
            Ok(()) => Ok(Some(p.value)),
            Err(Error::Os { err, .. }) if err.raw_os_error() == Some(libc::EINVAL) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Every parameter of the header, in its order: (number, name, value).
    pub fn params(&self) -> Result<Vec<(u32, &'static str, Option<u64>)>> {
        (0..PARAMS.len() as u32).map(|i| Ok((i, PARAMS[i as usize], self.param(i)?))).collect()
    }

    /// Mesa's 64-bit GPU id, `GPU_PROD_ID << 16 | GPU_REVISION`
    /// (panfrost_kmod.c:186-188).
    pub fn gpu_id(&self) -> Result<u64> {
        let prod = self.param(DRM_PANFROST_PARAM_GPU_PROD_ID)?.unwrap_or(0);
        let rev = self.param(DRM_PANFROST_PARAM_GPU_REVISION)?.unwrap_or(0);
        Ok((prod << 16) | rev)
    }

    /// A buffer of `size` bytes of `kind`, at the GPU address the kernel
    /// chose (see the module comment).
    pub fn bo(&self, label: &str, size: u32, kind: BoKind) -> Result<Bo<'_>> {
        if size == 0 {
            return Err(Error::Refused(format!("{label}: a zero-byte buffer (the kernel refuses it)")));
        }
        let mut c = DrmPanfrostCreateBo { size, flags: kind.flags(), ..Default::default() };
        self.ioctl(DRM_IOCTL_PANFROST_CREATE_BO, &mut c, || {
            format!("DRM_IOCTL_PANFROST_CREATE_BO {label} {size:#x} flags {:#x}", kind.flags())
        })?;
        let mut bo = Bo {
            dev: self,
            handle: c.handle,
            size: kind.rounded(size),
            gpu: c.offset,
            kind,
            cpu: core::ptr::null_mut(),
            label: label.into(),
        };
        if bo.gpu == 0 {
            // The header promises nonzero (panfrost_drm.h:161-162); keep the
            // promise checked rather than trusted. `bo` closes the handle.
            return Err(Error::Refused(format!("{label}: the kernel returned GPU address 0")));
        }
        if kind != BoKind::Heap {
            bo.map()?;
        }
        Ok(bo)
    }

    /// A binary DRM syncobj, unsignalled.
    pub fn syncobj(&self) -> Result<Syncobj<'_>> {
        let mut c = DrmSyncobjCreate::default();
        self.ioctl(DRM_IOCTL_SYNCOBJ_CREATE, &mut c, || "DRM_IOCTL_SYNCOBJ_CREATE".into())?;
        Ok(Syncobj { dev: self, handle: c.handle })
    }

    /// SUBMIT one job chain. Refused here, before the kernel, when `jc` lies
    /// in none of `bos` (the chain's first job must be in a buffer the
    /// submit lists) or a listed buffer belongs to another device.
    pub fn submit(&self, s: &Submit<'_>) -> Result<()> {
        if !s.bos.iter().any(|b| b.contains(s.jc)) {
            return Err(Error::Refused(format!("job chain {:#x} is in none of the submitted buffers", s.jc.get())));
        }
        if s.bos.iter().any(|b| !core::ptr::eq(b.dev, self)) || s.in_syncs.iter().any(|y| !core::ptr::eq(y.dev, self)) {
            return Err(Error::Refused("a buffer or syncobj of another device".into()));
        }
        let handles: Vec<u32> = s.bos.iter().map(|b| b.handle).collect();
        let ins: Vec<u32> = s.in_syncs.iter().map(|y| y.handle).collect();
        let mut a = DrmPanfrostSubmit {
            jc: s.jc.get(),
            in_syncs: if ins.is_empty() { 0 } else { ins.as_ptr() as u64 },
            in_sync_count: ins.len() as u32,
            out_sync: s.out_sync.map_or(0, |y| y.handle),
            bo_handles: handles.as_ptr() as u64,
            bo_handle_count: handles.len() as u32,
            requirements: s.requirements,
            jm_ctx_handle: 0,
            pad: 0,
        };
        self.ioctl(DRM_IOCTL_PANFROST_SUBMIT, &mut a, || {
            format!(
                "DRM_IOCTL_PANFROST_SUBMIT jc {:#x} ({} buffers, requirements {:#x})",
                s.jc.get(),
                handles.len(),
                s.requirements
            )
        })
    }
}

/// What a buffer holds, which decides its CREATE_BO flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoKind {
    /// Descriptors, vertices, targets: `NOEXEC`.
    Data,
    /// Shader code: no flag. The kernel aligns an executable buffer to its
    /// own size so that it never crosses a 16 MiB boundary (the program
    /// counter is 24 bits) and keeps it off a 4 GiB boundary (Linux v6.18
    /// panfrost_gem.c:168-177, panfrost_mmu.c:697-717).
    Code,
    /// The tiler heap: `HEAP | NOEXEC` (the kernel refuses HEAP without
    /// NOEXEC, panfrost_drv.c:132-135). Its pages are allocated on GPU
    /// faults in 2 MiB steps, the size is rounded up to 2 MiB
    /// (panfrost_gem.c:311-313), and it has no CPU mapping (the kernel
    /// refuses MMAP_BO of a heap, panfrost_drv.c:391-395).
    Heap,
}

impl BoKind {
    pub fn flags(self) -> u32 {
        match self {
            BoKind::Data => PANFROST_BO_NOEXEC,
            BoKind::Code => 0,
            BoKind::Heap => PANFROST_BO_HEAP | PANFROST_BO_NOEXEC,
        }
    }

    /// The size the kernel allocates for `size` (pages; 2 MiB for a heap).
    fn rounded(self, size: u32) -> u64 {
        let step: u64 = if self == BoKind::Heap { 2 << 20 } else { page_size() };
        u64::from(size).next_multiple_of(step)
    }
}

fn page_size() -> u64 {
    // SAFETY: sysconf has no preconditions.
    let p = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if p > 0 {
        p as u64
    } else {
        4096
    }
}

/// A GPU address inside a live buffer of this process. Made only by
/// [`Bo::gpu`] and [`Bo::at`]: the kernel chose the buffer's address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GpuAddr(u64);

impl GpuAddr {
    pub fn get(self) -> u64 {
        self.0
    }
}

impl fmt::LowerHex for GpuAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::LowerHex::fmt(&self.0, f)
    }
}

/// A buffer object of one device, at the GPU address the kernel chose; CPU
/// mapped (write-combined, no `WB_MMAP`) unless it is a heap.
pub struct Bo<'d> {
    dev: &'d Device,
    pub handle: u32,
    /// The bytes the kernel allocated (see [`BoKind`]).
    pub size: u64,
    gpu: u64,
    pub kind: BoKind,
    cpu: *mut u8,
    pub label: String,
}

impl Bo<'_> {
    /// The buffer's first byte on the GPU.
    pub fn gpu(&self) -> GpuAddr {
        GpuAddr(self.gpu)
    }

    /// The GPU address `offset` bytes into the buffer.
    pub fn at(&self, offset: u64) -> Result<GpuAddr> {
        if offset >= self.size {
            return Err(Error::Refused(format!(
                "{}: offset {offset:#x} is past its {:#x} bytes",
                self.label, self.size
            )));
        }
        Ok(GpuAddr(self.gpu + offset))
    }

    /// The CPU mapping's first byte (null for a heap, which has none). For
    /// the development OSAL (`crate::osal`), which hands the mapping to the
    /// library as an `OsalGpuMem`; everything else goes through
    /// [`Bo::write`] and [`Bo::read`].
    pub fn cpu_ptr(&self) -> *mut u8 {
        self.cpu
    }

    /// Whether `a` lies inside the buffer.
    pub fn contains(&self, a: GpuAddr) -> bool {
        a.0 >= self.gpu && a.0 - self.gpu < self.size
    }

    fn map(&mut self) -> Result<()> {
        if self.kind == BoKind::Heap {
            return Err(Error::Refused(format!(
                "{}: a heap buffer has no CPU mapping (panfrost refuses MMAP_BO of a heap)",
                self.label
            )));
        }
        let mut m = DrmPanfrostMmapBo { handle: self.handle, flags: 0, offset: 0 };
        self.dev.ioctl(DRM_IOCTL_PANFROST_MMAP_BO, &mut m, || format!("DRM_IOCTL_PANFROST_MMAP_BO {}", self.label))?;
        // SAFETY: a fresh shared mapping of the buffer's mmap offset on our
        // DRM fd, of the buffer's own size; nothing else uses the range.
        let p = unsafe {
            libc::mmap(
                core::ptr::null_mut(),
                self.size as usize,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                self.dev.fd.as_raw_fd(),
                m.offset as libc::off_t,
            )
        };
        if p == libc::MAP_FAILED {
            return Err(Error::Os { what: format!("mmap {}", self.label), err: io::Error::last_os_error() });
        }
        self.cpu = p as *mut u8;
        Ok(())
    }

    fn range(&self, offset: u64, len: usize) -> Result<*mut u8> {
        if self.cpu.is_null() {
            return Err(Error::Refused(format!("{}: not mapped for the CPU", self.label)));
        }
        if offset.checked_add(len as u64).is_none_or(|e| e > self.size) {
            return Err(Error::Refused(format!(
                "{}: [{offset:#x}, +{len:#x}) is outside its {:#x} bytes",
                self.label, self.size
            )));
        }
        // SAFETY: inside the mapping, checked just above.
        Ok(unsafe { self.cpu.add(offset as usize) })
    }

    /// Copy `bytes` into the buffer at `offset`.
    pub fn write(&self, offset: u64, bytes: &[u8]) -> Result<()> {
        let p = self.range(offset, bytes.len())?;
        // SAFETY: `p .. p + len` is inside the live mapping (checked); the
        // GPU does not read it before the submit that follows.
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len()) };
        Ok(())
    }

    /// Read `len` bytes at `offset`, byte by byte with volatile loads: the
    /// GPU wrote them behind the compiler's back.
    pub fn read(&self, offset: u64, len: usize) -> Result<Vec<u8>> {
        let p = self.range(offset, len)?;
        // SAFETY: inside the live mapping (checked).
        Ok((0..len).map(|i| unsafe { core::ptr::read_volatile(p.add(i)) }).collect())
    }

    /// The 32-bit little-endian words `at` of the 32 bytes at `offset`.
    pub fn words<const N: usize>(&self, offset: u64, at: [usize; N]) -> Result<[u32; N]> {
        let p = self.range(offset, 32)?.cast::<u32>();
        if !p.is_aligned() || at.iter().any(|&i| i >= 8) {
            return Err(Error::Refused(format!("{}: no words at {offset:#x}", self.label)));
        }
        // SAFETY: aligned and inside the live mapping (checked).
        Ok(at.map(|i| u32::from_le(unsafe { p.add(i).read_volatile() })))
    }

    /// GET_BO_OFFSET: the address the kernel reports for this handle now,
    /// which is the CREATE_BO address for the life of the handle
    /// (panfrost_drm.h:253-257).
    pub fn kernel_offset(&self) -> Result<u64> {
        let mut g = DrmPanfrostGetBoOffset { handle: self.handle, pad: 0, offset: 0 };
        self.dev.ioctl(DRM_IOCTL_PANFROST_GET_BO_OFFSET, &mut g, || {
            format!("DRM_IOCTL_PANFROST_GET_BO_OFFSET {}", self.label)
        })?;
        Ok(g.offset)
    }

    /// MADVISE: `true` = WILLNEED, `false` = DONTNEED (the kernel may drop
    /// the pages under memory pressure). Returns `retained`: whether the
    /// backing pages still exist (panfrost_drm.h:277-295).
    pub fn madvise(&self, willneed: bool) -> Result<bool> {
        let madv = if willneed { PANFROST_MADV_WILLNEED } else { PANFROST_MADV_DONTNEED };
        let mut m = DrmPanfrostMadvise { handle: self.handle, madv, retained: 0 };
        self.dev.ioctl(DRM_IOCTL_PANFROST_MADVISE, &mut m, || {
            format!("DRM_IOCTL_PANFROST_MADVISE {} {madv}", self.label)
        })?;
        Ok(m.retained != 0)
    }

    /// WAIT_BO: until every job that lists this buffer in its submit has
    /// finished, or the timeout. The kernel waits on the buffer's
    /// reservation object and answers ETIMEDOUT, or EBUSY for a zero
    /// timeout (Linux v6.18 panfrost_drv.c:348-372).
    pub fn wait(&self, timeout: Duration) -> Result<Waited> {
        let mut w = DrmPanfrostWaitBo { handle: self.handle, pad: 0, timeout_ns: deadline(timeout)? };
        let t0 = Instant::now();
        match self
            .dev
            .ioctl(DRM_IOCTL_PANFROST_WAIT_BO, &mut w, || format!("DRM_IOCTL_PANFROST_WAIT_BO {}", self.label))
        {
            Ok(()) => Ok(Waited::Done(t0.elapsed())),
            Err(Error::Os { err, .. }) if matches!(err.raw_os_error(), Some(libc::ETIMEDOUT) | Some(libc::EBUSY)) => {
                Ok(Waited::TimedOut)
            }
            Err(e) => Err(e),
        }
    }
}

impl Drop for Bo<'_> {
    fn drop(&mut self) {
        if !self.cpu.is_null() {
            // SAFETY: the mapping this Bo made, of this size; no reference
            // into it outlives the Bo (reads return copies).
            unsafe { libc::munmap(self.cpu as *mut libc::c_void, self.size as usize) };
        }
        let mut c = DrmGemClose { handle: self.handle, pad: 0 };
        if let Err(e) = self.dev.ioctl(DRM_IOCTL_GEM_CLOSE, &mut c, || format!("DRM_IOCTL_GEM_CLOSE {}", self.label)) {
            eprintln!("{e}");
        }
    }
}

/// A DRM syncobj owned by this process.
pub struct Syncobj<'d> {
    dev: &'d Device,
    pub handle: u32,
}

impl Syncobj<'_> {
    /// Wait until the fence attached to the syncobj signals (waiting for the
    /// fence to be attached first, `WAIT_FOR_SUBMIT`).
    pub fn wait(&self, timeout: Duration) -> Result<Waited> {
        let handles = [self.handle];
        let mut w = DrmSyncobjWait {
            handles: handles.as_ptr() as u64,
            timeout_nsec: deadline(timeout)?,
            count_handles: 1,
            flags: DRM_SYNCOBJ_WAIT_FLAGS_WAIT_ALL | DRM_SYNCOBJ_WAIT_FLAGS_WAIT_FOR_SUBMIT,
            ..Default::default()
        };
        let t0 = Instant::now();
        match self.dev.ioctl(DRM_IOCTL_SYNCOBJ_WAIT, &mut w, || format!("DRM_IOCTL_SYNCOBJ_WAIT {}", self.handle)) {
            Ok(()) => Ok(Waited::Done(t0.elapsed())),
            Err(Error::Os { err, .. }) if err.raw_os_error() == Some(libc::ETIME) => Ok(Waited::TimedOut),
            Err(e) => Err(e),
        }
    }
}

impl Drop for Syncobj<'_> {
    fn drop(&mut self) {
        let mut d = DrmSyncobjDestroy { handle: self.handle, pad: 0 };
        if let Err(e) = self.dev.ioctl(DRM_IOCTL_SYNCOBJ_DESTROY, &mut d, || "DRM_IOCTL_SYNCOBJ_DESTROY".into()) {
            eprintln!("syncobj {}: {e}", self.handle);
        }
    }
}

/// One SUBMIT: a job chain and what it needs.
pub struct Submit<'a> {
    /// The first job's address.
    pub jc: GpuAddr,
    /// Every buffer the chain reads or writes. The kernel keeps them alive
    /// for the job and attaches the job's fence to them, which is what
    /// WAIT_BO waits on (Linux v6.18 panfrost_drv.c:163-200,
    /// panfrost_job.c:287-295 and 326); a buffer the chain uses but the
    /// list omits is neither.
    pub bos: &'a [&'a Bo<'a>],
    /// `PANFROST_JD_REQ_*`: 0 for a vertex/tiler/compute chain (job slot
    /// 1), `PANFROST_JD_REQ_FS` for a fragment chain (slot 0) (Linux v6.18
    /// panfrost_job.c:106-113).
    pub requirements: u32,
    pub in_syncs: &'a [&'a Syncobj<'a>],
    /// Gets the job's completion fence.
    pub out_sync: Option<&'a Syncobj<'a>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_take_the_flags_mesa_passes() {
        assert_eq!(BoKind::Data.flags(), PANFROST_BO_NOEXEC);
        assert_eq!(BoKind::Code.flags(), 0);
        assert_eq!(BoKind::Heap.flags(), PANFROST_BO_HEAP | PANFROST_BO_NOEXEC);
        assert_eq!(BoKind::Heap.rounded(1), 2 << 20);
        assert_eq!(BoKind::Heap.rounded((2 << 20) + 1), 4 << 20);
        assert_eq!(BoKind::Data.rounded(1), page_size());
    }

    #[test]
    fn the_deadline_is_after_now() {
        let a = deadline(Duration::ZERO).unwrap();
        let b = deadline(Duration::from_secs(1)).unwrap();
        assert!(b - a >= 1_000_000_000);
        assert!(deadline(Duration::from_secs(u64::MAX)).is_err());
    }

    #[test]
    fn opening_a_non_drm_file_fails_in_version() {
        // /dev/null is no DRM node: the VERSION ioctl fails, so `open`
        // reports that call, not a guess.
        match Device::open("/dev/null") {
            Err(Error::Os { what, .. }) => assert_eq!(what, "DRM_IOCTL_VERSION"),
            Err(e) => panic!("unexpected error {e}"),
            Ok(_) => panic!("/dev/null opened as panfrost"),
        }
    }
}
