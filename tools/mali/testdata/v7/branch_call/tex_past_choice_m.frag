// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying vec4 v, w; uniform vec4 u; uniform sampler2D s;
void main() { vec2 p = v.xy * w.xy; float k = v.z > 0.5 ? w.x : u.y * w.z; gl_FragColor = texture2D(s, p) * k; }
