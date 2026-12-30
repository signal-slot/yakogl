precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
void main() {
if (v.x > 0.5) { S q = S(vec2(0.5, 0.25), 0.75);
S k = q;
gl_FragColor = vec4(k.a, k.b, 1.0);
} else gl_FragColor = v;
}
