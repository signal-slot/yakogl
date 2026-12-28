// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;
bool hit(vec2 p){ for(int k=0;k<4;k++){ if(distance(p,u[k].xy)<u[k].z) return true; } return false; }
void main() { gl_FragColor=hit(v_h.xy)?u[0]:v_h; }
