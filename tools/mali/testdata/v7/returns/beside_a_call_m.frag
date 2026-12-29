// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;
vec4 shade(vec3 n){ if(n.z<0.0) return vec4(0.0); return vec4(n*0.5+0.5,1.0); }
void main() {  if(v_h.w<0.1){ gl_FragColor=u[0]; return; } vec4 c=shade(normalize(v_h.xyz)); if(c.x>0.9){ gl_FragColor=c; return; } gl_FragColor=c*u[1]; }
