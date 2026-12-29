precision mediump float;
varying vec4 v;
uniform mat3 k;
uniform int i;
void main() { gl_FragColor = vec4(k[i] * v.xyz, 1.0); }
