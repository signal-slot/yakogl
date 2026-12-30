// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float; varying vec4 v; uniform vec4 u;
vec3 t(vec4 a, vec4 b) { return b.xyz / b.w - a.xyz / a.w; } void main() { gl_FragColor = vec4(t(u, vec4(0.0, 0.0, 0.0, 1.0)), 1.0); }
