// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
void f(float x, out float y){ y=x; if(x>0.5) return; }
void main() { gl_FragColor=u[0]; float y; f(v_h.x,y); gl_FragColor*=y; gl_FragColor*=u[1]; }
