// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;
vec4 f(float x){ if(x<0.1) return u[0]; else if(x<0.2) return u[1]; else if(x<0.3) return u[2]; return u[3]; }
void main() { gl_FragColor=f(v_h.x)+f(v_h.y); }
