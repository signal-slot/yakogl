#version 300 es
// the compares of uints, an operand order of glsl_to_nir's its own for > and <=
precision highp float;
precision highp int;
in vec4 v_v;
uniform ivec4 u_a;
uniform int u_s;
layout(location = 0) out vec4 o_color;
void main() {
    ivec4 i = ivec4(v_v);
    bool a = uint(i.x) < uint(u_a.x);
    bool b = uint(i.y) > uint(u_a.y);
    bool c = uint(i.z) <= uint(u_a.z);
    bvec4 d = greaterThanEqual(uvec4(i), uvec4(u_a));
    bvec2 e = lessThan(uvec2(i.xy), uvec2(u_a.zw));
    bool f = uvec3(i.xyz) == uvec3(u_a.xyz);
    o_color = vec4(a || b, c, d.x, d.w) + vec4(e, f, any(d));
}
