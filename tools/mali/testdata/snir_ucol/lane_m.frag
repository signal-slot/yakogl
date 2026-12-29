precision mediump float;
varying vec4 v;
uniform mat3 k;
uniform int i;
uniform int j;
void main() { gl_FragColor = v * k[i][j]; }
