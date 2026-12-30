precision mediump float;
varying highp vec4 v;
struct S { float b; };
void main() {
S q = S(0.75);
S k = q;
gl_FragColor = vec4(k.b);
}
