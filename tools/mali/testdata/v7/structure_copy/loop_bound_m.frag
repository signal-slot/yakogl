precision mediump float;
varying highp vec4 v;
uniform highp vec4 u;
struct S { vec2 a; float b; };
void main() {
vec4 c = vec4(0.0);
for (int i = 0;
i < 9;
i++) { if (float(i) > u.x) break;
S q = S(vec2(0.5, 0.25), 0.75);
S k = q;
c += vec4(k.a, k.b, 0.25) * v.x;
} gl_FragColor = c * 0.1;
}
