// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
varying vec3 va; varying vec3 vb;
uniform vec4 u1; uniform vec4 u2; uniform mat3 nm; uniform mat4 mo; uniform mat4 vp;
void main() { mat3 m=nm*2.0; vec3 n=va*u1.x+vb; vec3 r=m*n; gl_FragColor=vec4(r,1.0); }
