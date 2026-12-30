precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
void main() {
S k;
if (v.x > 0.5) { S q = S(vec2(0.5, 0.25), 0.75);
k = q;
} else { S r = S(vec2(0.1, 0.2), 0.3);
k = r;
} gl_FragColor = vec4(k.a, k.b, 1.0);
}
