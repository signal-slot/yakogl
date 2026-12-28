#version 300 es
// the integer operations in a vertex shader
precision highp float;
precision highp int;
in vec4 v_v;
uniform ivec4 u_a;
uniform int u_s;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = v_v;
}
