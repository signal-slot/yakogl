precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
S f() { return S(vec2(0.5, 0.25), 0.75); }
void main() {
S k = f();
gl_FragColor = vec4(k.a, k.b, 1.0);
}
