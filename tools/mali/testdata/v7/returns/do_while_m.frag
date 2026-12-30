// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;

void main() { gl_FragColor=u[0]; int k=0; do { if(v_h.x>u[k].x) return; gl_FragColor+=u[k]; k++; } while(k<i); gl_FragColor.w=1.0; }
