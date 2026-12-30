precision mediump float;
varying highp vec4 v;
uniform highp vec4 h;
struct S { vec2 a; float b; };
struct T { S s; float c; };
void main() {
S q = S(v.xy, h.x);
vec4 c = vec4(q.b);
if (v.z > 0.5) { S q = q; q.b += 0.5; c.xy += q.a * q.b; }
c.z = q.b;
gl_FragColor = c;
}
