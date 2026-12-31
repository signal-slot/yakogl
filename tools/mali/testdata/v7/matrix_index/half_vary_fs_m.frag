precision mediump float;
varying vec4 v;
varying mat3 vm;
uniform vec3 u[4];
uniform float k;
uniform int n;
void main() { gl_FragColor = v; gl_FragColor.xyz = v.xyz + vm * u[n] * k; }
