#version 300 es
precision highp float;
struct S { float z; highp mat4 a[2]; };
uniform S s;
uniform highp vec4 w;
uniform highp float k;
out vec4 o;
void main() {
    vec4 r = vec4(0.0);
    mat2 l; l = mat2(s.a[1]); l[0] = w.xy; r = vec4(l*w.xy,0.0,1.0);
    o = r;
}
