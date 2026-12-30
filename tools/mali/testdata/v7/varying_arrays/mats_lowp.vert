#version 300 es
in highp vec4 a_position;
in lowp vec4 a_a0;
in lowp vec4 a_a1;
in lowp vec4 a_b0;
in lowp vec4 a_b1;
smooth out lowp mat2 v_a[1];
smooth out lowp mat2 v_b[2];
void main() {
    gl_Position = a_position;
    v_a[0][0] = a_a0.xy;
    v_a[0][1] = a_a1.xy;
    v_b[0][0] = a_b0.xy;
    v_b[0][1] = a_b0.zw;
    v_b[1][0] = a_b1.xy;
    v_b[1][1] = a_b1.zw;
}
