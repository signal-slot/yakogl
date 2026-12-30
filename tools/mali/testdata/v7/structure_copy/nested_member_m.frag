precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
struct T { S s; float c; };
void main() {
T q = T(S(vec2(0.5, 0.25), 0.75), 0.1);
S k = q.s;
gl_FragColor = vec4(k.a, k.b, 1.0);
}
