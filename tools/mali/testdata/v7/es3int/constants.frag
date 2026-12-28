#version 300 es
// constant expressions of the integer operations and calls, which GLSL evaluates where it needs a constant and NIR folds elsewhere
precision highp float;
precision highp int;
in vec4 v_v;
uniform ivec4 u_a;
uniform int u_s;
layout(location = 0) out vec4 o_color;
void main() {
    const int k = (7 % 4) << 2;
    const ivec2 c = abs(ivec2(-3, 4)) + sign(ivec2(-9, 0)) - clamp(ivec2(5), 1, 3);
    int i = int(v_v.x) + k * (~5 & 14);
    int j = max(3, -4) + min(u_s, 6 ^ 3) + (i | 1 | 2);
    o_color = vec4(i, j, float(7u / 2u), float(uint(-1) >> 28)) + vec4(c, float(9u % 0u + 4u), -7 >> 1);
}
