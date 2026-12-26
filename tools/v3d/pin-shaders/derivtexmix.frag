#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// Two look-ups, one read only by the output (P1 per-pixel mask on) and one
// read by fwidth (mask off): Mesa decides the bit per look-up
// (nir_opt_load_skip_helpers).
precision highp float;
uniform highp sampler2D s;
uniform highp sampler2D t;
in vec2 v_xy;
layout(location = 0) out vec4 fragColor;
void main()
{
    fragColor = fwidth(texture(t, v_xy)) + texture(s, v_xy);
}
