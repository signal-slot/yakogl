precision mediump float;
varying vec4 v;
struct L { vec3 p; vec3 c; float k; };
uniform L l[3];
uniform int i;
vec3 f(L a, vec3 n) { return a.c * max(dot(a.p, n), 0.0) + a.k; }
void main() { gl_FragColor = vec4(f(l[2 - i], v.xyz), 1.0); }
