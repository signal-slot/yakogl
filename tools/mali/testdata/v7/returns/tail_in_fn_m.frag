// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
void g(float x){ gl_FragColor+=u[2]; if(x>0.5) return; }
void f(float x){ g(x); gl_FragColor+=u[3]; }
void main() { gl_FragColor=u[0]; f(v_h.x); gl_FragColor*=u[1]; }
