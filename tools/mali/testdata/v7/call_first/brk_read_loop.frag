precision highp float;
varying highp vec4 v;
varying highp vec4 w;
uniform highp vec4 h;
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
float t0 = min(w.y, h.y);
r.y += t0 * t0;
}
gl_FragColor = r;
}
