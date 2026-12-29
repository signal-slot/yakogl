precision mediump float;
struct S { float a; vec3 b; int c; bool d; };
uniform S u;
uniform vec2 w;
void main() {
    float r = u.a + u.b.y * float(u.c) + w.x;
    gl_FragColor = vec4(r, u.b.z, w.y, u.d ? 1.0 : 0.5);
}
