#version 300 es
precision highp float;
precision highp int;
in vec4 v_v;
uniform int u_s;
layout(location = 0) out vec4 o_color;
void main() {
    uint a = uint(v_v.x);
    int n = int(v_v.y) + u_s;
    o_color = vec4(a << n, a >> (n & 7), int(a) << (n + 1), 1);
}
