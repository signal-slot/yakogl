#version 300 es
precision highp float;
uniform mediump mat4x2 a;
uniform highp mat3x4 b;
layout(location = 0) out vec4 o;
void main() {
    mat3x2 p = a * b;
    o = vec4(p[0] + p[1] + p[2], 1.0, 1.0);
}
