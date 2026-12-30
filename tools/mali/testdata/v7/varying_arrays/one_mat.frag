#version 300 es
layout(location = 0) out highp vec4 o_color;
in highp mat3 v_m[1];
uniform highp vec3 u;
void main() {
    o_color = vec4(v_m[0] * u, v_m[0][1].x);
}
