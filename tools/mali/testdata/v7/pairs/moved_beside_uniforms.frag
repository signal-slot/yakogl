// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// fragment uniforms nir_opt_varyings moves into a vertex shader with a block of its own
precision highp float;
varying highp vec4 v_color;
varying highp vec2 v_pos;
uniform highp vec3 u_unmoved;
uniform highp vec4 u_scale;
uniform highp float u_add[3];
void main (void)
{
    gl_FragColor = vec4(v_color.xyz * u_scale.xyz + u_unmoved * fract(v_pos.x), v_pos.y + u_add[1]);
}
