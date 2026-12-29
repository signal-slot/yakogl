precision mediump float;
varying vec4 v;
struct L { vec3 p; vec3 c; float k; };
uniform L l[2];
vec3 f(L a, int i) { return a.c * float(i); }
void main() {
    int j = v.x > 0.0 ? 0 : 1;
    j = 0;
    vec3 s = f(l[j], j++);
    gl_FragColor = vec4(s, float(j));
}
