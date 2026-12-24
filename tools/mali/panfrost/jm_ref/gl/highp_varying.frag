// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// gl_test case 29 (fvgft): the fragment shader reads one of the two
// varyings, at highp: interpolated as fp32 where the vertex shader stores
// it as uint32.
precision highp float;
varying vec2 ftcoord;
void main(void) {
    gl_FragColor = vec4(ftcoord.x, ftcoord.y, 0.0, 1.0);
}
