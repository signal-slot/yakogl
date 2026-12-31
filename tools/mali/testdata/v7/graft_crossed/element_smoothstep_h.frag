precision highp float;
varying vec4 vh;
uniform mat3 m;
uniform vec4 u[4];
uniform vec3 w;
uniform int n;
void main() { vec3 t = m * (u[n].xyz + vh.xyz); gl_FragColor = vec4(smoothstep(0.0, 1.5, t).x); }
