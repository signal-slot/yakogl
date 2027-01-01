#version 100
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform vec4 u;
uniform sampler2D tex;
varying vec2 v_uv;
void main() {
    vec4 r;
    vec2 a[2];
    mat2 m;
    float f = 1.0, g;
    gl_FragColor = texture2D(tex, v_uv) * u;
    return;
    a[0] = u.xy;
    m = mat2(u);
    g = f;
    r = vec4(m[0], a[0]) * g;
    gl_FragColor = r;
}
