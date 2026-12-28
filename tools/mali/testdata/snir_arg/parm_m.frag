precision mediump float;
varying vec4 v;
struct L { vec3 p; vec3 c; float k; };
uniform L l[2];
vec3 f(L a, vec3 n) { return a.c * max(dot(a.p, n), 0.0) + a.k; }
vec3 g(int k) { return f(l[k], v.xyz); }
void main() { gl_FragColor = vec4(g(0) + g(1), 1.0); }
