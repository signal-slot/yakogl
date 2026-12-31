precision mediump float;
varying vec4 v;
uniform vec3 u[4];
uniform int n;
void main() { mat3 l = mat3(v.xyz, v.yzw, v.zwx); gl_FragColor = v; gl_FragColor.xyz = normalize(l * u[n]); }
