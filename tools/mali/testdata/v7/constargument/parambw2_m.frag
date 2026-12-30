// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying vec4 v; uniform vec4 u;
vec3 t(vec4 b) { return b.xyz / b.w; } void main() { gl_FragColor = vec4(t(vec4(2.0, 3.0, 5.0, 4.0)), 1.0) * u; }
