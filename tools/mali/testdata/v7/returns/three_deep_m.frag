// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
float g;
void h(){ if(g>0.2) return; }
void k(){ h(); }
void f(){ k(); if(g>0.4) return; }
void main() { g=v_h.z; gl_FragColor=u[0]; f(); gl_FragColor*=u[1]; }
