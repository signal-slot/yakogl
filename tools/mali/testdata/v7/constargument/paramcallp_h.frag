// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float; varying vec4 v; uniform vec4 u;
float g(float q) { return u.x / q; } float f(float p) { return g(p) + u.y / p; } void main() { gl_FragColor = vec4(f(3.0)); }
