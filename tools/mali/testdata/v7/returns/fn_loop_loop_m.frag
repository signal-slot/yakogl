// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;
float f(vec2 p){ for(int a=0;a<4;a++) for(int b=0;b<4;b++){ if(p.x*float(a)>p.y*float(b)+1.0) return float(a*b); } return 0.0; }
void main() { gl_FragColor=vec4(f(v_h.xy)); }
