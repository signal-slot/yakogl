#version 300 es
precision highp float;
struct S { float z; highp mat2 a[2]; };
uniform S s;
uniform highp vec4 w;
uniform highp float k;
out vec4 o;
void main() {
    vec4 r = vec4(0.0);
    r = vec4(mat2(s.a[1])*w.xy,0.0,1.0);
    o = r;
}
