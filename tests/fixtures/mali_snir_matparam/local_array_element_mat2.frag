precision highp float;
uniform mat2 u;
uniform mat2 w;
float f(mat2 m) { return m[0].x * m[1].y; }
void main() { mat2 a[2]; a[0] = u; a[1] = w; float r = f(a[1]) + a[0][1].x; gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }
