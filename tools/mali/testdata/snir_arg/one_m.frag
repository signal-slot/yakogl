precision mediump float;
varying vec4 v;
struct L { vec3 p; vec3 c; };
uniform L l;
vec3 f(L a, vec3 n) { return a.c * max(dot(a.p, n), 0.0); }
void main() { gl_FragColor = vec4(f(l, v.xyz), 1.0); }
