// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying mat2 v; varying vec4 w; uniform vec4 u; uniform mat2 m; 
void main() { mat2 r = (v + m) * (w.x + u.y); gl_FragColor = vec4(r[0], r[1]); }
