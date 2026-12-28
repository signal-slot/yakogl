precision mediump float;
varying vec4 v;
struct L { vec3 p; vec3 c; float k; };
uniform L l[2];
vec3 f(L a, vec3 n) { a.c *= n; a.k += 1.0; return a.c * a.k + a.p; }
void main() { gl_FragColor = vec4(f(l[0], v.xyz) + l[0].c, 1.0); }
