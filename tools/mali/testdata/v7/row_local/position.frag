// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
precision mediump float;
uniform mat4 u_tint;
uniform mat4 u_turn;
uniform vec4 u_base;
varying vec3 v_normal;
varying highp vec4 v_at;
void main() {
    vec4 c = u_base;
    vec4 turned = u_turn * vec4(v_normal, 1.0);
    gl_FragColor = c * u_tint + turned * u_tint + v_at;
}
