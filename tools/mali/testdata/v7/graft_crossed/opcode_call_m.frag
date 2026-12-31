precision mediump float;
varying vec4 vh;
uniform vec3 w;
vec3 f1(vec3 p) { if (p.x > 0.5) { return p.yzx; } return p * 2.0; }
void main() { gl_FragColor = vec4(pow(abs(vh.xyz), f1(w)), step(sin(vh.x), f1(vh.xyz).x)); }
