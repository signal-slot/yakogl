#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// A look-up at a uniform coordinate: its result is the same in every lane,
// so Mesa never lets it skip helper lanes (no_add_divergence) and P1's
// per-pixel mask enable stays clear.
precision highp float;
uniform highp sampler2D s;
uniform vec2 at;
in vec2 v_xy;
layout(location = 0) out vec4 fragColor;
void main()
{
    fragColor = texture(s, at) + vec4(v_xy, 0.0, 0.0);
}
