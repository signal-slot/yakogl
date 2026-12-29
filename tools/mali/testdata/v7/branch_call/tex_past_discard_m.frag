// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying vec4 v, w; uniform vec4 u; uniform sampler2D s;
void main() { vec2 p = v.xy * 2.0; if (v.z > 0.0) discard; gl_FragColor = texture2D(s, p); }
