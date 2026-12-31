precision highp float;
varying vec4 v;
uniform mat3 m;
uniform mediump vec4 y[3];
uniform bool q;
uniform float f;
void main() { int i = int(f * 2.0); gl_FragColor = vec4(normalize(m * y[i].xyz) * (q ? 1.0 : 0.5), 1.0); }
