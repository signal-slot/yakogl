#version 300 es
precision highp float;
out highp vec4 o;
struct S { float z; highp vec3 a[1]; };
uniform S s;
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    r = vec4(s.a[n],1.0);
    o = r;
}
