#version 300 es
// a uint loop counter, and an array read at a uint index
precision highp float;
in highp vec4 v_v;
uniform highp uint u_n;
uniform highp vec4 u_t[4];
out vec4 o_color;
void main() {
    vec4 s = vec4(0.0);
    for (highp uint i = 0u; i < u_n; i++)
        s = s * v_v + float(i);
    o_color = s + u_t[u_n];
}
