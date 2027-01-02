precision mediump float;
struct T{mediump mat4 m[2];}; struct S{float z; T t;}; uniform S s;
uniform vec4 w;
void main() {
  vec4 r;
  mat4 a = mat4(s.t.m[1]); r = a * w;
  gl_FragColor = r;
}
