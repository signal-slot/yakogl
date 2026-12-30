precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
void main() {
S q = S(vec2(0.5, 0.25), 0.75);
S t[2];
t[0] = q;
t[1] = q;
gl_FragColor = vec4(t[0].a, t[1].b, 1.0);
}
