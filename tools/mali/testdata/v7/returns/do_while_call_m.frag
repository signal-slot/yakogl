// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
void f(){ gl_FragColor+=u[2]; if(v_h.x>0.5) return; }
void main() { gl_FragColor=u[0]; int k=0; do { f(); if(v_h.y>0.0){ f(); k++; continue; } k++; } while(k<3); gl_FragColor*=u[1]; }
