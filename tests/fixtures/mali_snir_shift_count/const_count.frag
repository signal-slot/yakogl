#version 300 es
precision highp float;
precision highp int;
in vec4 v_v;
uniform uint u_a;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = vec4(u_a << 3, uint(v_v.x) << 3, uint(v_v.y) >> 3, 1);
}
