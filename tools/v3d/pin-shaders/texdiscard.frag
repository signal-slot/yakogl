#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// A look-up whose result decides a discard (GLSL discard is v3d's
// terminate_if, whose condition needs helper lanes): P1's per-pixel mask
// enable clear.
precision highp float;
uniform highp sampler2D s;
in vec2 v_xy;
layout(location = 0) out vec4 fragColor;
void main()
{
    vec4 c = texture(s, v_xy);
    if (c.r < 0.5)
        discard;
    fragColor = vec4(v_xy, 0.0, 1.0);
}
