#version 300 es
precision mediump float;
struct S { float z; mediump mat3 a[2]; };
uniform S s;
uniform highp vec4 w;
uniform highp float k;
out vec4 o;
void main() {
    vec4 r = vec4(0.0);
    mat2 l = mat2(s.a[1]); r = vec4(l*w.xy,0.0,1.0);
    o = r;
}
