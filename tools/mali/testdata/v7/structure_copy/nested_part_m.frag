precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
struct T { S s; float c; };
void main() {
T q = T(S(vec2(0.5, 0.25), 0.75), v.x);
T k = q;
gl_FragColor = vec4(k.s.a, k.s.b, k.c);
}
