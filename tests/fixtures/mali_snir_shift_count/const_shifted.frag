#version 300 es
precision highp float;
precision highp int;
in vec4 v_v;
uniform int u_s;
layout(location = 0) out vec4 o_color;
void main() {
    int n = int(v_v.x);
    o_color = vec4(3 << u_s, 3 << n, 0x80000000u >> n, 1);
}
