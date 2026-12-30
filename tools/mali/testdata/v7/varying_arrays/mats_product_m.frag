#version 300 es
layout(location = 0) out mediump vec4 o_color;
in mediump mat3 v_m[2];
uniform mediump vec3 u;
void main() {
    o_color = vec4(v_m[1] * u, v_m[0][1].x);
}
