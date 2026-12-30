// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;
float f(vec4 a, vec2 b) { float s = 0.0; for (int k = 0; k < 6; k++) { float x = a.x * s + a.y; if (x > b.x) return s; s += x; if (s < b.y) return 0.25; } return a.w; }
void main() { float s = f(v_h, u[0].xy); if (s < 0.0) { gl_FragColor = u[1]; return; } gl_FragColor = vec4(s); }
