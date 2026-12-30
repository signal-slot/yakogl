// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec2 v; uniform mat3 m3; uniform mat2 m2;
void main() { vec3 w = v.xyx; vec3 x = v.xyy; gl_FragColor = vec4(m3 * w, 1.0) + vec4(m2 * x.xz, 0.0, 0.0); }
