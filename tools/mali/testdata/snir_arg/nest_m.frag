precision mediump float;
varying vec4 v;
struct L { vec3 p; vec3 c; float k; };
uniform L l[2];
vec3 h(L b) { return b.c * b.k; }
vec3 f(L a, vec3 n) { return h(a) + a.p * n; }
void main() { gl_FragColor = vec4(f(l[1], v.xyz), 1.0); }
