// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
float g;
void h(){ float t0 = g; if(v_h.y<=0.75){ return; } }
void f(){ h(); gl_FragColor+=u[2]; }
void main() { g=v_h.z; gl_FragColor=u[0]; f(); gl_FragColor*=u[1]; }
