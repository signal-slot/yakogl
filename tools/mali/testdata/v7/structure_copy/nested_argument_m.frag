precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
struct T { S s; float c; };
void main() {
S q = S(vec2(0.5, 0.25), 0.75);
T k = T(q, 0.1);
gl_FragColor = vec4(k.s.a, k.s.b, k.c);
}
