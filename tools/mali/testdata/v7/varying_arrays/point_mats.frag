#version 300 es
layout(location = 0) out highp vec4 o_color;
in highp mat2 v_a[1];
in highp mat2 v_b[2];
void main() {
    o_color = vec4(v_b[0][1] * v_b[1][0], v_a[0] * v_b[1][1]);
}
