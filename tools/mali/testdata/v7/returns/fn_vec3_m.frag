// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;
vec3 f(vec3 n){ if(n.z>0.0){ if(n.x>0.0) return n; n=-n; } return n*2.0; }
void main() { gl_FragColor=vec4(f(v_h.xyz),1.0); }
