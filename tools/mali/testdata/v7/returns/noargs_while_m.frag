// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision mediump float;
varying highp vec4 v_h;
uniform vec4 u[4];
void f(){ while(true){ return; } }
void main() { gl_FragColor=u[0]; f(); gl_FragColor*=u[1]; }
