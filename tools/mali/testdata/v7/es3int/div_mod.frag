#version 300 es
// / and % of ints and uints, by variables and by constants
precision highp float;
precision highp int;
in vec4 v_v;
uniform ivec4 u_a;
uniform int u_s;
layout(location = 0) out vec4 o_color;
void main() {
    ivec4 i = ivec4(v_v);
    ivec4 a = (i % u_a) + (i / u_s) + (i % 5) + (i / 8);
    ivec4 b = ivec4(uvec4(i) % uvec4(u_a)) - ivec4(uvec4(i) / uint(u_s));
    ivec4 c = ivec4(uvec4(i) % 16u) + ivec4(uvec4(u_a) / 7u);
    o_color = vec4(a + b) * vec4(c);
}
