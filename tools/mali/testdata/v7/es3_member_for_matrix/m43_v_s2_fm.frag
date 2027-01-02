#version 300 es
precision mediump float;
struct S { float z; mediump mat4 a[2]; };
uniform S s;
uniform highp vec4 w;
uniform highp float k;
out vec4 o;
void main() {
    vec4 r = vec4(0.0);
    r = vec4(w.xyz*mat3(s.a[1]),1.0);
    o = r;
}
