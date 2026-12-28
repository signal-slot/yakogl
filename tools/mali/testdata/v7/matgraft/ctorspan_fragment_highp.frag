// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying vec3 va; varying vec3 vb;
uniform vec4 u1; uniform vec4 u2; uniform mat3 nm; uniform mat4 mo; uniform mat4 vp;
void main() { vec4 k=u1*va.x+u2; mat2 m=mat2(k); vec3 r=vec3(m*vb.xy,1.0); gl_FragColor=vec4(r,1.0); }
