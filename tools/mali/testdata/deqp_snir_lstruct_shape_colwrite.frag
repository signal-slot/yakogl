precision highp float;
uniform mat2 u;
float h(mat2 m) { m[0] = m[1]; return m[0].x; }
void main() { float r = h(u); gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }
