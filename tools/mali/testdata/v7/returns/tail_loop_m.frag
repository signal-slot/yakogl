// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
void f(float x){ gl_FragColor+=u[2]; for(int k=0;k<3;k++){ if(x>float(k)) return; } }
void main() { gl_FragColor=u[0]; f(v_h.x); gl_FragColor*=u[1]; }
