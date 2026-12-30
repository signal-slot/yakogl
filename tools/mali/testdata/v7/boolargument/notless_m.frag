// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec2 v_uv;
uniform vec4 u_edge;
uniform vec4 u_on;
uniform vec4 u_off;
void main() {
    vec4 mask = vec4(not(lessThan(v_uv.xyxy, u_edge)));
    gl_FragColor = u_off * (1.0 - mask) + u_on * mask;
}
