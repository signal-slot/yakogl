// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
attribute vec4 a_pos; attribute mat2 a_m; varying mat2 v_m;
void main() { gl_Position = a_pos; v_m = a_m; }
