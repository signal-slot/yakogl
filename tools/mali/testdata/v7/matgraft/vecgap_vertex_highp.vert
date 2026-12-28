// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
attribute vec4 a_pos; attribute vec3 a; attribute vec3 b; varying vec3 v_r;
uniform vec4 u1; uniform vec4 u2; uniform mat3 nm; uniform mat4 mo; uniform mat4 vp;
void main() { vec3 n=a*u1.x+b; vec3 q=a*u2.x; vec3 k=q*b.x+q; vec3 r=nm*n+k*q; v_r=r; gl_Position=a_pos; }
