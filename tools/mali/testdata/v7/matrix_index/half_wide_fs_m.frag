precision mediump float;
varying vec4 v;
uniform highp mat3 m;
uniform vec3 u[4];
uniform int n;
void main() { gl_FragColor = v; gl_FragColor.xyz = m * u[n]; }
