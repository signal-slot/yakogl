#version 100
/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/* rpi5_tiled_target: rectangles, position only. */
attribute vec4 a_pos;
void main() { gl_Position = a_pos; }
