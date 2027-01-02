attribute vec4 a_pos;
varying vec4 v;
struct S { float z; highp int a[1]; };
uniform S s;
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    r = vec4(float(s.a[n]));
    v = r;
    gl_Position = a_pos;
}
