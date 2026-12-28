#version 300 es
// int and uint vertex inputs of each width
in highp vec4 a_pos;
in highp ivec4 a_i4;
in highp uvec3 a_u3;
in mediump ivec2 a_i2;
in highp uint a_u1;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos + vec4(a_i4);
    v_v = vec4(a_i4.wzyx * 3) * float(a_u1) + vec4(a_u3 / 7u, 1.0) + vec4(a_i2, a_i2 << 2);
}
