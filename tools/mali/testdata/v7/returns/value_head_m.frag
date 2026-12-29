// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
float f(float x){ if(x>0.5) return 1.0; return 0.25; }
void main() { gl_FragColor=u[0]; gl_FragColor*=f(v_h.x); if(v_h.y>0.0){ gl_FragColor*=f(v_h.y); return; } gl_FragColor*=u[1]; }
