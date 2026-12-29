// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;
float f(vec2 p){ for(int i=0;i<8;i++){ if(p.x>float(i)*0.1) return float(i); } return 0.5; }
void main() { gl_FragColor=vec4(f(v_h.xy)); }
