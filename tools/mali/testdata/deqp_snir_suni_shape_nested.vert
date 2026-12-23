attribute highp vec4 a_position;
varying mediump vec4 v;
struct T { mediump vec2 p; mediump float q; };
struct S { mediump float a; T t[3]; mediump vec3 b; };
uniform S u;
uniform S w[2];
void main() {
    gl_Position = a_position;
    v = vec4(u.t[2].p, u.b.x + w[1].t[0].q, w[1].a);
}
