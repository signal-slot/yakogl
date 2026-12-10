<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# PowerVR: an integer colour attachment beside attachments of another class (design)

Plan #361, item `design-note`. How the PowerVR (AM62P, BXS-4-64) draws an
integer colour attachment beside float or unorm attachments, or beside an
integer attachment of another layout, instead of refusing the draw. This is
the "Left on the PowerVR" row of RC1 in `docs/es3-cts-failures.md`. Design
only: nothing here was built or run. The later items of the plan
(`design-key`, `chain-core`, `chain-pack`, `gl-key`, `pvr-accept`,
`docs-rc1`) take it as their contract: the names, bit positions, register
rule and refusal strings below are the ones they implement. Line numbers
are of commit `f2748a1f`; grep the quoted name when they drift.

Related notes: `docs/notes/pvr-int-output-alu.md` (integer outputs from an
ALU result, the invariant in its section 3 holds here too),
`docs/notes/gc-int64-mixed-targets.md` (the GC7000UL's design for the same
lift, a different problem: there the obstacle is the pixel engine's tiling,
here it is the program's output packing).

## 1. What is refused today, and why

`pvr_backend_draw` refuses any draw with more than one colour attachment of
which one is integer (`src/pvr/backend.rs:5848-5860`, log line
`draw refused: an integer colour attachment beside another colour
attachment`) unless `several_int_targets_drawn` holds
(`backend.rs:5803-5814`): every attachment present and of attachment 0's
integer layout, no colour clear, and a program whose key is that layout's
integer variant writing `n * d` dwords. The refusal is right for everything
else, because no program writes the registers the end-of-tile emit reads
for a mix:

- **The emit is already per attachment.** The end-of-tile emit
  (`backend.rs:8647-8718`) walks the attachments in slot order and gives
  attachment `i` the next free pixel output register, `surf_out_dwords(fmt)`
  of them (`backend.rs:994-1000`: an integer layout's packed dwords, 2 for
  RGBA16F and sRGB, 1 for every other format), moving a source of 2 or more
  registers to an even register (pbe2_in_xe) and not emitting an attachment
  that would pass register 4 (`PVR_BACKEND_MAX_OUT_REGS`, `backend.rs:492`).
  The PBE state of each attachment (`pbe_emit_words`, `backend.rs:1014-1050`)
  is its own format's: pack mode, source format, `norm`, `source_pos` (the
  first register), `mrt_index`. Nothing in the emit needs to change for a
  mix.
- **The programs are per class, not per target.** A blend-variant key
  (`src/shaderc/mod.rs:83-257`) describes one target: a blend with one
  float class (`shc_blend_key_target`), one integer layout
  (`shc_blend_key_int_rt`, `ShcIntRt`) or several sRGB attachments
  encoded as RGBA8 (`SHC_BLEND_KEY_SRGB_ENCODED`). The compiler packs every
  colour output for that one target: `pack_int_output`
  (`src/shaderc/online/powervr/chain.rs:895-1010`) packs output `n` into
  dwords `n * d ..` of one layout; the several-output path
  (`chain.rs:791-821`, `assemble::build_fragment_shader_outputs`,
  `src/shaderc/online/powervr/assemble.rs:1577-1678`) packs every output as
  RGBA8 into register `location`. So an RGBA8 output beside an R32UI one
  is packed as two RGBA8 dwords: the integer is clamped to [0, 1] and
  reads 0 (`tests/es3_int_mrt_alu_pvr.rs`, `int_alu_next_to_float_lands`,
  `#[ignore]`d for RC1).
- **Mesa packs per location.** pco packs each colour output for the format
  of its own render target: `lower_pfo_store` reads
  `fs->output_formats[location]` and calls `pack_to_format` with it
  (Mesa 26.2.1 `src/imagination/pco/pco_nir_pvfio.c:344-353`, `:149-218`),
  and the Vulkan driver gives each render target its own output registers
  (`pvr_alloc_mrt`, `src/imagination/vulkan/pvr_arch_mrt.c:116-137`, first
  fit in `pvr_mrt_alloc_from_buffer`, `:57-80`, with an even start for a
  2- or 4-register pixel when the core has `pbe2_in_xe`). This design does
  the same, keyed per draw, because yakogl compiles a variant per key
  rather than per render pass.

## 2. The key

### 2.1 The per-target key

Each draw buffer of a mix is described by a **per-target key**: the
one-target key the GL core would give that attachment alone with no blend
and no colour mask. It is a plain `u32` built only from what
`src/shaderc/mod.rs` already has, so the compiler's per-target code
(`chain-core`) can be written before the mixed key lands:

| target | per-target key | output registers |
|---|---|---|
| integer layout `rt` (any of the 19 integer formats) | `shc_blend_key_int_rt(rt)` (no mask bits) | `rt.dwords()`: 1, 2 or 4 |
| RGBA8 class (every colour format that is neither integer nor sRGB and that `gles_surf_rt_class`, `src/backend.rs:608-616`, maps to `SHC_RT_RGBA8`: the 8-bit and packed unorm formats) | `shc_blend_key_rt(SHC_RT_RGBA8)` = `0x0000_0000` | 1 |
| RGBA16F | `shc_blend_key_rt(SHC_RT_F16X4)` = `0x4000_0000` | 2 |
| R16F | `shc_blend_key_rt(SHC_RT_F16)` = `0x8000_0000` | 1 |
| R32F | `shc_blend_key_rt(SHC_RT_F32)` = `0xC000_0000` | 1 |
| RGB10_A2 (PowerVR only; item rgb10a2-mrt) | `SHC_TARGET_KEY_RGB10A2` = `shc_blend_key_rt(SHC_RT_F16X4) \| 1 << 10` = `0x4000_0400` | 2 |

The register counts are `surf_out_dwords` of the same formats, which is
what the emit counts. **sRGB is refused** in a mix (section 5): its
one-target form is two registers of linear halves that the PBE encodes
with `gamma`, its several-target form is RGBA8 bytes encoded by the
program; neither is a class of this key. A later item can add it as code
`0x04` (section 2.2), which is reserved for it.

A per-target key `t` decodes with the decoders that exist:
`ShcIntRt::of_key(t)` is `Some(rt)` for an integer target, else
`shc_blend_key_class(t)` is the class. A per-target key is **valid** when
it is exactly one of the values above (an integer one with its mask bits
[26:29] clear, a class one with [0:29] clear).

### 2.2 The mixed key: bit layout

| bits | [31] | [26:30] | [25] | [20:24] | [15:19] | [10:14] | [0:9] |
|---|---|---|---|---|---|---|---|
| holds | 0 | slot 3 | 1 (tag) | slot 2 | slot 1 | slot 0 | 0 |

- [0:9]: zero.
- [10:14], [15:19], [20:24]: draw buffer 0, 1, 2, a 5-bit **slot code**
  each (slot `i` at `10 + 5 * i`).
- [25]: the tag, set (`SHC_BLEND_KEY_MIXED_TAG`).
- [26:30]: draw buffer 3's slot code (`shc_mixed_slot_shift(3)`), zero for
  a list of two or three. Added by plan #325 item mrt4-key; see section 2.6.
- [31]: zero.

Slot code, from the per-target key `t`:

| code | meaning |
|---|---|
| `0x00` | no target: a slot past the draw's last target |
| `ch \| w << 2 \| s << 4`, `ch` in 1..=3 | an integer layout: exactly bits [5:9] of `shc_blend_key_int_rt(rt)`, i.e. `(t >> 5) & 0x1f` (`ch` 1: one channel, 2: two, 3: four; `w` 0: 8 bits, 1: 16, 2: 32, 3: RGB10_A2UI; `s` signed). Decoded by `ShcIntRt::of_key(code << 5)`, which also rejects `w` 3 with fewer than four channels |
| `0x10` | RGBA8 class |
| `0x14` | RGBA16F (`0x10 \| SHC_RT_F16X4 << 2`) |
| `0x18` | R16F (`0x10 \| SHC_RT_F16 << 2`) |
| `0x1C` | R32F (`0x10 \| SHC_RT_F32 << 2`) |
| `0x04` | reserved (an sRGB class, not built) |
| `0x08` | RGB10_A2 (`SHC_TARGET_KEY_RGB10A2`): four halves in two registers, RGBA16F's output (Mesa `to_pbe_format`, pco_nir_pvfio.c:103-104), packed A2R10B10G10 by the PBE. A list of RGB10_A2 alone is a mix too: the GL core's one-class key of several targets is RGBA8's. Not valid in a multi key (section 3.2) |
| `0x0C` | invalid |

So a code with its low two bits non-zero is an integer layout, a code with
them zero and bit 4 set is a float or unorm class: the two never collide.

A mixed key is **canonical**: the decoder accepts a key only when the
constructor would build it from the list it decodes to. The conditions
(all of them):

1. [0:9] and [31] are zero and [25] is set;
2. every slot decodes (no invalid or reserved code), and the slots that are
   present are dense from slot 0 (no `0x00` before a non-zero code);
3. two, three or four slots are present (four only within the pixel's
   four output registers, section 2.6);
4. at least one is an integer layout, and they are not all the **same**
   integer layout (one layout everywhere keeps today's
   `shc_blend_key_int_rt` key, section 2.4);
5. the register rule of section 3 fits them in four registers, or (since
   issue #313's item fix-int-spill) the first target that passes them and
   every one after it are spilled to tile buffers 0, 1 and emitted by a
   captured tile-buffer end-of-tile program: `eot3_tb` (three targets, the
   last spilled), `eot2_tb1` (two, the second) or `eot3_tb12` (three, the
   last two). Every list of two or three targets has one, so this
   condition no longer refuses a list (`target_key::shc_mixed_layout`, the
   same walk as `pvr::mrt_layout::layout`; `shc_mixed_out_layout` stays the
   register-only layout). The "refused" rows of section 3 and the
   `REFUSE_FOUR_REGISTERS` row of section 5 describe the design before
   that: RGBA8 beside RGBA32UI is drawn (r0 and tile buffer 0).

Worked values (the tests of section 6 pin these):

| draw buffers | slot codes | key |
|---|---|---|
| RGBA8, R32UI | `0x10`, `0x09` | `0x0204_C000` |
| R32UI, R32I | `0x09`, `0x19` | `0x020C_A400` |
| RGBA8, R32I, RGBA16F | `0x10`, `0x19`, `0x14` | `0x034C_C000` |
| RGBA8, RG32UI | `0x10`, `0x0A` | `0x0205_4000` |

### 2.3 Why no other key can have this pattern

Every blend-variant key that exists has one of these shapes, and each
differs from a mixed key in a bit the mixed key fixes:

- **A blend key** (`shc_blend_key`, with or without the target bits of
  `shc_blend_key_target`, including `SHC_BLEND_KEY_REPLACE`,
  `SHC_BLEND_KEY_KEEP` and the stencil-only `discard` key,
  `src/gl/draw.rs:3792-3806`): [0:4] is `src_rgb`, a `shc_blend_factor`,
  which is 1..=8 or `0x11..=0x18` and never 0
  (`mod.rs:57-74`, `map_blend_factor` `draw.rs:1346-1365`). A mixed key has
  [0:4] zero.
- **`SHC_VIV_KEY_FRONT_FLIPPED`** (1, the GC7000's only key,
  `mod.rs:89-93`): [0:4] is 1.
- **An integer target's key** (`shc_blend_key_int_rt`, `mod.rs:198-211`,
  with mask bits [26:29]): [5:6] is the channel count, 1..=3, never 0. A
  mixed key has [5:9] zero. Its [10:25] are zero too, so its bit 25 is
  clear.
- **`SHC_BLEND_KEY_SRGB_ENCODED`** (`0xA000_0000`, `mod.rs:164`): bit 25
  clear, [29:31] set. A mixed key has bit 25 set (and [31] zero).
- **0** (no variant): bit 25 clear.

The V3D, GC7000 and Mali build no blend key at all (`fixed_function_blend`,
`draw.rs:3773-3783`): they never see a mixed key.

The decoders that exist read a mixed key harmlessly, so code that does not
know it treats it as "not mine": `ShcIntRt::of_key` gives `None` ([5:6]
is 0), `shc_blend_key_class` gives `SHC_RT_RGBA8` ([30:31] and [29] are 0),
`shc_blend_key_masked` gives 0, `int_rt_reads_pixel` gives `false`.
`blend::Blend::from_key` gives `Err("a blend factor outside
shc_blend_factor")` (src_rgb 0), which is why the compiler tests for a
mixed key **before** it decodes a blend (section 4). Whether any other
consumer (record keys, the precompiled table's key list, fixtures) reads
a key's bits is the subject of the read-only item `survey-keys`; this
design adds no precompiled rows.

The 32-bit key has no room for RC14's fourth draw buffer: a slot 3 at
[26:30] would collide with the tag, and [26:31] must stay zero for this
argument. The fourth slot lives in the 64-bit multi key of section 2.6.

### 2.4 Which draws keep their keys

A draw keys exactly as before unless it is a mix: two or three draw
buffers present, at least one integer, not all of one integer layout. In
particular one attachment, several float or unorm attachments, several
sRGB attachments, and several integer attachments of one layout (dEQP's
`common.modf` executor, `several_int_targets_drawn`, `tests/es3_pvr_modf.rs`)
keep their keys, their programs and their back-end paths. A draw with a
`GL_NONE` slot between targets is not a mix the GL core can key (the
constructor takes a dense list) and keeps its old key; the back end
refuses it by name (section 5).

### 2.5 The API in `src/core/target_key.rs` (item `design-key`, merged)

The API is a module of its own (`pub mod target_key`, `src/lib.rs`), so that
the key does not wait on `src/shaderc/mod.rs`. The signatures below are the
ones in the tree, plus `gles_surf_target_key`, which maps a format to its
per-target key and which both the GL core and the back end use.

```rust
/// The most draw buffers a mixed key carries (the PowerVR's
/// `backend::DRAW_TARGETS`, RC14).
pub const SHC_MIXED_MAX_TARGETS: usize = 3;

/// Bit 25: the tag of a mixed key ([0:9] and [26:31] clear).
pub const SHC_BLEND_KEY_MIXED_TAG: u32 = 1 << 25;

/// The per-target key of a colour surface format (`GLES_SURF_*`), section
/// 2.1. `None` for the sRGB surface (refused in a mix) and for any format
/// that is not a colour surface.
pub const fn gles_surf_target_key(fmt: u8) -> Option<u32>;

/// The pixel output registers one per-target key's colour takes (section
/// 2.1), or `None` when `t` is not a valid per-target key.
pub const fn shc_target_key_dwords(t: u32) -> Option<u32>;

/// The first pixel output register of each target and the registers the
/// outputs span (section 3), or `None` when they pass the pixel's four
/// registers, `targets` is empty or longer than SHC_MIXED_MAX_TARGETS, or a
/// per-target key is not valid. `start[i]` for i >= targets.len() is 0.
pub const fn shc_mixed_out_layout(targets: &[u32]) -> Option<([u8; SHC_MIXED_MAX_TARGETS], u8)>;

/// The mixed key of draw buffers 0.. (one per-target key each, dense), or
/// `None` when the list is not a mix (section 2.2, conditions 2-5).
pub const fn shc_blend_key_mixed(targets: &[u32]) -> Option<u32>;

/// The per-target keys a mixed key carries and how many; `None` for any
/// key that is not a canonical mixed key (every other key, section 2.3).
pub const fn shc_blend_key_mixed_targets(key: u32) -> Option<([u32; SHC_MIXED_MAX_TARGETS], usize)>;

/// `shc_blend_key_mixed_targets(key).is_some()`.
pub const fn shc_blend_key_is_mixed(key: u32) -> bool;
```

Round trip: for every list `l` with `shc_blend_key_mixed(l) == Some(k)`,
`shc_blend_key_mixed_targets(k)` gives `l` back (unused entries 0). The
slot codes are private (`const fn` helpers in the same file); every user
goes through the items above. `const fn` because the GL core's tests
and the back end compare constants; the bodies need only loops and
matches.

### 2.6 Four draw buffers: the mixed key past three targets (RC14)

**As built (plan #325 item mrt4-key).** The fourth slot went into the
32-bit key at [26:30] rather than into the 64-bit multi key designed
below. The objection below, that "[26:31] must stay zero for the tag
argument", does not hold. Section 2.3 tells a mixed key apart by [0:9]
clear and bit 25 set. A blend key's [0:4] is a blend factor (never 0), an
integer target's [5:6] is its channel count (never 0), and
`SHC_BLEND_KEY_SRGB_ENCODED` has bit 25 clear. Nothing reads [26:31] of a
mixed key: the compiler takes a mixed key before it decodes a blend
(`chain::build_fragment_for`), and the back end, the GL core's variant
cache and the online cache compare whole keys. `tests/mixed_key_no_collision.rs`
and the bit-flip sweep of `tests/pvr_mixed_key_spec.rs` pin this. The key
therefore stays a `u32`: no `blend_key_hi`, no `u64` `blend_variant` and no
ABI change. `SHC_MIXED_MAX_TARGETS` is 4, and a three-target key keeps its
value. A four-target list has a layout, and so a key, within the pixel's
four output registers and, since the budget lift (plan #325 item
mrt4-budget-lift, inv-mrt4-budget step 4), past them: its last one, two or
three targets spill to tile buffers (section 2.6.3). The 64-bit multi key below
stays the design for blended or masked draws of several targets
(`docs/notes/pvr-blend-multi.md`). Host test: `tests/es3_pvr_mrt4_mixed.rs`.
The text below is the earlier design, kept for that half.

State on the integration tip: the 64-bit multi key and its decoder exist
(`shc_blend_key_multi`, `shc_blend_key_multi_slots`, `shc_blend_key_needs_multi`
in `src/core/target_key.rs`, item `blend-key-multi`), and the online compiler has
`MultiKey`, `build_fragment_multi` and `compile_fragment_multi` over it
(item `pvr-blend-builder`), but no draw uses them: the record holds only the
key's low half and there is no ABI `blend_key_hi`. The four-target
framework (the knob, `PVR_RENDER_MAX_RT` 4, the fourth PBE state, four-output
EOT, the output-register layout) is described in
[mrt4-v3d-pvr.md](mrt4-v3d-pvr.md) section 2. The blend-free four-target
mix is built as the 32-bit key of the "As built" paragraph above (the text
that follows is the earlier design, kept for the blended or masked half): a
four-target mixed list has a key (`SHC_MIXED_MAX_TARGETS` is 4,
`shc_blend_key_mixed` returns it, slot 3 at [26:30]). The back end draws it
and refuses only what section 5 lists. `REFUSE_MIX_TARGETS` survives in
`src/core/gpu/pvr/target_keys.rs` for a draw-buffer list wider than
`SHC_MIXED_MAX_TARGETS` (`slot_target_keys`); no list of `GLES_MAX_TARGETS`
reaches it.
This section is the design that lifts that, and the draws it still
refuses. It is the blend-free half only: `docs/notes/pvr-blend-multi.md`
section 3.2 owns the key layout and section 3.3 decides that "any draw of
four targets of non-uniform class" is a multi key, with a zero blend word
and zero masks here. Blend and colour masks stay refused as in section 5;
sRGB slots stay refused (`srgb-mix-note` owns them).

#### 2.6.1 The slot encoding

The four-target mixed key is the 64-bit multi key (`blend-key-multi`
builds it in `src/core/target_key.rs`):

| bits | holds |
|---|---|
| [0:25] | the blend word: **zero** (no blend, the replace state) |
| [26:34], [35:43], [44:52], [53:61] | slot 0..3, 9 bits each, slot `i` at `26 + 9 i` |
| [62] | reserved, 0 |
| [63] | multi tag, 1 |

A slot is `code | mask << 5`. `code` is section 2.2's 5-bit slot code,
unchanged (`0x10` RGBA8, `0x14` RGBA16F, `0x18` R16F, `0x1C` R32F, and
`(t >> 5) & 0x1f` for an integer layout). `mask` (slot bits 5..8, a set
bit disables a channel) is **zero**: every channel is written. Codes
`0x04`, `0x08`, `0x0C` stay unused (sRGB). Slots are dense from slot 0 and
conditions 2 and 4 of section 2.2 carry over: at least one integer
layout, and not all the same one (one layout everywhere keeps the
`shc_blend_key_int_rt` key). A `GL_NONE` gap would be a zero code in the
multi key's grammar, but this design does not use it: the GL core builds
no key for a gap (`src/gl/target_keys.rs:39-41`) and the back end refuses
it (`REFUSE_GL_NONE`, `src/core/gpu/pvr/target_keys.rs:50-52`); `pvr-r09` owns
gaps.

Worked values, computed from the formula (the constructor's tests pin
them): RGBA8, R32UI, R32I, R8UI is slots `0x10, 0x09, 0x19, 0x01`, key
`0x8021_9048_4000_0000`; RGBA8, RGBA8, RGBA8, R32UI is slots `0x10, 0x10,
0x10, 0x09`, key `0x8121_0080_4000_0000`.

#### 2.6.2 How the 3-slot key maps onto it

The 3-slot key (bit 25 tag, slot `i` at `10 + 5 i`, section 2.2) **keeps
its value** for two and three targets: every key, record and test of
sections 2 to 6 is unchanged and `shc_blend_key_mixed` stays their
constructor. Only a four-target list builds a multi key.
`pvr-blend-multi.md` 3.3 says the 3-slot key "keeps its value until
`pvr-mixed4` moves it into the multi key"; this design decides **not to
move it**: moving it re-spells the same list, changes
`tests/gl_blend_key_pin.rs`, the worked keys of section 2.2 and every
fixture that carries the key, and gains nothing. The multi decoder is
canonical, so it rejects a multi key of two or three slots that a legacy
key expresses: no list has two spellings. The two keys share the slot
code, so one function reads either:

```text
list(key) = bit 63 clear: shc_blend_key_mixed_targets(key as u32)   // 2 or 3 slots
            bit 63 set:   shc_blend_key_multi_slots(key)            // blend word 0,
                                                                    // masks 0, 4 slots
slot code = (key >> (10 + 5 i)) & 0x1f        (3-slot key)
          = (key >> (26 + 9 i)) & 0x1ff, then >> 5 must be 0 (multi key)
```

`slot_key` (`src/core/target_key.rs:43-58`) turns either code into the
per-target key. In code `shc_mixed_out_layout` (`:90`) takes a four-long
list (its array and `SHC_MIXED_MAX_TARGETS` widen to 4) while
`shc_blend_key_mixed` (`:118`) keeps a limit of 3 of its own, so a
four-element list does not build a 3-slot key, and
`shc_blend_key_mixed_targets` (`:148`) returns `None` for a key with
bit 63 (its `key >> 26 != 0` test at `:149` already does).

#### 2.6.3 The four-register budget

A pixel has four 32-bit output registers (`mrt_layout::OUTPUT_REGS`,
`register_layout`, `src/core/gpu/pvr/mrt_layout.rs`; mrt4-v3d-pvr.md section 2.3).
`register_layout` and section 3's rule (`shc_mixed_out_layout`,
`src/core/target_key.rs:283`) take a target's dwords in draw-buffer order, put
one of two or more dwords on an even register, refuse one that ends past
register 3, and never back-fill. So four RGBA8-class targets (one dword
each) fit in registers 0-3, and a wider format takes a pair (RGBA16F, RG32,
RGBA16I/UI) or all four (RGBA32): RGBA16F beside two RGBA8 fits (pair at
0-1, then 2 and 3), RGBA16F x2 fits, RGBA32F alone fits. Four targets fit
**only when every target takes one dword**: start `0, 1, 2, 3`, span 4, no
hole (`(1, 1, 1, 1)` is the only list of four that fits; checked by
enumerating dword counts 1, 2 and 4). The dword count is `ShcIntRt::dwords`
(`src/shaderc/mod.rs:253-256`) or 2 for RGBA16F:

| one dword (fits) | two or four dwords (four targets do not fit: the last ones spill since the budget lift, below) |
|---|---|
| RGBA8 (`0x10`), R16F (`0x18`), R32F (`0x1C`) | RGBA16F (`0x14`, 2) |
| R8, R16, R32 UI/I | RG32UI/I (2), RGBA16UI/I (2) |
| RG8, RG16 UI/I | RGBA32UI/I (4) |
| RGBA8UI/I, RGB10_A2UI | |

Over budget, unless the list spills (one integer layout, or a mix since the
budget lift below), is **GL_FRAMEBUFFER_UNSUPPORTED** at
glCheckFramebufferStatus, not a short draw: `pvr_output_budget_ok`
(`src/gl/framebuffer.rs`, `gpu-powervr` builds), called from the completeness
check. It applies only where `backend::draw_targets()` is 4 and the list
reaches the fourth slot; up to three draw buffers keep the back end's own
answers. A draw or clear into such a framebuffer is refused as an incomplete
framebuffer (GL_INVALID_FRAMEBUFFER_OPERATION, no kick). The tests:
`tests/es3_mrt4_spill_pvr.rs` (over-budget colour sets that are no mix give
GL_FRAMEBUFFER_UNSUPPORTED; its pins assert the refusal through
`assert_refused_over_budget`) and `tests/es3_mrt4_budget_pvr.rs` (the fifteen
`OVER` rows against `register_layout`). Four attachments of ONE integer
layout are not held to the budget: `pvr::backend::int_targets_drawn` draws
them with the later ones stored to tile buffers and loaded back by the
end-of-tile program (`tests/pvr_int_spill.rs`).

What the budget counts (`pvr_output_budget_ok`, `src/gl/framebuffer.rs:1090`,
called at `:1031`): the code reads the framebuffer's draw-buffer table and
counts the attachments the draw buffers **write** (a slot is written when
`i < num_draw_buf`, `draw_buf[i] >= 0` and its attachment is present); a slot
that writes nothing before a written one, leading ones included, takes one
register, as the end-of-tile emit's `out_shift` does. Slots after the last
written one count nothing, and a list that does not reach the fourth slot is
not held to the budget. That is the tree's fbo-db-default state (a fresh
framebuffer's table is `COLOR_ATTACHMENT0, NONE, NONE, NONE`), so four
attached RGBA16F are COMPLETE until `glDrawBuffers` names all four.

Pinned by `tests/es3_mrt4_budget_pvr.rs`
`budget_counts_the_attachments_the_draw_buffers_name` (`:1060`: RGBA16F x4
with the default list is COMPLETE, `glDrawBuffers(4, ..)` makes it
UNSUPPORTED, `glDrawBuffers(3, ..)` COMPLETE again, four again UNSUPPORTED),
with `over_budget_framebuffer_statuses` (`:1028`, every `OVER` row's status)
and `lifted_mixes_are_drawn_spilled` (`:1368`) for the rows the budget lift
completes.

**The budget lift (plan #325 item mrt4-budget-lift, inv-mrt4-budget step
4).** A four-target **mix** past the registers is no longer
GL_FRAMEBUFFER_UNSUPPORTED: it spills, as lists of two and three already
did. The pieces:

- **The key** (`src/core/target_key.rs`): `spill_has_program` admits four
  targets with the last one, two or three spilled (`eot4_tb`, `eot4_tb2`,
  `eot4_tb3`, all captured), so `shc_mixed_layout` gives such a list a
  layout and `shc_blend_key_mixed` a key. The key itself is unchanged: the
  spilled slots follow from the per-target list by section 3's walk, and
  `ShcMixedLayout::spilled_slots(n)` / `is_spilled(n, i)` name them (the
  last `spilled` of the `n`). Nothing new is encoded, so every existing
  key, record and fixture keeps its value.
- **Completeness** (`src/gl/framebuffer.rs` `pvr_output_budget_ok`): a
  four-target list that `mrt_layout::register_layout` refuses is still
  complete when it is one integer layout (as before) or a dense mix with a
  mixed key (`pvr_mix_spills`: every written slot has a per-target key,
  `gles_surf_mixed_target_key`, and `shc_blend_key_mixed` of the four is
  `Some`). Still GL_FRAMEBUFFER_UNSUPPORTED: four of ONE float class
  (four RGBA16F: no mixed key, and the per-class program does not spill two
  targets), a list with a format no per-target key carries (RGBA32F,
  RG32F, R11F_G11F_B10F beside others), and a GL_NONE gap before the
  fourth written slot.
- **The back end** (`src/pvr/backend.rs`, `src/core/gpu/pvr/target_keys.rs`): no
  new emit code. `draw_target_keys` / `draw_mixed_key` now give the list
  its key, `int_targets_drawn` accepts the draw under a record whose
  `num_outputs` and `num_tile_buffers` are the layout's, the program
  stores the spilled targets (`chain::target_layout`, item
  mrt4-mix-backend), and the end-of-tile emit reads them back from tile
  buffers 0.. through the four-target program (`frame_spills_per_target`,
  `spill_emit_program`, item mrt4-mix-backend). Each spilled target's PBE
  state has `source_pos` 0 and its own `mrt_index`.
- **A clear of a spilled target is refused by name**
  (`target_keys::REFUSE_SPILLED_CLEAR`, `backend.rs`
  `spilled_clear_refused`): a glClear or glClearBuffer (alone, or pending
  and fused into the next draw) that writes a channel of a slot the
  four-target mix spills. The clear programs write output registers, and
  the end-of-tile program stores a spilled target from its tile buffer,
  which no clear fills, so the clear would store stale tile-buffer
  contents. The pending clear is not recorded and the flush raises
  GL_INVALID_OPERATION; nothing is kicked. A clear of a target in the
  registers is drawn: its frame runs no program that fills a tile buffer,
  so the end-of-tile emit stops before the spilled targets and they are
  not stored (they keep their pixels; the log line "needs output register
  N of 4: not emitted" names it once).

Host tests: `tests/es3_mrt4_spill_pvr.rs`
(`four_target_mixes_past_the_registers_are_drawn_spilled`,
`a_clear_of_a_spilled_target_is_refused_by_name`),
`tests/es3_mrt4_formats_pvr.rs` (RG16F and RGB10_A2 at attachment 3,
`four_wide_target_mixes_past_the_registers_are_drawn`: four 128-bit
targets of two integer layouts, RGBA32UI before RGBA8, RGBA16F and R32I),
`tests/es3_mrt4_budget_pvr.rs` (`lifted_mixes_are_drawn_spilled`,
`lifted_mixes_clear_only_the_targets_in_the_registers`: the eleven OVER
mixes) and `tests/es3_pvr_mrt4_mixed.rs` (the program compiled under the
key stores what the per-target list does). Host dEQP-GLES3
`fragment_out` on the PowerVR: GL_INVALID_FRAMEBUFFER_OPERATION 22 -> 0
(HOST-ONLY).

Left open (not in the lift): the frame's load does not fill a tile
buffer, so a draw that does not cover every pixel of a spilled target
stores the tile buffer's stale contents for the uncovered ones; this holds
for the two- and three-target spills too. A clear of a spilled target of
two or three targets is not refused either: `record_slot_clear_quad`
leaves it uncleared with the log line "no output registers for it, not
cleared". See also `docs/notes/pvr-mrt4-budget.md`.

#### 2.6.4 Consumers that must change

Status against the tree. "Done" names the symbol that does it; "open" is
work for the blended or masked multi key, not for the blend-free mix.

| change | status and where | owner |
|---|---|---|
| the multi constructor and decoder; `shc_mixed_out_layout` and `shc_blend_key_mixed_targets` over four slots | done: `shc_blend_key_multi`, `shc_blend_key_multi_slots`, `shc_blend_key_needs_multi`; `shc_mixed_out_layout`, `shc_blend_key_mixed_targets` and `shc_blend_key_mixed` take `SHC_MIXED_MAX_TARGETS` (4), slot 3 at `shc_mixed_slot_shift(3)` = 26 (`src/core/target_key.rs`) | `blend-key-multi`, `mrt4-key` |
| `ShcShader::blend_key_hi`, `blend_variant` taking a `u64` key, the program cache key and `ProgFsVariant::blend_key`, the ABI pins | open: none of it exists; the record's `blend_key` is a `u32` and `compile_fragment_multi` stores `key as u32` (`src/abi_layout.rs`, `src/abi_layout_check.c`, `include/gles_shaderc.h`; `pvr-blend-multi.md` 3.4) | item B of `pvr-blend-multi.md`; its `src/gl/draw.rs` parts are #361's |
| key construction: `draw_target_keys` admits a fourth present slot; `draw_mixed_key` gives the key of four targets | done as a `u32` key: `gl::target_keys::draw_target_keys` returns `None` only past `SHC_MIXED_MAX_TARGETS`; `draw_mixed_key` returns `shc_blend_key_mixed`. A `u64` multi key from it is open, with the ABI row above | #361 (target keys) |
| `current_blend_key` takes the mixed key for several targets | done for the 32-bit key: `current_blend_key` returns `draw_mixed_key(c)` under `several_targets`. Widening it to `u64` is open with the ABI row | #361 |
| the back end draws four mixed targets and keeps the register refusal | done: `pvr::target_keys::draw_target_keys`, `slot_target_keys` and `draw_mixed_key` take four slots; a layout past the four output registers spills (`draw_spilled_slots`, `spilled_slots_drawn`; `REFUSE_FOUR_REGISTERS` stays for a layout no table gives); `int_targets_drawn` compares the draw's key with `fs.blend_key` as a `u32`; `mix_clear_refused` takes the back end's `eot_pairs` | `pvr/backend.rs`; #350 / #325 |
| `REFUSE_MIX_TARGETS` | not deleted: it stays in `src/core/gpu/pvr/target_keys.rs` for a list wider than `SHC_MIXED_MAX_TARGETS` and keeps its log arm in `pvr_backend_draw`'s refusal match. Four-target EOT, PBE state and `eot_pairs` exist (`pvr-backend`) | `pvr/backend.rs`; #350 / #325 |
| the online compiler: `mixed_key_targets` decodes the mixed key; a multi key is built by `compile_fragment_multi` / `build_fragment_multi` over `MultiKey::decode` | done for the mixed key (`mixed_key_targets` through `shc_blend_key_mixed_targets`; `compile_fragment_for` takes a mixed key before it decodes a blend) and for the multi key as a separate entry (`compile_fragment_multi`). Open: `build_fragment_for` and `compile_fragment_for` do not take the wider key, and the record keeps only the low half | `pvr-blend-builder` for the key; `src/pvr/**` readers #350 / #325 |
| `replace_class` recognises only the one-class replace key; `MAX_PACK_TARGETS` is `GLES_MAX_TARGETS` (4); `target_layout` lays four targets, spilling past the registers | unchanged and true: `replace_class`, `MAX_PACK_TARGETS`, `target_layout` in `src/shaderc/online/powervr/chain.rs` | unchanged |

Packing is unchanged: `TargetPack::Int` or `TargetPack::Class` per slot
(`mixed_key_targets`), written at `start[i] = i`, `num_outputs` 4 when the
four fit the registers.

#### 2.6.5 Tests that flip, and tests to add

- Done: `tests/es3_mrt4_formats_pvr.rs`,
  `integer_attachment_3_beside_rgba8_draws`, was `#[ignore]`d for the
  refused draw; it runs, with no `#[ignore]` left in that file (the two
  sRGB ignores that were cited there are gone too). The fix is the
  four-slot 32-bit key (item `mrt4-key`, plan #325).
- `tests/pvr_mixed_key_spec.rs` keeps one `#[ignore]`,
  `signed_rgb10_a2_is_not_a_valid_target_ignored` (signed RGB10_A2); it
  concerns the slot code, not the count. Its sweeps cover one- to
  four-target lists against `mrt_layout`
  (`registers_match_mrt_layout_for_every_list`,
  `production_agrees_with_the_model_for_every_list`).
- Done: `src/core/gpu/pvr/target_keys.rs` tests `four_target_mix` and
  `four_targets_past_four_registers_spill` pin the four-slot key and its
  spill; the file no longer pins a refusal for four targets
  (`REFUSE_MIX_TARGETS` is only checked as a prefix-extension of
  `REFUSE_NOT_A_MIX`).
- Done: `src/core/target_key.rs` tests `four_target_key`,
  `four_targets_past_four_registers_spill`, `multi_round_trip`,
  `multi_refusals` and `legacy_keys_unchanged_and_untagged`;
  `tests/es3_pvr_mrt4_mixed.rs` and `tests/pvr_multi_key_mix4.rs` pin the
  key, the compiler record and the draw of four mixed targets;
  `tests/mixed_key_no_collision.rs` pins the tag argument.
- Open: a 64-bit multi key reaching a draw (blend or mask beside an
  integer target) has no test because no draw builds one yet.

## 3. The output registers

One rule, used by the compiler, the back end's acceptance and the emit:

```
next = 0
for each target i in draw-buffer order:
    d = shc_target_key_dwords(t[i])        // = surf_out_dwords(format of i)
    s = next
    if d >= 2 and s is odd: s += 1         // a 64- or 128-bit source on an even register
    if s + d > 4: no layout (refused)
    start[i] = s
    next = s + d
span = next
```

This is the emit's walk (`backend.rs:8672-8700`: `spos = out_regs`, `regs
>= 2 && spos & 1 != 0` moves it up, `spos + regs > PVR_BACKEND_MAX_OUT_REGS`
does not emit) with the tile-buffer branch left out: a mixed program never
spills a target to a tile buffer, so a mix that needs one is refused. It
is not Mesa's first fit (`pvr_mrt_alloc_from_buffer` would put RGBA8,
RG32UI, RGBA8 at 0, 2, 1); yakogl's emit is sequential, so the program
follows the emit, and a later target never fills an alignment hole.

The program writes target `i`'s packed dwords to pixel output registers
`start[i] .. start[i] + d - 1` (special registers `PIXOUT0 + start[i]` ..,
`assemble::PIXOUT0` = 32, `assemble.rs:1176`). A hole left by the alignment
is not written; the emit never reads it. The record's `num_outputs` is
`span`. The emit gives attachment `i` `source_pos = start[i]` and
`mrt_index` = its emit index (`i` when no slot is empty, which a mix
guarantees).

Examples:

| draw buffers | start | span | registers |
|---|---|---|---|
| RGBA8, R32UI | 0, 1 | 2 | r0 RGBA8, r1 R32UI |
| R32UI, R32I | 0, 1 | 2 | r0, r1 |
| RGBA8, RG32UI | 0, 2 | 4 | r0 RGBA8, r1 hole, r2-r3 RG32UI |
| RG32UI, RGBA8 | 0, 2 | 3 | r0-r1, r2 |
| R32UI, RGBA16F | 0, 2 | 4 | r0, r1 hole, r2-r3 halves |
| RGBA8, R32I, RGBA16F | 0, 1, 2 | 4 | r0, r1, r2-r3 |
| RGBA16F, R32UI, RGBA8 | 0, 2, 3 | 4 | r0-r1, r2, r3 |
| RGBA8, RGBA32UI | - | - | refused: RGBA32UI would take r2-r5 |
| RGBA32UI, R8UI | - | - | refused: r4 does not exist |

Limit: four registers in all (CR_USC_PIXEL_OUTPUT_CTRL is programmed for
four, `backend.rs:8804-8808`). So an RGBA32I/UI target is never drawn in
a mix: it takes all four registers alone, and a mix has two targets at
least. dEQP's `common.modf` `vec3` / `vec4` cases (two
RGBA32UI) stay refused for the same reason in the one-layout path; this
design does not change that (tile buffers would).

### 3.1 What each target's dwords hold

The compiler packs the colour output at location `i` for target `i`
(Mesa's per-location `pack_to_format`, section 1), exactly as the
one-target variant of that target packs its one output:

- **Integer layout**: `pack_int_output`'s fields with no mask
  (`chain.rs:939-982`): 32-bit channels copied, narrower ones masked,
  shifted and or-ed, RGB10_A2UI as one 10/10/10/2 dword. No conversion.
- **RGBA8**: the four components through `pck` u8888, scaled (clamp to
  [0, 1], to 0..255), one dword, as `build_fragment_shader_outputs` does
  (`assemble.rs:1622-1625`, `build_pck_u8888`).
- **RGBA16F**: `pck` f16f16, repeat 2, of R, G into the first dword and B, A
  into the second, unscaled (`assemble.rs:1444-1445`).
- **R16F**: `pck` f16f16, repeat 1, of R (`assemble.rs:1446`).
- **R32F**: R as it is, no pack (`assemble.rs:1437`, `SHC_RT_F32 => 0`).

A location with no written output leaves its target's registers unwritten
(ES 3.0 leaves that attachment undefined). An output at a location past
the last target is dropped (no draw buffer takes it). Each register is
written once, in ascending register order; the last write ends the program;
a shader that discards does its kill test and feedback before the writes,
as `build_fragment_shader_packed` orders them (`assemble.rs:1689-1757`).
`docs/notes/pvr-int-output-alu.md` section 3 holds: the packs read only the
lanes a value has (lanes past the declared width repeat lane 0).

### 3.2 The compiler's API (items `chain-core` and `chain-pack`; pending)

Not in the tree yet: `chain-core` is in review and `chain-pack` is to come,
so `TargetOut`, `build_fragment_shader_targets`, `build_fragment_for_targets`
and `BuiltFragment::target_regs` below are the design's names, not merged
code. What exists today for the compiler's side is the pins of the programs
that must not move (`tests/pvr_fragment_bytes_pin.rs`, section 6) and the
host byte model that will run the mixed programs (`tests/usc_exec`, with
`take_pixout_writes`).

`chain-core`, written against the per-target keys of section 2.1 only:

```rust
// src/shaderc/online/powervr/assemble.rs
/// One target of a mixed program: its per-target key, its first pixel
/// output register, and its colour -- the packed dwords (the first
/// `dwords` entries) for an integer target, the four components for a
/// float or unorm one.
pub struct TargetOut {
    pub key: u32,
    pub start: u16,
    pub src: [(super::sel::Bank, u16); 4],
}

/// The fragment program of a mixed key: each target's colour packed for
/// its class (section 3.1) and written to its own registers, the kill test
/// and feedback of a shader that discards before the writes, the last write
/// ending the program. Returns the bytes written and the temporaries.
pub fn build_fragment_shader_targets(
    iterated: &[super::fragment::Iterated],
    arithmetic: &[super::sel::SelGroup],
    outs: &[TargetOut],
    discard: Option<u16>,
    free: u16,
    buf: &mut [u8],
) -> Result<(usize, u16), BuildError>;

// src/shaderc/online/powervr/chain.rs
/// `build_fragment_for` for draw buffers `targets`: (per-target key, first
/// pixel output register) each, in draw-buffer order. The same body as
/// `build_fragment_for` (one inner function taking `Option<&[(u32, u8)]>`),
/// not a copy.
pub fn build_fragment_for_targets<'a>(
    m: &'a ir::Module<'a>,
    limits: Limits,
    a: &'a Arena<'a>,
    buf: &mut [u8],
    targets: &[(u32, u8)],
) -> Result<BuiltFragment<'a>, ChainError>;
```

`BuiltFragment` gains `pub target_regs: Option<u8>`: the span, set only by
the mixed path. The integer packing is `pack_int_output`'s per-output body
moved into a helper both use, so the one-layout variant's bytes do not
change (its tests in `tests/es3_pvr_modf.rs` and `tests/es3_int_rt.rs` hold
them).

`chain-pack` wires the key: in `build_fragment_for`, **before**
`ShcIntRt::of_key` and before `Blend::from_key`,
`shc_blend_key_mixed_targets(blend_key)` -> `shc_mixed_out_layout` -> the
`(key, start)` list -> the mixed path. `compile_fragment_for`
(`chain.rs:1391-1497`), when `target_regs` is `Some(r)`: `sh.blend_key =
blend_key`, `sh.num_outputs = r`, `sh.uses_fbfetch = 0`.

Refused by the compiler, `ChainError::Build(BuildError::Unsupported(..))`
with these strings:

- `"gl_FragDepth with an integer render target"` (the string that exists,
  `chain.rs:393`, reused for a mixed key);
- `"alpha-to-one with an integer colour attachment beside another"`;
- `"an output other than a colour at the draw's locations with mixed targets"`
  for any output slot that is not `FragColor` (the sample mask and other
  special outputs are not packed per target).

## 4. The GL core (item `gl-key`)

Merged: `src/gl/target_keys.rs` (`pub mod target_keys`, `src/gl/mod.rs`),
not yet called by `current_blend_key`:

```rust
/// The per-target keys of the context's draw buffers, dense from the frame's
/// own attachment, and how many; `None` for a gap, an sRGB target (no
/// per-target key), more than `SHC_MIXED_MAX_TARGETS`, or no target.
pub fn draw_target_keys(c: &GlContext) -> Option<([u32; SHC_MIXED_MAX_TARGETS], usize)>;

/// `shc_blend_key_mixed` of `draw_target_keys`; `None` for one target, no
/// integer target, one integer layout everywhere, or no keys.
pub fn draw_mixed_key(c: &GlContext) -> Option<u32>;
```

Pending (`gl-key`): `current_blend_key` (`src/gl/draw.rs`, `fn
current_blend_key(c: &GlContext) -> u32`) tries `draw_mixed_key` **first**,
before the integer branch, for a draw with several targets
(`several_targets`). Slot `i` is attachment `frame_attachment + i`
(`resolve_targets`); its per-target key is `gles_surf_target_key(format)`
(an integer format through `gles_surf_int_layout`, every other through
`gles_surf_rt_class`). An sRGB slot, a `GL_NONE` slot before the last
target, or a list that is not a mix: no mixed key, the function goes on as
today. The mixed key carries neither the blend state nor the colour mask:
those are the back end's to refuse (section 5), so a blended or masked mix
compiles the plain mixed program and is refused at the draw, by name,
rather than drawn with a variant of attachment 0. The stencil-only
`discard` override replaces the key with attachment 0's KEEP key as today;
such a draw is refused by the back end's fallback string.

Pinned today: `tests/gl_blend_key_pin.rs` holds the keys of every draw that
is not a mix (one target, several RGBA8 or sRGB, one integer layout), so
`gl-key` must leave them unchanged. `tests/gles_surf_class_pin.rs` holds the
format to class and layout map both sides read.

## 5. The back end (item `pvr-accept`)

Merged: `src/core/gpu/pvr/target_keys.rs` (`pub mod target_keys`, `src/pvr/mod.rs`),
the refusal lines and the per-draw key list, not yet called by
`pvr_backend_draw`:

```rust
pub const REFUSE_GL_NONE: &str =
    "yakogl/pvr: draw refused: a GL_NONE draw buffer between an integer colour attachment and another (not built)";
pub const REFUSE_SRGB: &str =
    "yakogl/pvr: draw refused: an SRGB8_ALPHA8 colour attachment beside an integer one (not built)";
pub const REFUSE_FOUR_REGISTERS: &str =
    "yakogl/pvr: draw refused: integer and other colour attachments past the pixel's four output registers";
pub const REFUSE_NOT_A_MIX: &str =
    "yakogl/pvr: draw refused: an integer colour attachment beside another colour attachment";

/// Err is one of the lines above, checked in the order GL_NONE gap, sRGB,
/// four registers (more than three targets, or `shc_mixed_out_layout` None);
/// a format without a per-target key gives REFUSE_NOT_A_MIX.
pub fn draw_target_keys(d: &GlesDraw) -> Result<([u32; SHC_MIXED_MAX_TARGETS], usize), &'static str>;
/// `shc_blend_key_mixed` of `draw_target_keys`; Err(REFUSE_NOT_A_MIX) when
/// the list is not a mix.
pub fn draw_mixed_key(d: &GlesDraw) -> Result<u32, &'static str>;
```

The GL side (`gl::target_keys::draw_mixed_key`) and this one are written
separately; `target-keys-parity` is the item that ties them.

Pending (`pvr-accept`, `pvr-clear-load`): the block at `backend.rs:5848-5860` becomes, for a draw with more than one
target and an integer one among them:

1. `several_int_targets_drawn(d, fs)`: drawn, unchanged.
2. Else the checks below in this order; the first that fails logs its
   line (`glog_once!`, each its own literal) and returns `-ENOTSUP`.
3. All pass: drawn. The emit is not changed (section 1).

`several_int_targets_drawn` stays as it is; the new test sits in a new
`pub fn mixed_targets_drawn(d: &GlesDraw, fs: Option<&ShcShader>) ->
Result<(), &'static str>` (the `Err` is the reason; the caller logs the
matching literal) so the tests can call it as `tests/es3_pvr_modf.rs`
calls the one-layout helper.

The refused cases and their exact log lines, in check order:

| case | log line |
|---|---|
| a slot with no target (`gpu` 0) before the last target | `yakogl/pvr: draw refused: a GL_NONE draw buffer between an integer colour attachment and another (not built)` |
| an SRGB8_ALPHA8 attachment in the mix | `yakogl/pvr: draw refused: an SRGB8_ALPHA8 colour attachment beside an integer one (not built)` |
| the layout passes four registers (section 3; any RGBA32I/UI in a mix) | `yakogl/pvr: draw refused: integer and other colour attachments past the pixel's four output registers` |
| a colour clear (`do_clear`, alone, a quad or fused into the draw) under a mask that keeps some channels of an attachment past the first, or of an integer attachment 0 (`mix_clear_refused`; a float attachment 0 takes the masked clear program and is drawn; checked before the draw's other refusals) | `yakogl/pvr: clear refused: a colour mask that keeps some channels of a colour attachment beside an integer one (not built)` (`REFUSE_MIX_CLEAR_MASK`) |
| blending enabled (`d.blend`) | `yakogl/pvr: draw refused: blending with an integer colour attachment beside another (not built)` |
| a colour mask that keeps some channels (`d.color_mask & 0xf` neither 0 nor `0xf`), which covers every mask that keeps only some of an integer target's channels | `yakogl/pvr: draw refused: a colour mask that keeps some channels, with an integer colour attachment beside another (not built)` |
| the program is not the mix's: `fs.blend_key != shc_blend_key_mixed(&per_target_keys(d))` or `fs.num_outputs != span` (a missing variant, the stencil-only KEEP key, a program compiled for another list) | `yakogl/pvr: draw refused: an integer colour attachment beside another colour attachment` (the line that exists) |

Why refuse rather than build, for now:

- **Masks.** A mask that keeps some channels needs the program to read the
  pixel and keep the masked bits per target (`pack_int_output` does it for
  one layout with `olchk` reads); for a mix it is that per target, plus the
  float classes' masked writes the blend tail makes. GL's mask is global
  in ES 3.0, so it reaches every target. Not built; refused. A mask of no
  channels is the ISP's (`color_write` false) and is drawn.
- **Blending.** ES 3.0 4.1.7 blends the float and unorm targets and skips
  the integer ones; the blend tail (`blend.rs`) blends one colour of one
  class. Not built; refused.
- **Clears.** A clear of a mix is drawn, each attachment in its own class
  at its registers (`pvr-clear-load`): the background object's
  (`mrt_clear_dwords`, `mrt_clear_registers`), or, past what it carries,
  a quad per attachment over the frame's load of every attachment
  (`clear_by_target_quads`, `record_clear_quad`, also for a scissored
  glClear). Under a mask that keeps some channels the per-attachment clear
  programs cannot keep the others (they write every channel), and an
  integer attachment 0 has no masked program: refused, as above.

The per-target keys of a draw come from the formats with the same mapping
as the GL core (section 4); a helper next to `surf_out_dwords` gives them,
and a host test checks `shc_target_key_dwords(key_of(fmt)) ==
surf_out_dwords(fmt)` for every non-sRGB colour format, so the program's
layout and the emit's cannot drift apart.

## 6. Tests

Run each with the feature set in its header; for all of these it is
`--no-default-features --features host-test,gpu-powervr,shaderc-online`.

### 6.1 Pins already in the tree

| file | holds |
|---|---|
| `src/core/target_key.rs` `tests` | the keys and layouts of sections 2.2 and 3 through the functions of section 2.5 |
| `tests/pvr_mixed_key_spec.rs` | an independent model of sections 2.1-2.3 and 3, checked against the worked keys, `pvr::mrt_layout::layout` and the existing key shapes (it checks the model, not the real functions) |
| `tests/pvr_mrt_layout_mesa.rs` | `mrt_layout::layout` against a port of Mesa's allocator: equal starts wherever both fit, the differences pinned (section 3: no back-filling) |
| `tests/pvr_pbe_mixed_words.rs` | PBE STATE_WORD1 of the three mixes (RGBA8 + R32UI, RGBA8 + RG32UI, RGBA16F + R32UI + RGBA8) through csbgen against Mesa's field values |
| `tests/usc_exec_writes.rs`, `tests/usc_exec_pck_model.rs` | the host byte model's ordered pixel-output write log and its half-float / coverage models, which the mixed program tests will read |
| `tests/gl_blend_key_pin.rs` | the keys of draws that are not mixes (section 4) |
| `tests/gles_surf_class_pin.rs` | the format to class and layout map behind `gles_surf_target_key` |
| `tests/pvr_fragment_bytes_pin.rs` | the bytes of the single-class programs the mixed variant must not move (section 3.2) |
| `tests/es3_pvr_mixed_shapes.rs` | what the compiler does today with the dEQP `fragment_out` / `modf` output shapes under keys 0 and the integer key |
| `tests/es3_int_mixed_other_gpus.rs` | the V3D and GC7000UL handling of RGBA8 + R32UI and R32UI + R32I, which must not change |

### 6.2 Pending

- **`src/core/target_key.rs` `tests`** (`design-key`, merged): the four worked keys
  of section 2.2; the round trip; `None` for one target, for no integer
  target, for one layout everywhere, for a gap, for an invalid per-target
  key (a masked integer key, a blend key, the sRGB class), for a list past
  four registers (RGBA8 + RGBA32UI); `shc_blend_key_is_mixed` false for
  every key the existing sweeps build (blend x mask x class, the sRGB keys,
  the integer keys with every mask, `SHC_BLEND_KEY_SRGB_ENCODED`,
  `SHC_BLEND_KEY_KEEP`, `SHC_VIV_KEY_FRONT_FLIPPED`, 0); the layouts of
  the table in section 3.
- **A new mixed-output test** (new; `chain-core` and
  `chain-pack`): the program compiled under the mixed key through
  `compile_fragment_for`, its record checked (`blend_key`, `num_outputs` =
  span, `uses_fbfetch` 0), its bytes run through `usc_exec::run_binary`
  (`tests/usc_exec/mod.rs`, which models `pck` u8888 and f16f16) as
  `tests/es3_int_out_alu_pvr.rs` does:
  - RGBA8 + R32UI (`0x0204_C000`): `out vec4` at 0, `out uint` from
    arithmetic at 1; pixel output 32 the u8888 dword, 33 the uint.
  - two integer layouts, R32UI + R32I (`0x020C_A400`): a highp float
    written as `floatBitsToUint` at 0 and an `int` at 1 (a negative value,
    so the sign bits are checked), the executor's shape for a float and an
    int result; 32 the float's bits, 33 the int.
  - three targets, RGBA8 + R32I + RGBA16F (`0x034C_C000`): 32 the u8888
    dword, 33 the int, 34 and 35 the halves.
  - the hole, RGBA8 + RG32UI (`0x0205_4000`): 32, 34, 35 written once
    each and 33 never.
  - the compiler's refusals of section 3.2 by their strings.
- **`src/pvr/backend_tests.rs`** (`pvr-accept`; the module is `rig_tests`,
  `backend.rs:9658-9660`):
  - `integer_targets_refuse_partial_masks_and_company` (`:5565`) keeps its
    clear-mask half; its RGBA8888 + R32UI draw is drawn when its `fs` is a
    record with the mixed key and `num_outputs` 2, and still refused with
    the fallback line when the `fs` has another key.
  - a new test per refusal of section 5, each asserting its log line.
  - a new test of the end-of-tile words for RGBA8 + R32UI, RGBA8 + RG32UI
    and RGBA16F + R32UI + RGBA8: per emitted attachment, STATE_WORD1's
    `source_pos` [14:15] equal to `start[i]` of `shc_mixed_out_layout`,
    `mrt_index` [16:18] equal to `i`, and the pack mode [7:12] the
    attachment's own (`U8U8U8U8`, `U32`, `U32U32`, `F16F16F16F16`), read
    from `rig.eot_emits()` as the sRGB test does (`:5620-5624`).
- **`tests/es3_int_mrt_alu_pvr.rs`**: `int_alu_next_to_float_lands`
  un-`#[ignore]`d, compiled under the mixed key of (RGBA8 at the float's
  location, R32I or R32UI at the integer's), and its header and the
  `[32, 33]` / `PACKED_F` expectations updated to the per-target packing.
- **`src/gl/draw.rs` tests** (`gl-key`): `current_blend_key` gives the
  mixed key for RGBA8 + R32UI and for R32UI + R32I, the integer key for two
  R32UI (unchanged), the old keys for one target and for several RGBA8 or
  sRGB targets, and no mixed key with a `GL_NONE` gap.

`tests/es3_pvr_modf.rs` does not change: its draws are one layout.

## 7. Open, not in this design

- **dEQP's shapes.** RC1's row says `common.modf` fails because the
  executor binds two integer attachments; `tests/es3_pvr_modf.rs` says
  they are of one layout, which `several_int_targets_drawn` already draws,
  except `vec3` / `vec4` (two RGBA32UI, past four registers, still refused
  in both paths). Which target mixes `fragment_out` and `fbo.color` bind
  is the read-only item `survey-deqp`; the AM62P run of those rows is
  pending after the code lands.
- **Clears and loads of a mixed framebuffer.** Refused (clears) or as for
  every several-attachment frame today: `record_frame_quad`
  (`backend.rs:3868-3931`) reloads attachment 0 alone, so a frame that
  does not start with a clear stores undefined data into attachments 1..
  outside what the draws cover. `survey-emit` reports on it; if dEQP's
  cases depend on either, that is a new item.
- **A mix of float classes without an integer target** (RGBA8 + RGBA16F):
  the key could carry it (condition 4 is what excludes it) but it is not
  RC1 and keeps its path.
- **Tile buffers**, which would lift the four-register limit (RGBA32UI in
  a mix, `modf` `vec3` / `vec4`).
