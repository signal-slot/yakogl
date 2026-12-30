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
float t0 = 1.0;
if (v.z > 0.1) { t0 = w.x; }
r.y += t0;
}
gl_FragColor = r;
}
