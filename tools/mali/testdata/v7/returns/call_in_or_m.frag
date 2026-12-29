// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
bool f(float x){ if(x>0.5) return true; return x>0.0; }
void main() { gl_FragColor=u[0]; if(v_h.y>0.0 || f(v_h.x)){ gl_FragColor+=u[2]; } gl_FragColor*=u[1]; }
