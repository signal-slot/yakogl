// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;
void f(float x,out vec4 c){ c=u[0]; if(x<0.1) return; c=c*u[1]; if(x<0.2){ c.x=1.0; return; } c+=u[2]; }
void main() { vec4 c; f(v_h.x,c); gl_FragColor=c; }
