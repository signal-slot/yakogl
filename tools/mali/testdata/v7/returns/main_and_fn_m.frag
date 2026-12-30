// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;
float f(float x){ if(x>0.0){ if(x>1.0) return 1.0; x*=2.0; return x; } return -x; }
void main() {  gl_FragColor=vec4(f(v_h.x)); if(v_h.y>0.5) return; gl_FragColor.w=1.0; }
