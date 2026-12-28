// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#extension GL_OES_standard_derivatives : require
precision mediump float;
varying vec3 v_p; varying vec3 v_n; varying vec2 v_uv;
uniform sampler2D nm; uniform samplerCube env; uniform vec3 cam;
void main() { vec3 q1=dFdx(v_p), q2=dFdy(v_p); vec2 s1=dFdx(v_uv), s2=dFdy(v_uv); vec3 N=normalize(v_n); vec3 T=normalize(q1*s2.t-q2*s1.t); vec3 B=-normalize(cross(N,T)); mat3 tbn=mat3(T,B,N); vec3 n=normalize(tbn*(texture2D(nm,v_uv).xyz*2.0-1.0)); gl_FragColor=textureCube(env,reflect(normalize(v_p-cam),n)); }
