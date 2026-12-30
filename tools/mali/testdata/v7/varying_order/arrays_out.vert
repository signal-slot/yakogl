#version 300 es
in highp vec4 a_position;
in highp vec4 a_a;
in highp vec4 a_b0;
in highp vec4 a_b1;
out highp mat2 m;
out highp vec2 b[4];
out highp vec2 p;
void main() {
    p = a_a.yx;
    b[3] = a_b0.zw;
    b[2] = a_b0.xy;
    b[1] = a_b1.wz;
    b[0] = a_b1.xy;
    m = mat2(a_a.xy, a_a.zw);
    gl_Position = a_position;
}
