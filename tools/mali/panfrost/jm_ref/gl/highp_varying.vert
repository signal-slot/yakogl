// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// gl_test's femtovg main.vert (case 29 fvgft, gl_test_shaders.h): two
// highp vec2 varyings from attributes, the position from a uniform.
#define EDGE_AA 1

uniform vec2 viewSize;

attribute vec2 vertex;
attribute vec2 tcoord;

varying vec2 ftcoord;
varying vec2 fpos;

void main(void) {
    ftcoord = tcoord;
    fpos = vertex;

    gl_Position = vec4(2.0 * vertex.x / viewSize.x - 1.0, 1.0 - 2.0 * vertex.y / viewSize.y, 0, 1);
}
