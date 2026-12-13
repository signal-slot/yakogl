#version 300 es
in vec4 a_pos;
in highp ivec4 a_v;
flat out highp ivec4 v;
void main() {
    gl_Position = a_pos;
    v = a_v;
}
