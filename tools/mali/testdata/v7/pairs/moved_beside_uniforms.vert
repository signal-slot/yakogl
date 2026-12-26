// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// fragment uniforms nir_opt_varyings moves into a vertex shader with a block of its own
attribute highp vec4 a_position;
attribute highp vec4 a_color;
uniform highp mat4 u_mvp;
uniform highp float u_bias;
varying highp vec4 v_color;
varying highp vec2 v_pos;
void main (void)
{
    gl_Position = u_mvp * a_position;
    v_color = a_color + u_bias;
    v_pos = a_position.xy;
}
