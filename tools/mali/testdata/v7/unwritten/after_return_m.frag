#version 100
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
uniform vec4 u;
uniform sampler2D tex;
varying vec2 v_uv;
void main() {
    vec4 r;
    gl_FragColor = texture2D(tex, v_uv) * u;
    return;
    r = u;
    gl_FragColor = r;
}
