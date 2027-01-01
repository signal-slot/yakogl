#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in mediump vec4 z;
out vec4 o;
void main() {
    o = z;
}
