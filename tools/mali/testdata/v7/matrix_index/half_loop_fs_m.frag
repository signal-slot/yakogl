precision mediump float;
varying vec4 v;
uniform mat3 m;
uniform vec3 u[4];
uniform float k;
void main() { gl_FragColor = v; for (int i = 0; i < 3; i++) { vec3 at = v.xyz + m * u[i + 1] * k; gl_FragColor.x += at.z * 0.25; } }
