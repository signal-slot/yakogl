// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying vec4 v, w; uniform vec4 u; uniform sampler2D s;
void main() { vec2 c = v.xy * w.xy; vec3 r = refract(v.xyz, w.xyz, u.x); gl_FragColor = texture2D(s, c) * r.x; }
