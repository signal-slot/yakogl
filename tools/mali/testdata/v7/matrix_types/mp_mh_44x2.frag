#version 300 es
precision highp float;
uniform mediump mat4 a;
uniform highp mat2x4 b;
layout(location = 0) out vec4 o;
void main() {
    mat2x4 p = a * b;
    o = vec4(p[0] + p[1]);
}
