#version 300 es
in vec4 pos;
in mediump mat3x2 a;
uniform mediump mat2x3 b;
out mediump vec4 v;
void main() {
    gl_Position = pos;
    mediump mat2 p = a * b;
    v = vec4(p[0] + p[1], 1.0, 1.0);
}
