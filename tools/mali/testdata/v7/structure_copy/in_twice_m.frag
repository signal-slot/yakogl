precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
vec4 f(S s) { return vec4(s.a, s.b, 1.0); }
void main() {
S q = S(vec2(0.5, 0.25), 0.75);
gl_FragColor = f(q) * v.x + f(q);
}
