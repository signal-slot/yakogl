#version 300 es
// the integer operations in a vertex shader
in highp vec4 a_pos;
in highp vec4 a_v;
uniform highp ivec4 u_b;
uniform highp int u_n;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos;
    highp ivec4 i = ivec4(a_v);
    highp ivec4 a = ((i & u_b) << 2) | (i >> u_n);
    a ^= ~u_b;
    a %= u_n;
    a = clamp(a, ivec4(-8), u_b) + abs(i) * sign(u_b);
    v_v = vec4(a) + vec4(uvec4(i) / uvec4(u_b)) + vec4(lessThanEqual(uvec4(i), uvec4(u_b)));
}
