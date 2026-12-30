// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
attribute vec2 v; uniform mat3 m3; uniform vec2 u; varying vec3 va;
void main() { vec3 w = v.xyx; vec3 x = u.xyy; va = m3 * x; gl_Position = vec4(m3 * w, 1.0); }
