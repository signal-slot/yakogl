// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 a, b; varying vec4 v, w;
void main() { v = a; w = b; gl_Position = a; }
