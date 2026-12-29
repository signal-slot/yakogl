// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying vec4 v, w; uniform vec4 u; 
void main() { vec3 r = faceforward(v.xyz, w.xyz, u.xyz) * u.y; float d = length(w.xy); gl_FragColor = vec4(d, r); }
