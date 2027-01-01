#version 300 es
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
precision highp float;
in highp vec4 d;
out vec4 o;
struct In { vec3 a; float b; };
struct Out { In x; vec2 y; };
uniform Out ou;
vec3 f(In x) { return x.a * x.b; }
void main() {
    vec3 c = f(ou.x) + d.xyz * ou.y.x;
    o = vec4(c, d.w);
}
