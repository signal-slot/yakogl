precision mediump float;
varying highp vec4 v;
struct S { vec2 a[2]; float b; };
void main() {
S q;
q.a[0] = vec2(0.5, 0.25);
q.a[1] = vec2(0.1, 0.2);
q.b = 0.75;
S k = q;
gl_FragColor = vec4(k.a[0], k.a[1].y, k.b);
}
