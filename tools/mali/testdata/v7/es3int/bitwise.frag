#version 300 es
// &, |, ^ and ~ of ints: vectors, a vector and a scalar, and the reductions GLSL's do_rebalance_tree balances
precision highp float;
precision highp int;
in vec4 v_v;
uniform ivec4 u_a;
uniform int u_s;
layout(location = 0) out vec4 o_color;
void main() {
    ivec4 i = ivec4(v_v);
    ivec4 a = (i & u_a) | (~i ^ u_s);
    ivec4 b = i & u_a & ivec4(u_s) & i.wzyx;
    int c = i.x ^ i.y ^ i.z ^ i.w ^ u_s;
    int d = i.x | u_a.y | (i.z | 12);
    o_color = vec4(a + b) + vec4(c) - vec4(d);
}
