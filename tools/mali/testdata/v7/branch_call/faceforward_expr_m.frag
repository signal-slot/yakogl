// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying vec4 v, w; uniform vec4 u; 
void main() { gl_FragColor = vec4(v.xyz * w.xyz + faceforward(v.xyz, w.xyz, u.xyz), u.y); }
