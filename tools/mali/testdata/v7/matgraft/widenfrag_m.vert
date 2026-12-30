// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 a_pos; attribute vec2 a; varying vec2 v;
void main() { v = a; gl_Position = a_pos; }
