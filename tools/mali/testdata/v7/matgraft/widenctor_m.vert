// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
attribute vec2 v; attribute vec3 k; varying vec3 va;
void main() { vec3 w = v.xyx; vec4 x = v.xyxy; va = mat3(k, k.yzx, k.zxy) * w; gl_Position = mat4(k, 1.0, k.yzx, 0.0, k.zxy, 1.0, k, 0.0) * x; }
