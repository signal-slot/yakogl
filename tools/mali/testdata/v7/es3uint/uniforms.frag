#version 300 es
// uint, uvecN and uint array uniforms
precision highp float;
in highp vec4 v_v;
uniform highp uint u_a;
uniform highp uvec2 u_b;
uniform mediump uvec3 u_c;
uniform highp uvec4 u_d[2];
out vec4 o_color;
void main() {
    highp uvec4 i = uvec4(v_v);
    i.xyz = i.xyz + uvec3(u_b, u_a) * u_c;
    o_color = vec4(i % u_d[1]) + vec4(greaterThan(u_d[0].wzyx, i)) * float(u_a);
}
