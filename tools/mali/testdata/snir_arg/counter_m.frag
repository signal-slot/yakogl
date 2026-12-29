precision mediump float;
varying vec4 v;
struct L { vec3 p; vec3 c; float k; };
uniform L l[3];
vec3 f(L a, vec3 n) { return a.c * max(dot(a.p, n), 0.0) + a.k; }
void main() {
    vec3 s = vec3(0.1);
    for (int i = 0; i < 3; i++) s += f(l[i], v.xyz);
    gl_FragColor = vec4(s, 1.0);
}
