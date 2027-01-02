precision highp float;
struct S{float z; highp mat4 m[2];}; uniform S s;
uniform vec4 w;
void main() {
  vec4 r;
  r = vec4(mat3(s.m[1]) * w.xyz,1.0);
  gl_FragColor = r;
}
