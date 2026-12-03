#!/usr/bin/env python3
"""Host check that an Armadillo-X2 Zephyr image is fit for U-Boot's go.

Usage: python3 -I tools/x2-image-preflight.py zephyr.elf [zephyr.bin]
       [--go-addr N] [--window-end N] [--marker TEXT]

Checks (docs/notes/x2-uboot-boot.md, "Load address for go"):
  elf     AArch64, ELFCLASS64, little-endian.
  link    lowest PT_LOAD p_paddr is GO_ADDR; the entry point is GO_ADDR or
          inside the first PT_LOAD segment. (The note gives no other entry
          rule: "go 0x60000000, the file loaded straight to 0x60000000".)
  window  highest PT_LOAD end (p_paddr + p_memsz) <= WINDOW_END, and with a
          .bin, GO_ADDR + its size <= WINDOW_END ("The image must stay under
          0x70000000").
  marker  MARKER occurs in a PT_LOAD segment's file bytes, or in the .bin
          when one is given (an image that does not arm the watchdog is
          never run: the board has no remote power control).

Prints one "preflight: <check> ok|FAIL <detail>" line per check, then
"preflight: PASS" or "preflight: FAIL".
Exit: 0 pass, 1 a check failed, 2 unreadable input.
Standard library only.
"""
import struct
import sys

GO_ADDR = 0x60000000
WINDOW_END = 0x70000000
MARKER = b'gc_wdog_arm: armed'

EM_AARCH64 = 183
PT_LOAD = 1


class BadInput(Exception):
    pass


def parse_elf(data):
    """Return (machine, cls, endian, entry, [(paddr, memsz, off, filesz)])."""
    if len(data) < 64 or data[:4] != b'\x7fELF':
        raise BadInput('not an ELF file')
    cls, endian = data[4], data[5]
    if cls != 2 or endian != 1:
        # Header layout below is ELF64 little-endian; report, do not decode.
        return None, cls, endian, 0, []
    machine = struct.unpack_from('<H', data, 18)[0]
    entry = struct.unpack_from('<Q', data, 24)[0]
    phoff = struct.unpack_from('<Q', data, 32)[0]
    phentsize, phnum = struct.unpack_from('<HH', data, 54)
    if phentsize < 56:
        raise BadInput('bad program header size')
    segs = []
    for i in range(phnum):
        o = phoff + i * phentsize
        if o + 56 > len(data):
            raise BadInput('truncated program headers')
        p_type, _fl, p_off, _va, p_pa, p_fsz, p_msz, _al = \
            struct.unpack_from('<IIQQQQQQ', data, o)
        if p_type == PT_LOAD:
            if p_off + p_fsz > len(data):
                raise BadInput('truncated segment data')
            segs.append((p_pa, p_msz, p_off, p_fsz))
    return machine, cls, endian, entry, segs


def run(elf_path, bin_path, go, win_end, marker):
    try:
        with open(elf_path, 'rb') as f:
            data = f.read()
        blob = None
        if bin_path:
            with open(bin_path, 'rb') as f:
                blob = f.read()
        machine, cls, endian, entry, segs = parse_elf(data)
    except (OSError, BadInput) as e:
        print('preflight: input FAIL %s' % e)
        return 2
    ok = True

    def report(name, good, detail):
        nonlocal ok
        ok = ok and good
        print('preflight: %s %s %s' % (name, 'ok' if good else 'FAIL', detail))

    good = machine == EM_AARCH64 and cls == 2 and endian == 1
    report('elf', good, 'machine=%s class=%d data=%d' % (machine, cls, endian))
    if not good or not segs:
        if good:
            report('link', False, 'no PT_LOAD segment')
        print('preflight: FAIL')
        return 1

    lo = min(s[0] for s in segs)
    first = segs[0]
    in_first = first[0] <= entry < first[0] + max(first[1], 1)
    report('link', lo == go and (entry == go or in_first),
           'lowest=0x%x entry=0x%x want=0x%x' % (lo, entry, go))

    hi = max(s[0] + s[1] for s in segs)
    detail = 'end=0x%x limit=0x%x' % (hi, win_end)
    good = hi <= win_end
    if blob is not None:
        good = good and go + len(blob) <= win_end
        detail += ' bin_end=0x%x' % (go + len(blob))
    report('window', good, detail)

    if blob is not None:
        found, where = marker in blob, 'bin'
    else:
        found, where = any(marker in data[o:o + fs] for _, _, o, fs in segs), 'PT_LOAD'
    report('marker', found, '%r %s in %s' % (marker.decode('latin-1'),
           'found' if found else 'not found', where))

    print('preflight: PASS' if ok else 'preflight: FAIL')
    return 0 if ok else 1


def make_fixture(path, machine=EM_AARCH64, paddr=GO_ADDR, memsz=0x1000,
                 payload=b'gc_wdog_arm: armed\0', entry=None, truncate=None):
    """Write a minimal ELF64 LE file with one PT_LOAD (used by the selftest)."""
    filesz = len(payload)
    entry = paddr if entry is None else entry
    hdr = b'\x7fELF' + bytes([2, 1, 1, 0]) + bytes(8)
    hdr += struct.pack('<HHIQQQIHHHHHH', 2, machine, 1, entry, 64, 0, 0,
                       64, 56, 1, 0, 0, 0)
    ph = struct.pack('<IIQQQQQQ', PT_LOAD, 5, 120, paddr, paddr, filesz,
                     memsz, 0x1000)
    data = hdr + ph + payload
    if truncate is not None:
        data = data[:truncate]
    with open(path, 'wb') as f:
        f.write(data)


def main(argv):
    go, win, marker, files = GO_ADDR, WINDOW_END, MARKER, []
    args = list(argv)
    try:
        if args[:1] == ['--make-fixture']:
            # --make-fixture PATH [key=value ...]; values parsed as ints
            kw = {}
            for a in args[2:]:
                k, v = a.split('=', 1)
                if k == 'payload':
                    kw[k] = v.encode()
                else:
                    kw[k] = int(v, 0)
            make_fixture(args[1], **kw)
            return 0
        while args:
            a = args.pop(0)
            if a == '--go-addr':
                go = int(args.pop(0), 0)
            elif a == '--window-end':
                win = int(args.pop(0), 0)
            elif a == '--marker':
                marker = args.pop(0).encode()
            elif a.startswith('--'):
                raise ValueError(a)
            else:
                files.append(a)
        if not 1 <= len(files) <= 2:
            raise ValueError('need zephyr.elf [zephyr.bin]')
    except (ValueError, IndexError) as e:
        sys.stderr.write('usage: x2-image-preflight.py zephyr.elf [zephyr.bin] '
                         '[--go-addr N] [--window-end N] [--marker TEXT] (%s)\n' % e)
        return 2
    return run(files[0], files[1] if len(files) > 1 else None, go, win, marker)


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
