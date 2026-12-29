// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying vec4 v, w; uniform vec4 u; uniform sampler2D s;
void main() { vec3 r = refract(v.xyz, w.xyz, u.x) * u.y; float d = length(w.xy); gl_FragColor = vec4(d, length(r), u.xy); }
