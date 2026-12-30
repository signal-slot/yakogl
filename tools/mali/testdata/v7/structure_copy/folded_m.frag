precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
void main() {
S q = S(vec2(0.5, 0.25) * 2.0, sqrt(0.25));
S k = q;
gl_FragColor = vec4(k.a, k.b, 1.0);
}
