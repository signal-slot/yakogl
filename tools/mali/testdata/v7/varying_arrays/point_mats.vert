#version 300 es
in highp vec4 a_position;
in highp vec4 a_a;
in highp vec4 a_b0;
in highp vec4 a_b1;
out highp mat2 v_a[1];
out highp mat2 v_b[2];
void main() {
    gl_Position = a_position;
    gl_PointSize = 1.0;
    v_a[0][0] = a_a.xy;
    v_a[0][1] = a_a.zw;
    v_b[1] = mat2(a_b0.xy, a_b0.zw);
    v_b[0][1] = a_b1.wz;
    v_b[0][0] = v_b[1][0] + a_b1.xy;
}
