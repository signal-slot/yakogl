precision mediump float;
varying vec4 vh; varying mediump vec4 vm;
uniform mat3 m; uniform vec4 u[4]; uniform vec4 ua[4]; uniform vec4 w; uniform vec4 g; uniform highp vec4 wh; uniform highp vec4 gh; uniform float k; uniform int n; uniform sampler2D s;
highp vec3 f2(highp vec3 p) { if (p.x > 0.5) { return p.yzx; } return p * 2.0; }
float g1(float x) { if (x > 0.5) { return x * 0.5; } return x + 1.0; }
void main() { vec3 t = m * vh.xyz; gl_FragColor = vec4(refract(f2(wh.xyz), t, k).x + g1(vm.x)); }
