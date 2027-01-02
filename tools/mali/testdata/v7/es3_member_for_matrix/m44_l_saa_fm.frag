#version 300 es
precision mediump float;
struct S { float z; mediump mat4 a[2]; };
uniform S s[2];
uniform highp vec4 w;
uniform highp float k;
out vec4 o;
void main() {
    vec4 r = vec4(0.0);
    mat4 l = mat4(s[1].a[1]); r = l*w;
    o = r;
}
