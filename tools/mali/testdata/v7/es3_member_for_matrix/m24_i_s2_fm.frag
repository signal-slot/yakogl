#version 300 es
precision mediump float;
struct S { float z; mediump mat2 a[2]; };
uniform S s;
uniform highp vec4 w;
uniform highp float k;
out vec4 o;
void main() {
    vec4 r = vec4(0.0);
    r = mat4(s.a[1])*w;
    o = r;
}
