#version 300 es
// min, max, clamp, abs and sign of ints and uints, constant bounds and scalar ones
precision highp float;
precision highp int;
in vec4 v_v;
uniform ivec4 u_a;
uniform int u_s;
layout(location = 0) out vec4 o_color;
void main() {
    ivec4 i = ivec4(v_v);
    ivec4 a = min(i, u_a) + max(i.wzyx, u_s);
    ivec4 b = clamp(i, u_a, u_a.wzyx) - clamp(i, -3, 5) + clamp(i, u_s, 9);
    ivec4 c = abs(i) + sign(u_a) * abs(i.x - u_s);
    ivec2 d = ivec2(max(uvec2(i.xy), uvec2(u_a.xy)) + min(uvec2(i.zw), 7u) + clamp(uvec2(i.yz), 1u, 9u));
    o_color = vec4(a + b) + vec4(c) + vec4(d, d);
}
