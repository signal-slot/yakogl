// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
attribute vec2 v; uniform mat2 m2; varying vec3 va;
void main() { vec3 w = v.xyx; vec3 x = v.xyy; va = vec3(m2 * x.yz, 1.0); gl_Position = vec4(m2 * w.xz, 1.0, 1.0); }
