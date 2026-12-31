precision highp float;
varying vec4 vh;
uniform mat3 m;
uniform vec3 w;
void main() { vec4 p = vh; vec3 t = p.xyz * m; p.x = w.x; gl_FragColor = vec4(t * w, p.x); }
