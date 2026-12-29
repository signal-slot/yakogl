precision mediump float;
varying vec4 v;
uniform mat3 k;
uniform int i;
void main() { gl_FragColor = v * k[i][1]; }
