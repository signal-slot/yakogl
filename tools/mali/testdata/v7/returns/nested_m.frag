// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
uniform highp int i;

void main() { if(v_h.x>0.0){ if(v_h.y>0.0){ gl_FragColor=u[0]; return; } gl_FragColor=u[1]; } else gl_FragColor=u[2]; gl_FragColor=gl_FragColor*v_h; }
