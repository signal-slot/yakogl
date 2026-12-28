precision mediump float;
varying vec4 a;
uniform vec4 u;
void main() { gl_FragColor = vec4(mat3(vec3(u.x, a.y, 0.0), u.xyz, a.xyz) * a.yzw, 1.0); }
