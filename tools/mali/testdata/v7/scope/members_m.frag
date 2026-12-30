precision mediump float;
varying highp vec4 v;
uniform highp vec4 h;
struct S { vec2 a; float b; };
struct T { S s; float c; };
void main() {
S q = S(v.xy, h.x);
vec4 c = vec4(q.b);
{ S q = S(q.a * 2.0, 0.5); c.xy += q.a * q.b; }
gl_FragColor = c;
}
