#version 300 es
// an int input that indexes a uniform array, beside a float one
in highp vec4 a_pos;
in highp int a_n;
in mediump vec2 a_f;
uniform highp vec4 u_t[8];
out highp vec4 v_v;
void main() {
    gl_Position = a_pos * u_t[a_n];
    v_v = u_t[a_n + 1] + a_f.xyxy;
}
