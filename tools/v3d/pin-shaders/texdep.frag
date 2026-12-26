#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// A dependent read: the first look-up's result is the coordinate of a
// look-up at an implicit level, which the TMU takes from the quad's
// coordinates, so the first needs helper lanes (P1 per-pixel mask clear)
// and the second, read only by the output, keeps the bit.
precision highp float;
uniform highp sampler2D s;
uniform highp sampler2D t;
in vec2 v_xy;
layout(location = 0) out vec4 fragColor;
void main()
{
    fragColor = texture(s, texture(t, v_xy).xy);
}
