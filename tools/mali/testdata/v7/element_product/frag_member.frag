// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
precision mediump float;
varying mediump vec4 v;
struct Part { float shine; mat4 turn; };
uniform Part u_part[2];
void main() {
    gl_FragColor = u_part[1].turn * v * u_part[1].shine;
}
