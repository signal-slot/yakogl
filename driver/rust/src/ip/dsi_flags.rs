// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What a DSI device asks of its host, `mode_flags` as Linux numbers them
//! (include/drm/drm_mipi_dsi.h:116-140). The device states them, the host
//! obeys them (`ip::dw_mipi_dsi`, `ip::samsung_dsim`): the kind of video mode
//! is never the host's choice.

pub const MODE_VIDEO: u32 = 1 << 0;
pub const MODE_VIDEO_BURST: u32 = 1 << 1;
/// Non-burst with sync pulses: a start and an end packet for each sync.
/// Without it (and without burst) only the starts are sent, sync events.
pub const MODE_VIDEO_SYNC_PULSE: u32 = 1 << 2;
pub const MODE_VIDEO_HSE: u32 = 1 << 4;
/// No horizontal sync active (drm_mipi_dsi.h); no host here reads it, kept so
/// a device's flags can be stated whole.
pub const MODE_VIDEO_NO_HSA: u32 = 1 << 7;
pub const MODE_NO_EOT_PACKET: u32 = 1 << 9;
pub const CLOCK_NON_CONTINUOUS: u32 = 1 << 10;
/// What the ADV7533/7535 asks of its host (adv7533.c:152-153; the same four
/// flags in mainline v6.12, adv7533.c:159-160, and in NXP's lf-6.18.20-2.0.0,
/// adv7533.c:188-189): video, non-burst with sync pulses, no EoT packet, HSE
/// packets (dw-mipi-dsi.c never reads the last).
pub const ADV7535: u32 = MODE_VIDEO | MODE_VIDEO_SYNC_PULSE | MODE_NO_EOT_PACKET | MODE_VIDEO_HSE;
