precision mediump float;
varying highp vec4 v;
struct S { vec2 a; float b; };
void main() {
vec4 c = vec4(0.0);
for (int i = 0;
i < 3;
i++) { S q = S(vec2(0.5, 0.25), 0.75);
S k = q;
k.b += v.x * float(i);
c += vec4(k.a, k.b, 0.25);
} gl_FragColor = c * 0.25;
}
