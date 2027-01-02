precision highp float;
struct S{float z; highp mat3 m[2];}; uniform S s[2];
uniform vec4 w;
void main() {
  vec4 r;
  mat3 a = mat3(s[1].m[1]); r = vec4(a * w.xyz,1.0);
  gl_FragColor = r;
}
