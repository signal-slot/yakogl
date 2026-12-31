#version 300 es
in highp vec4 a_pos;
in highp vec4 a_v;
uniform highp int u_s;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos;
    highp uint a = uint(a_v.x);
    highp int n = int(a_v.y);
    v_v = vec4(a << u_s, a >> n, 1 << n, 1);
}
