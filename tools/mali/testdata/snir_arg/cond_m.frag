precision mediump float;
varying vec4 v;
struct L { vec3 p; vec3 c; float k; };
uniform L l[2];
uniform float t;
vec3 f(L a, vec3 n) { return a.c * max(dot(a.p, n), 0.0) + a.k; }
void main() {
    vec3 s = vec3(0.0);
    if (v.w > t) s = f(l[0], v.xyz); else s = f(l[1], v.zyx);
    gl_FragColor = vec4(s, 1.0);
}
