// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying vec4 v, w; uniform vec4 u; 
void main() { float t = v.x * w.y; vec3 r = faceforward(v.xyz, w.xyz, u.xyz); gl_FragColor = vec4(r, t); }
