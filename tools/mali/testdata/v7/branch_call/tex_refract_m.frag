// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying vec4 v, w; uniform vec4 u; uniform sampler2D s;
void main() { vec4 t = texture2D(s, v.xy * u.x); vec3 r = refract(v.xyz, w.xyz, u.x); gl_FragColor = vec4(r, t.x); }
