// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 a_pos; attribute vec3 a; attribute vec3 b; varying vec3 va; varying vec3 vb;
void main() { va=a; vb=b; gl_Position=a_pos; }
