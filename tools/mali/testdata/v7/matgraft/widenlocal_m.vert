// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
attribute vec2 v; uniform mat2 m2; uniform mat3 m3; varying vec3 va;
void main() { vec2 l = v * 2.0; vec3 w = l.xyx; vec3 x = l.yxy; va = m3 * x; gl_Position = vec4(m2 * w.xz, 1.0, 1.0); }
