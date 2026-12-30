precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
void f(out S s) { S q = S(vec2(0.5, 0.25), 0.75); s = q; }
void main() {
S k;
f(k);
gl_FragColor = vec4(k.a, k.b, 1.0);
}
