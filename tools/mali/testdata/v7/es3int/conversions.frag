#version 300 es
// uint to and from float and bool; a conversion between int and uint is no instruction
precision highp float;
precision highp int;
in vec4 v_v;
uniform ivec4 u_a;
uniform int u_s;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = vec4(float(uint(v_v.x)), float(uvec2(v_v.yz).y), bool(uint(u_s)), float(uint(v_v.w > 0.5)));
}
