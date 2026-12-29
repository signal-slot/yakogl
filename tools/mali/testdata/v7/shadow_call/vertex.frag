#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 v;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = v;
}
