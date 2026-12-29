// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
void f(bool b){ if(b) return; gl_FragColor+=u[2]; }
void main() { bool b=v_h.x>0.5; gl_FragColor=u[0]; f(b); gl_FragColor*=u[1]; }
