precision mediump float;
varying vec4 v;
struct L { vec3 p; vec3 c; float k; };
uniform L l[2];
vec3 f(L a, vec3 n) { return a.c * max(dot(a.p, n), 0.0) + a.k; }
void main() { gl_FragColor = vec4(f(l[0], v.xyz) + f(l[1], v.xyz), 1.0); }
