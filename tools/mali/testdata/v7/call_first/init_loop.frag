precision highp float;
varying highp vec4 v;
varying highp vec4 w;
vec4 r;
void f0() {
for (;;) {
r.x = r.x + 0.5;
if (r.x > v.x) { break; }
}
}
void main() {
r = vec4(0.0);
for (int k = 0; k < 2; k++) {
f0();
float t0 = 1.0;
r.y = r.x * t0;
}
gl_FragColor = vec4(r.x * 0.5, r.y * 0.4 + 0.1, 0.25, 1.0);
}
