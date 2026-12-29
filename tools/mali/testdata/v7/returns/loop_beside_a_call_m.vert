// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 a_pos;
uniform highp int vi;
varying highp vec4 v_h;
void main() { v_h = a_pos * 2.0; gl_Position = a_pos; if (vi > 2) return; v_h.x = 0.0; }
