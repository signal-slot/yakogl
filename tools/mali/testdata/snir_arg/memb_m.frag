precision mediump float;
varying vec4 v;
struct L { vec3 p; vec3 c; float k; };
struct S { L key; float g; };
uniform S s;
vec3 f(L a, vec3 n) { return a.c * max(dot(a.p, n), 0.0) + a.k; }
void main() { gl_FragColor = vec4(f(s.key, v.xyz) * s.g, 1.0); }
