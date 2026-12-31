precision highp float;
varying vec4 vh;
varying mediump vec4 vm;
uniform mat3 m;
uniform vec4 w;
vec3 f1(vec3 p) { if (p.x > 0.5) { return p.yzx; } return p * 2.0; }
void main() { vec3 t = vh.xyz * m; gl_FragColor = vm; if (step(clamp(t.x, 0.0, 1.0), f1(w.xyz)).x > 0.5) gl_FragColor = vm.yxzw; }
