precision highp float;
varying vec4 vh;
uniform mat3 m;
uniform vec4 u[4];
uniform vec3 w;
uniform int n;
vec3 f1(vec3 p) { if (p.x > 0.5) { return p.yzx; } return p * 2.0; }
void main() { vec3 t = m * (u[n].xyz + vh.xyz); gl_FragColor = vec4(smoothstep(0.0, 1.5, t.x) * f1(w).x); }
