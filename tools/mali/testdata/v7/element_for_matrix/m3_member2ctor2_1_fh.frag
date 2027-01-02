precision highp float;
struct S{float z; highp mat3 m[2];}; uniform S s;
uniform vec4 w;
void main() {
  vec4 r;
  mat2 a = mat2(s.m[1]); r = vec4(a * w.xy,0.0,1.0);
  gl_FragColor = r;
}
