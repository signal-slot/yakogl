precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
void main() {
S q = S(vec2(0.5, 0.25), 0.75);
S k = S(v.xy, 0.1);
vec2 w = k.a;
k = q;
gl_FragColor = vec4(k.a + w, k.b, 1.0);
}
