// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 a, b; varying mat2 v; varying vec4 w;
void main() { v = mat2(a.xy, a.zw); w = b; gl_Position = a; }
