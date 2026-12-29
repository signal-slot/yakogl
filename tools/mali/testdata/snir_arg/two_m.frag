precision mediump float;
varying vec4 v;
struct L { vec3 p; vec3 c; float k; };
struct M { vec3 d; float s; };
uniform L l[2];
uniform M m;
vec3 f(L a, M b, vec3 n) { return a.c * b.d * max(dot(a.p, n), 0.0) + b.s * a.k; }
void main() {
    vec3 s = vec3(0.0);
    for (int i = 0; i < 2; i++) s += f(l[i], m, v.xyz);
    gl_FragColor = vec4(s, 1.0);
}
