// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;
float sq(float x){ return x*x; }
void main() {  float s=0.0; for(int k=0;k<4;k++){ s+=sq(u[k].x); if(s>v_h.x){ gl_FragColor=vec4(s); return; } } gl_FragColor=vec4(sq(s)); }
