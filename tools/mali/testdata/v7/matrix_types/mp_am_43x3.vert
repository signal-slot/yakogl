#version 300 es
in vec4 pos;
in mediump mat4x3 a;
uniform mediump mat3x4 b;
out mediump vec4 v;
void main() {
    gl_Position = pos;
    mediump mat3 p = a * b;
    v = vec4(p[0] + p[1] + p[2], 1.0);
}
