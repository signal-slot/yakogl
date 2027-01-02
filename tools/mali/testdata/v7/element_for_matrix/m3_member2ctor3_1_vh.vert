attribute vec4 p;
struct S{float z; highp mat3 m[2];}; uniform S s;
uniform vec4 w;
varying vec4 c;
void main() {
  vec4 r;
  mat3 a = mat3(s.m[1]); r = vec4(a * w.xyz,1.0);
  c = r;
  gl_Position = p;
}
