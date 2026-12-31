precision highp float;
varying vec4 vh;
uniform mat3 m;
uniform vec3 w;
uniform sampler2D s;
vec3 f1(vec3 p) { if (p.x > 0.5) { return p.yzx; } return p * 2.0; }
void main() { vec3 t = texture2D(s, (m * vh.xyz).xy).xyz; gl_FragColor = vec4(step(clamp(t.x, 0.0, 1.0), f1(w)), 1.0); }
