// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying mat2 v; varying vec4 w; uniform vec4 u; 
void main() { mat2 r = (w.x + u.y) * v; gl_FragColor = vec4(r[0], r[1]); }
