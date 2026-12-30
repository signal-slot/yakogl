// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float; varying vec4 v; uniform vec4 u;
float f(float p, float r) { return p / r + r / p; } void main() { gl_FragColor = vec4(f(3.0, 5.0)) * u; }
