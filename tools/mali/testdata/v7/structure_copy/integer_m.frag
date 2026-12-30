precision mediump float;
varying highp vec4 v;
struct S { int a; bool b; float c; };
void main() {
S q = S(3, true, 0.75);
S k = q;
gl_FragColor = vec4(k.b ? float(k.a) * 0.25 : 0.0, k.c, v.x, 1.0);
}
