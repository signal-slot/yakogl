// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;

void main() { gl_FragColor=u[0]; for(int a=0;a<4;a++){ for(int b=0;b<4;b++){ if(v_h.x>u[a].x * float(b)) return; gl_FragColor+=u[b]; } gl_FragColor*=0.5; } gl_FragColor.w=1.0; }
