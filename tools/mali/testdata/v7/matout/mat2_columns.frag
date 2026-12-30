// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying mat2 v_m;
void main() {
    gl_FragColor = vec4(v_m[0], v_m[1]);
}
