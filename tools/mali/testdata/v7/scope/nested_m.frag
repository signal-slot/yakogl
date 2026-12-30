precision mediump float;
varying highp vec4 v;
uniform highp vec4 h;
struct S { vec2 a; float b; };
struct T { S s; float c; };
void main() {
T q = T(S(v.xy, h.x), h.y);
vec4 c = vec4(q.c);
{ T q = T(S(q.s.a, q.c), q.s.b); c.xy += q.s.a * q.s.b + q.c; }
gl_FragColor = c;
}
