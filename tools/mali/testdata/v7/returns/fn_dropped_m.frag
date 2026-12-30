// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;
int n=0; float f(float x){ n++; if(x>0.5) return 1.0; n+=2; return x; }
void main() { f(v_h.x); gl_FragColor=vec4(float(n)); }
