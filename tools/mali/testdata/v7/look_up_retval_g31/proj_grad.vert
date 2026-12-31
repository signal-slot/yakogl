#version 300 es
in vec4 a;
in vec4 b;
out highp vec4 v;
void main() {
    v = a;
    gl_Position = b;
}
