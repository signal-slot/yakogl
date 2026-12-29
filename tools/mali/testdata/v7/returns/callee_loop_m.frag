// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
void f(){ for(int k=0;k<3;k++){ gl_FragColor+=u[2]; if(v_h.x>float(k)) return; } }
void main() { gl_FragColor=u[0]; if(v_h.y>0.0){ f(); return; } gl_FragColor*=u[1]; }
