#version 300 es
// << and >> of ints and uints, by a vector and by a scalar, by an int and by a uint count
precision highp float;
precision highp int;
in vec4 v_v;
uniform ivec4 u_a;
uniform int u_s;
layout(location = 0) out vec4 o_color;
void main() {
    ivec4 i = ivec4(v_v);
    ivec4 a = (i << u_a) + (i >> u_s);
    ivec2 b = ivec2((uvec2(i.xy) >> 3u) << uvec2(u_a.zw));
    int c = (i.x << 4) >> uint(u_s);
    o_color = vec4(a) + vec4(b, c, 1);
}
