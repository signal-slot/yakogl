/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * A model of the LCDIFv3's shadow load for the host tests: each register
 * access and each look at the clock takes access_ns.
 */
#ifndef LCDIF_MODEL_H
#define LCDIF_MODEL_H

#include "flip_trial.h"

#define PERIOD 16666667ull
#define BASE   0x80000000u
#define FIRST  0x80800000u
#define SECOND 0x81000000u

enum hw {
	HW_REPLACES,
	HW_KEEPS,      /* an address written while a load is pending is dropped */
	HW_QUEUES,     /* it is loaded one frame after the pending one */
	HW_SOMETIMES,  /* it is dropped in the last third of the frame */
	HW_LOSES,      /* it cancels the load: neither address comes */
	HW_STOPPED,    /* no pixel clock */
	HW_EARLY,      /* the address is taken early_ns before the boundary */
};

struct model {
	enum hw hw;
	bool reads_written;
	uint64_t t, frame;
	uint32_t ctrl5, written, pend, queued, active;
	bool has_queued;
	uint32_t access_ns;
	uint32_t early_ns, taken; /* HW_EARLY */
	bool has_taken;
	bool no_vsync_flag;
	uint64_t vsync_after_ns, vsync_frame; /* the VSYNC flag after the boundary */
	uint32_t status;
	uint32_t first_frames; /* what a camera would see: frames that scan FIRST */
};

static struct model model(enum hw hw, bool reads_written)
{
	return (struct model){.hw = hw, .reads_written = reads_written, .ctrl5 = 0x89000000u,
			      .written = BASE, .pend = BASE, .active = BASE, .access_ns = 250u};
}

static void boundary(struct model *m)
{
	if ((m->ctrl5 & FLIP_SHADOW_LOAD) == 0u) {
		return;
	}
	m->active = m->has_taken ? m->taken : m->pend;
	m->has_taken = false;
	m->ctrl5 &= ~FLIP_SHADOW_LOAD;
	if (m->has_queued) {
		m->pend = m->queued;
		m->has_queued = false;
		m->ctrl5 |= FLIP_SHADOW_LOAD;
	}
}

static void step(struct model *m)
{
	m->t += m->access_ns;
	if (m->hw == HW_STOPPED) {
		return;
	}
	if (!m->no_vsync_flag && (m->t - m->vsync_after_ns) / PERIOD != m->vsync_frame) {
		m->vsync_frame = (m->t - m->vsync_after_ns) / PERIOD;
		m->status |= FLIP_INT_VSYNC;
	}
	if (m->t / PERIOD == m->frame) {
		return;
	}
	m->frame = m->t / PERIOD;
	boundary(m);
	m->first_frames += m->active == FIRST ? 1u : 0u;
}

static uint32_t m_rd(void *ctx, uint32_t off)
{
	struct model *m = ctx;

	step(m);
	if (off == FLIP_REG_INT_STATUS) {
		return m->status;
	}
	return off == FLIP_REG_CTRL5 ? m->ctrl5 : m->reads_written ? m->written : m->active;
}

static void m_wr(void *ctx, uint32_t off, uint32_t v)
{
	struct model *m = ctx;

	step(m);
	if (off == FLIP_REG_INT_STATUS) {
		m->status &= ~v;
		return;
	}
	if (off == FLIP_REG_CTRL5) {
		m->ctrl5 = v;
		return;
	}
	m->written = v;
	if ((m->ctrl5 & FLIP_SHADOW_LOAD) != 0u) {
		switch (m->hw) {
		case HW_KEEPS:
			return;
		case HW_QUEUES:
			m->queued = v;
			m->has_queued = true;
			return;
		case HW_SOMETIMES:
			if (m->t % PERIOD > PERIOD * 2u / 3u) {
				return;
			}
			break;
		case HW_EARLY:
			if (!m->has_taken && m->t % PERIOD > PERIOD - m->early_ns) {
				m->taken = m->pend;
				m->has_taken = true;
			}
			break;
		case HW_LOSES:
			m->pend = m->active;
			return;
		default:
			break;
		}
	}
	m->pend = v;
}

static uint64_t m_now(void *ctx)
{
	struct model *m = ctx;

	step(m);
	return m->t;
}

static void m_nop(void *ctx)
{
	(void)ctx;
}

#endif
