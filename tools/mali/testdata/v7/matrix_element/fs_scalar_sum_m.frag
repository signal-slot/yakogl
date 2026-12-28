// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float; varying mat2 v_m; uniform float s;
void main() { mat2 r = v_m * (s + 1.0); gl_FragColor = vec4(r[0], r[1]); }
