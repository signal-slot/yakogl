#version 300 es
precision highp float;
struct S { float z; highp mat4 a[2]; };
uniform S s[2];
uniform highp vec4 w;
uniform highp float k;
out vec4 o;
void main() {
    vec4 r = vec4(0.0);
    mat3 l = mat3(s[1].a[1]); r = vec4(l*w.xyz,1.0);
    o = r;
}
