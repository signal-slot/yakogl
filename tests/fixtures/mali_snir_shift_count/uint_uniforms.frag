#version 300 es
precision highp float;
precision highp int;
in vec4 v_v;
uniform uint u_a;
uniform uint u_s;
layout(location = 0) out vec4 o_color;
void main() {
    o_color = vec4(u_a << u_s, u_a >> u_s, 0, 1);
}
