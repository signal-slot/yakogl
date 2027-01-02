precision mediump float;
struct S{float z; mediump mat3 m[2];}; uniform S s;
uniform vec4 w;
void main() {
  vec4 r;
  mat4 a = mat4(s.m[1]); r = a * w;
  gl_FragColor = r;
}
