precision highp float;
uniform mat3 u[2];
uniform vec3 v;
float f(mat3 m) { return dot(m[0], v) * m[2].z; }
void main() { mat3 a[2]; a[0] = u[0]; a[1] = u[1]; float r = f(a[0]) * f(a[1]); gl_FragColor = vec4(r, 0.0, 0.0, 1.0); }
