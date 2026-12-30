precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
void main() {
S q = S(v.xy, 0.75);
S k = q;
gl_FragColor = vec4(k.a, k.b, 1.0);
}
