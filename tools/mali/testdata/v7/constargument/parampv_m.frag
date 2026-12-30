// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying vec4 v; uniform vec4 u;
vec2 f(vec2 p) { return p / p.yx; } void main() { gl_FragColor = vec4(f(vec2(3.0, 5.0)), 0.0, 1.0) * u; }
