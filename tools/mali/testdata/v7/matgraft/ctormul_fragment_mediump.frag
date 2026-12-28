// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying vec3 va; varying vec3 vb;
uniform vec4 u1; uniform vec4 u2; uniform mat3 nm; uniform mat4 mo; uniform mat4 vp;
void main() { vec3 t=normalize(va); vec3 c=nm*vb; mat3 m=mat3(t,c,t*vb); vec3 r=m*u1.xyz; gl_FragColor=vec4(r,1.0); }
