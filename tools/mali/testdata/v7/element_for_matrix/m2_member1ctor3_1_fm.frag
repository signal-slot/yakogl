precision mediump float;
struct S{float z; mediump mat2 m[1];}; uniform S s;
uniform vec4 w;
void main() {
  vec4 r;
  mat3 a = mat3(s.m[0]); r = vec4(a * w.xyz,1.0);
  gl_FragColor = r;
}
