precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
void main() {
S q = S(vec2(0.5, 0.25), 0.75);
S k = q;
q.b = v.x;
gl_FragColor = vec4(k.a, k.b + q.b, 1.0);
}
