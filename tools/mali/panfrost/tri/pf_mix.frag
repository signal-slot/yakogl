// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec3 v_bgr;
varying float v_g;
void main() {
    gl_FragColor = vec4(1.0 - v_bgr.x, v_bgr.y * 0.5 + 0.25, v_bgr.z + v_g * 0.5, 1.0);
}
